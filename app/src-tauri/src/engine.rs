// Motore di download: coda dei task, processi yt-dlp / gallery-dl,
// progresso analizzato riga per riga, pausa / ripresa / annullamento.
// La logica pura (argomenti, parsing, immagini) vive nei moduli args,
// progress, images, media: qui resta il collante con Tauri.
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use crate::args::{build_args, build_args_in, is_gallery_site, out_dir, validate_url};
use crate::images::postprocess_core;
use crate::media::generate_m3u;
use crate::model::Task;
use crate::progress::parse_progress;
use crate::settings::{Settings, SettingsHolder};

pub const EVT_TASKS: &str = "dl://tasks";

// lock() tollerante al poison: un panic in un thread non deve avvelenare
// per sempre il mutex per tutti i comandi successivi
pub trait MutexLockExt<T> {
    fn lockp(&self) -> std::sync::MutexGuard<'_, T>;
}

impl<T> MutexLockExt<T> for std::sync::Mutex<T> {
    fn lockp(&self) -> std::sync::MutexGuard<'_, T> {
        self.lock().unwrap_or_else(|e| e.into_inner())
    }
}


// Un processo in esecuzione per task. La generazione identifica l'esecuzione:
// pausa/annulla/rimuovi la incrementano, cosi' la pulizia del vecchio thread
// non puo' rubare il processo di un'esecuzione piu' recente (T3.03).
pub struct Run {
    pub gen: u64,
    pub child: Child,
    // Job Object di Windows: quando l'handle si chiude muoiono anche ffmpeg
    // e ogni nipote rimasto (M04). Il campo non si legge: serve solo a tenere
    // l'handle aperto finche' il Run esiste.
    #[cfg(windows)]
    #[allow(dead_code)]
    pub job: Option<JobHandle>,
}

pub struct EngineState {
    pub tasks: Mutex<Vec<Task>>,
    pub children: Mutex<HashMap<u64, Run>>,
    // generazione corrente per id di task
    pub gens: Mutex<HashMap<u64, u64>>,
    // coda FIFO degli id in attesa di uno slot: decide SOLO il dispatcher
    pub queue: Mutex<VecDeque<u64>>,
    pub queue_cv: Condvar,
    pub active: AtomicUsize,
    pub next_id: AtomicU64,
    pub busy: AtomicBool,
    // un aggiornamento della coda e' in attesa di essere emesso (max 4/s)
    pub dirty: AtomicBool,
    pub data_dir: Mutex<PathBuf>,
}

impl EngineState {
    pub fn new() -> Self {
        Self {
            tasks: Mutex::new(Vec::new()),
            children: Mutex::new(HashMap::new()),
            gens: Mutex::new(HashMap::new()),
            queue: Mutex::new(VecDeque::new()),
            queue_cv: Condvar::new(),
            active: AtomicUsize::new(0),
            next_id: AtomicU64::new(1),
            busy: AtomicBool::new(false),
            dirty: AtomicBool::new(false),
            data_dir: Mutex::new(PathBuf::from(".")),
        }
    }

    pub fn snap(&self) -> (Vec<Task>, usize, bool) {
        let tasks = self.tasks.lockp().clone();
        let active = tasks.iter().filter(|t| t.status == "attivo").count();
        let busy = tasks.iter().any(|t| t.status == "attivo" || t.status == "attesa");
        (tasks, active, busy)
    }

    pub fn push_state(&self, app: &AppHandle) {
        let (tasks, active, busy) = self.snap();
        self.busy.store(busy, Ordering::SeqCst);
        let _ = app.emit(EVT_TASKS, json_tasks(&tasks, active));
    }

    // aggiornamento differito: il thread emettitore spara al piu' 4 eventi/s
    // invece di uno per ogni riga del motore
    pub fn push_soon(&self) {
        self.dirty.store(true, Ordering::SeqCst);
    }
}

fn json_tasks(tasks: &[Task], active: usize) -> serde_json::Value {
    serde_json::json!({ "tasks": tasks, "active": active })
}

fn detect_ytdlp() -> Vec<String> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let cand = dir.join("yt-dlp.exe");
            if cand.is_file() {
                return vec![cand.to_string_lossy().to_string()];
            }
        }
    }
    if Command::new("yt-dlp")
        .arg("--version")
        .creation_flags(0x08000000)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        return vec!["yt-dlp".into()];
    }
    vec!["python".into(), "-m".into(), "yt_dlp".into()]
}

fn detect_gallerydl() -> Vec<String> {
    if Command::new("gallery-dl")
        .arg("--version")
        .creation_flags(0x08000000)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        return vec!["gallery-dl".into()];
    }
    vec!["python".into(), "-m".into(), "gallery_dl".into()]
}

fn find_engine(settings: &Settings) -> Vec<String> {
    static CACHE: Mutex<Option<Vec<String>>> = Mutex::new(None);
    if !settings.custom_engine.trim().is_empty() {
        return vec![settings.custom_engine.trim().to_string()];
    }
    let mut guard = CACHE.lockp();
    if let Some(v) = guard.as_ref() {
        return v.clone();
    }
    let resolved = detect_ytdlp();
    *guard = Some(resolved.clone());
    resolved
}

fn find_gallery_dl() -> Vec<String> {
    static CACHE: Mutex<Option<Vec<String>>> = Mutex::new(None);
    let mut guard = CACHE.lockp();
    if let Some(v) = guard.as_ref() {
        return v.clone();
    }
    let resolved = detect_gallerydl();
    *guard = Some(resolved.clone());
    resolved
}

trait SpawnFlags {
    fn creation_flags(&mut self, flags: u32) -> &mut Self;
}

#[cfg(windows)]
impl SpawnFlags for Command {
    fn creation_flags(&mut self, flags: u32) -> &mut Self {
        std::os::windows::process::CommandExt::creation_flags(self, flags)
    }
}

#[cfg(not(windows))]
impl SpawnFlags for Command {
    fn creation_flags(&mut self, _flags: u32) -> &mut Self {
        self
    }
}


// Anti-sospensione (M05): SetThreadExecutionState vale per il thread che lo
// chiama. Un thread dedicato resta vivo e tiene il PC sveglio finché c'e'
// almeno un download; il dispatcher lo accende, lo spegne a coda vuota.
static AWAKE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

pub fn set_awake(on: bool) {
    let mut g = AWAKE.0.lockp();
    if *g != on {
        *g = on;
        AWAKE.1.notify_all();
    }
}

pub fn start_awake_keeper() {
    thread::spawn(|| {
        #[cfg(windows)]
        {
            use windows::Win32::System::Power::{
                SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
            };
            let mut on = false;
            unsafe {
                // parte spento su QUESTO thread
                SetThreadExecutionState(ES_CONTINUOUS);
            }
            loop {
                let mut g = AWAKE.0.lockp();
                while *g == on {
                    g = AWAKE.1.wait(g).unwrap_or_else(|e| e.into_inner());
                }
                on = *g;
                drop(g);
                unsafe {
                    if on {
                        SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
                    } else {
                        SetThreadExecutionState(ES_CONTINUOUS);
                    }
                }
            }
        }
        #[cfg(not(windows))]
        loop {
            thread::sleep(Duration::from_secs(3600));
        }
    });
}


fn finalize(app: &AppHandle, id: u64, code: i32) {
    let state: tauri::State<EngineState> = app.state();
    let mut status = String::from("errore");
    {
        let mut tasks = state.tasks.lockp();
        if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
            // non sovrascrivere pausa / annullato impostati dall'utente
            if t.status != "pausa" && t.status != "annullato" {
                match code {
                    0 | 101 => {
                        t.status = "fatto".into();
                        t.progress = 100.0;
                        t.speed.clear();
                        t.eta.clear();
                    }
                    _ => {
                        t.status = "errore".into();
                    }
                }
            }
            status = t.status.clone();
        }
    }
    if status == "fatto" {
        let settings = {
            let holder: tauri::State<SettingsHolder> = app.state();
            let s = holder.0.lockp().clone();
            s
        };
        let file = {
            let tasks = state.tasks.lockp();
            tasks
                .iter()
                .find(|t| t.id == id)
                .map(|t| t.file.clone())
                .unwrap_or_default()
        };
        generate_m3u(&file, &settings);
        if settings.notify_on_complete {
            let title = {
                let tasks = state.tasks.lockp();
                tasks
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| t.title.clone())
                    .unwrap_or_default()
            };
            use tauri_plugin_notification::NotificationExt;
            let _ = app
                .notification()
                .builder()
                .title("Download completato")
                .body(title)
                .show();
        }
    }
    state.push_soon();
}

// Job Object di Windows (M04): Pausa/Annulla/Esci chiudono anche ffmpeg e
// ogni nipote, e nessun figlio sopravvive alla chiusura dell'app.
#[cfg(windows)]
pub struct JobHandle(windows::Win32::Foundation::HANDLE);
#[cfg(windows)]
// l'handle viene toccato da thread diversi (kill da control, drop dal
// worker): i kernel handle di Windows non appartengono a un thread
unsafe impl Send for JobHandle {}
#[cfg(windows)]
impl Drop for JobHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
#[cfg(not(windows))]
pub struct JobHandle;

#[cfg(windows)]
fn attach_job(ch: &mut Child) -> Option<JobHandle> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::*;
    unsafe {
        let job = CreateJobObjectW(None, windows::core::PCWSTR::null()).ok()?;
        let mut ext = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        ext.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &ext as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .is_err()
        {
            let _ = windows::Win32::Foundation::CloseHandle(job);
            return None;
        }
        if AssignProcessToJobObject(job, HANDLE(ch.as_raw_handle())).is_err() {
            let _ = windows::Win32::Foundation::CloseHandle(job);
            return None;
        }
        Some(JobHandle(job))
    }
}

// Il dispatcher e' l'UNICO che decide chi parte (T3.01, T3.02): prende il
// prossimo id dalla coda FIFO, attende uno slot libero e lancia il worker.
pub fn start_dispatcher(app: AppHandle) {
    thread::spawn(move || {
        let state: tauri::State<EngineState> = app.state();
        loop {
            let mut q = state.queue.lockp();
            while q.is_empty() {
                q = state.queue_cv.wait(q).unwrap_or_else(|e| e.into_inner());
            }
            let id = q.pop_front().unwrap();
            drop(q);
            grant_slot(&app, id);
        }
    });
}

fn grant_slot(app: &AppHandle, id: u64) {
    let state: tauri::State<EngineState> = app.state();
    // solo i task ancora in attesa partono (annullato o rimosso -> salta)
    let Some((url, subscription)) = ({
        let tasks = state.tasks.lockp();
        tasks
            .iter()
            .find(|t| t.id == id && t.status == "attesa")
            .map(|t| (t.url.clone(), t.subscription))
    }) else {
        return;
    };
    let gen = { *state.gens.lockp().entry(id).or_insert(0) };
    // attesa di uno slot libero; se il task viene annullato nel frattempo esce
    loop {
        let max_c = {
            let holder: tauri::State<SettingsHolder> = app.state();
            let m = holder.0.lockp().max_concurrent as usize;
            m
        };
        if state.active.load(Ordering::SeqCst) < max_c.max(1) {
            break;
        }
        thread::sleep(Duration::from_millis(50));
        let still = state
            .tasks
            .lockp()
            .iter()
            .any(|t| t.id == id && t.status == "attesa");
        if !still {
            return;
        }
    }
    // concessione: esiste un solo dispatcher, quindi controllo e incremento
    // sono atomici rispetto a ogni altra concessione (T3.01)
    state.active.fetch_add(1, Ordering::SeqCst);
    let granted = {
        let mut tasks = state.tasks.lockp();
        match tasks.iter_mut().find(|t| t.id == id) {
            Some(t) if t.status == "attesa" => {
                t.status = "attivo".into();
                t.progress = 0.0;
                t.speed.clear();
                t.eta.clear();
                t.message.clear();
                true
            }
            _ => false,
        }
    };
    if !granted {
        state.active.fetch_sub(1, Ordering::SeqCst);
        return;
    }
    {
        let holder: tauri::State<SettingsHolder> = app.state();
        let prevent = holder.0.lockp().prevent_sleep;
        if prevent {
            set_awake(true);
        }
    }
    state.push_soon();
    let app2 = app.clone();
    thread::spawn(move || run_task(app2, id, gen, url, subscription));
}

fn run_task(app: AppHandle, id: u64, gen: u64, url: String, subscription: bool) {
    let state: tauri::State<EngineState> = app.state();
    let settings = {
        let holder: tauri::State<SettingsHolder> = app.state();
        let g = holder.0.lockp();
        g.clone()
    };
    let data = state.data_dir.lockp().clone();
    // il motore si decide dall'url (is_gallery_site): la modalita' Immagini
    // non dirotta i siti video su gallery-dl (T1.11)
    let gallery_mode = is_gallery_site(&url.to_lowercase());
    let engine = if gallery_mode {
        find_gallery_dl()
    } else {
        find_engine(&settings)
    };
    // le immagini scaricano in una cartella temporanea propria: due download
    // contemporanei non si mescolano e lo spostamento avviene per file
    let img_tmp = data.join("imgtmp").join(format!("{id}_{gen}"));
    let outdir_str = out_dir(&settings);
    let dl_dir = if gallery_mode {
        let _ = std::fs::create_dir_all(&img_tmp);
        img_tmp.to_string_lossy().to_string()
    } else {
        outdir_str.clone()
    };
    let args = if gallery_mode {
        build_args_in(&settings, &url, &data, subscription, Some(&dl_dir))
    } else {
        build_args(&settings, &url, &data, subscription)
    };
    elog(
        &app,
        &format!(
            "[spawn] engine={engine:?} gallery={gallery_mode} url={url} args={args:?}"
        ),
    );

    let mut spawned: Option<(Child, Option<BufReader<ChildStdout>>, Option<JobHandle>)> = None;
    if let Some(engine_exe) = engine.first() {
        let mut cmd = Command::new(engine_exe);
        cmd.args(&engine[1..])
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(0x08000000);
        match cmd.spawn() {
            Ok(mut ch) => {
                #[cfg(windows)]
                let job = attach_job(&mut ch);
                #[cfg(not(windows))]
                let job: Option<JobHandle> = None;
                use std::process::ChildStdout;
                let stdout: Option<BufReader<ChildStdout>> =
                    ch.stdout.take().map(BufReader::new);
                spawned = Some((ch, stdout, job));
            }
            Err(e) => {
                let mut tasks = state.tasks.lockp();
                if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
                    t.status = "errore".into();
                    t.message = format!("Impossibile avviare il motore di download: {}", e);
                }
            }
        }
    }

    let mut code: i32 = -1;
    if let Some((mut ch, stdout, job)) = spawned {
        // tracciamento con generazione: se fra lo spawn e adesso il task e'
        // stato messo in pausa o annullato, la generazione non coincide piu'
        // e questo run non parte nemmeno
        let gens_ok = state.gens.lockp().get(&id).copied().unwrap_or(0) == gen;
        if !gens_ok {
            let _ = ch.kill();
            drop(job);
            let _ = ch.wait();
        } else {
            // lo stderr va letto: contiene gli ERROR di yt-dlp; se il pipe si
            // riempie il processo figlio resta bloccato
            let stderr = ch.stderr.take().map(std::io::BufReader::new);
            state.children.lockp().insert(
                id,
                Run {
                    gen,
                    child: ch,
                    job,
                },
            );

            {
                let app_err = app.clone();
                thread::spawn(move || {
                    let st: tauri::State<EngineState> = app_err.state();
                    let Some(mut err) = stderr else {
                        return;
                    };
                    // si legge FINO A EOF: fermarsi al primo errore chiuderebbe
                    // la pipe e ucciderebbe il motore alla scrittura successiva
                    // (un'immagine mancante interromperebbe tutto il carosello)
                    loop {
                        let mut line = String::new();
                        match err.read_line(&mut line) {
                            Ok(0) | Err(_) => break,
                            Ok(_) => {
                                let line = line.trim_end();
                                if line.contains("ERROR") || line.contains("[error]") {
                                    elog(&app_err, &format!("[err] {line}"));
                                    let mut tasks = st.tasks.lockp();
                                    if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
                                        if t.status == "attivo" {
                                            // resta l'ultimo errore utile; lo
                                            // stato lo decide finalize() dal
                                            // codice d'uscita
                                            t.message = line.chars().take(300).collect();
                                        }
                                    }
                                    drop(tasks);
                                    st.push_soon();
                                }
                            }
                        }
                    }
                });
            }

            if let Some(mut reader) = stdout {
                loop {
                    let mut line = String::new();
                    match reader.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let line = line.trim_end();
                            elog(&app, &format!("[out] {line}"));
                            let mut tasks = state.tasks.lockp();
                            let Some(t) = tasks.iter_mut().find(|t| t.id == id) else {
                                break;
                            };
                            if line.contains("Destination:") {
                                let f = line.split("Destination:").nth(1).unwrap_or("").trim();
                                let clean = f.trim_end_matches(".part");
                                t.file = clean.to_string();
                                t.title = Path::new(clean)
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_else(|| clean.to_string());
                            } else if line.contains("[Merger]") {
                                t.message = line.chars().take(220).collect();
                            } else if line.starts_with("ERROR") || line.contains("ERROR:") {
                                t.message = line.chars().take(300).collect();
                            } else if line.contains("[download]") {
                                parse_progress(line, t);
                                if line.contains("has already been downloaded") {
                                    t.progress = 100.0;
                                }
                            }
                            drop(tasks);
                            state.push_soon();
                        }
                    }
                }
            }

            // pulizia: rimuove il processo SOLO se la generazione coincide
            // (T3.03); il wait avviene MAI con il lock preso
            let run = {
                let mut children = state.children.lockp();
                match children.remove(&id) {
                    Some(r) if r.gen == gen => Some(r),
                    Some(r) => {
                        // esecuzione piu' recente: rimetti a posto il suo
                        // tracciamento e lasciala in pace
                        children.insert(id, r);
                        None
                    }
                    None => None,
                }
            };
            if let Some(mut r) = run {
                code = r.child.wait().ok().and_then(|st| st.code()).unwrap_or(-1);
                // l'handle del job si chiude qui: un ffmpeg rimasto vivo muore
                drop(r);
            }
        }
    }
    elog(&app, &format!("[exit] code={code}"));
    if code == 0 && gallery_mode {
        postprocess_core(&settings, &img_tmp, &outdir_str, &mut |msg| {
            task_message(&app, id, msg);
        });
        let _ = std::fs::remove_dir_all(&img_tmp);
    }
    finalize(&app, id, code);

    let was_last = state.active.fetch_sub(1, Ordering::SeqCst) == 1;
    if was_last {
        set_awake(false);
        state.queue_cv.notify_all();
    }
    state.push_soon();
}

// emette la coda alla UI al piu' 4 volte al secondo e solo se qualcosa e'
// cambiato, invece di una emissione per ogni riga del motore
pub fn start_emitter(app: AppHandle) {
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(250));
        let state: tauri::State<EngineState> = app.state();
        if state.dirty.swap(false, Ordering::SeqCst) {
            state.push_state(&app);
        }
    });
}

// log diagnostico del motore in app_data_dir/logs/engine.log: writer
// bufferizzato tenuto aperto (niente riaperture a ogni riga) con rotazione
// a 1 MB su engine.log.old
static ELOG: Mutex<Option<ElogState>> = Mutex::new(None);

struct ElogState {
    w: Option<std::io::BufWriter<std::fs::File>>,
    path: PathBuf,
    size: u64,
}

fn elog(app: &AppHandle, line: &str) {
    use tauri::Manager;
    use std::io::Write;
    let Some(dir) = app.path().app_data_dir().ok().map(|d| d.join("logs")) else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("engine.log");
    let mut g = ELOG.lockp();
    let st = g.get_or_insert_with(|| ElogState {
        w: None,
        path: path.clone(),
        size: 0,
    });
    if st.w.is_none() || st.size > 1_000_000 {
        if st.size > 1_000_000 {
            let _ = std::fs::rename(&st.path, st.path.with_extension("log.old"));
        }
        if let Ok(f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&st.path)
        {
            st.size = std::fs::metadata(&st.path).map(|m| m.len()).unwrap_or(0);
            st.w = Some(std::io::BufWriter::new(f));
        }
    }
    if let Some(w) = st.w.as_mut() {
        let _ = writeln!(w, "{line}");
        // log diagnostico: si flusha a ogni riga, la riapertura era il costo
        let _ = w.flush();
        st.size += line.len() as u64 + 1;
    }
}

fn task_message(app: &AppHandle, id: u64, msg: &str) {
    let state: tauri::State<EngineState> = app.state();
    let mut tasks = state.tasks.lockp();
    if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
        t.message = msg.chars().take(220).collect();
    }
}

pub fn enqueue(app: &AppHandle, urls: Vec<String>, subscription: bool) {
    let state: tauri::State<EngineState> = app.state();
    let mode = {
        let holder: tauri::State<SettingsHolder> = app.state();
        let m = holder.0.lockp().download_mode;
        m
    };
    let mut new_ids = Vec::new();
    {
        let mut tasks = state.tasks.lockp();
        let mut q = state.queue.lockp();
        for u in urls {
            // porta d'ingresso unica: qui passa tutto (add_urls, protocollo
            // vdl, import, sottoscrizioni); un url rifiutato non entra in coda
            let Some(u) = validate_url(&u) else {
                elog(app, &format!("[enqueue] url rifiutato: {u:?}"));
                continue;
            };
            let dup = tasks.iter().any(|t| {
                t.url == u
                    && matches!(t.status.as_str(), "attivo" | "attesa" | "pausa")
            });
            if dup {
                continue;
            }
            let id = state.next_id.fetch_add(1, Ordering::SeqCst);
            tasks.push(Task {
                id,
                url: u.clone(),
                mode: mode.as_str().into(),
                status: "attesa".into(),
                progress: 0.0,
                speed: String::new(),
                eta: String::new(),
                title: u.chars().take(80).collect(),
                file: String::new(),
                message: String::new(),
                subscription,
            });
            *state.gens.lockp().entry(id).or_insert(0) = 0;
            q.push_back(id);
            new_ids.push(id);
        }
    }
    if !new_ids.is_empty() {
        // sveglia il dispatcher: solo lui avvia i download
        state.queue_cv.notify_all();
    }
    state.push_soon();
}

pub fn control(app: &AppHandle, id: u64, action: &str) -> bool {
    let state: tauri::State<EngineState> = app.state();
    let result = match action {
        "annulla" | "pausa" => {
            // stato e generazione prima di toccare il processo: la
            // generazione nuova invalida ogni tracciamento dell'esecuzione
            // vecchia (T3.03)
            let kill_now = {
                let mut tasks = state.tasks.lockp();
                let mut gens = state.gens.lockp();
                match tasks.iter_mut().find(|t| t.id == id) {
                    Some(t) => {
                        let was_active = t.status == "attivo";
                        if t.status == "attivo" || action == "annulla" {
                            t.status = if action == "annulla" { "annullato" } else { "pausa" }.into();
                            t.speed.clear();
                            t.eta.clear();
                            *gens.entry(id).or_insert(0) += 1;
                        }
                        was_active
                    }
                    None => false,
                }
            };
            if kill_now {
                let mut children = state.children.lockp();
                if let Some(run) = children.get_mut(&id) {
                    let _ = run.child.kill();
                }
            }
            true
        }
        "riprendi" => {
            let found = {
                let mut tasks = state.tasks.lockp();
                match tasks.iter_mut().find(|t| t.id == id && t.status == "pausa") {
                    Some(t) => {
                        t.status = "attesa".into();
                        true
                    }
                    None => false,
                }
            };
            if found {
                // torna in coda: decide sempre il dispatcher
                state.queue.lockp().push_back(id);
                state.queue_cv.notify_all();
            }
            found
        }
        // il task in errore o annullato torna in coda: e' lo STESSO task,
        // non una nuova registrazione (U13)
        "riprova" => {
            let found = {
                let mut tasks = state.tasks.lockp();
                match tasks
                    .iter_mut()
                    .find(|t| t.id == id && matches!(t.status.as_str(), "errore" | "annullato"))
                {
                    Some(t) => {
                        t.status = "attesa".into();
                        t.message.clear();
                        t.progress = 0.0;
                        t.speed.clear();
                        t.eta.clear();
                        true
                    }
                    None => false,
                }
            };
            if found {
                state.queue.lockp().push_back(id);
                state.queue_cv.notify_all();
            }
            found
        }
        "rimuovi" => {
            {
                let tasks = state.tasks.lockp();
                let mut gens = state.gens.lockp();
                if tasks.iter().any(|t| t.id == id) {
                    *gens.entry(id).or_insert(0) += 1;
                }
            }
            {
                let mut children = state.children.lockp();
                if let Some(run) = children.get_mut(&id) {
                    let _ = run.child.kill();
                }
            }
            state.tasks.lockp().retain(|t| t.id != id);
            state.gens.lockp().remove(&id);
            true
        }
        "ripulisci" => {
            state
                .tasks
                .lockp()
                .retain(|t| matches!(t.status.as_str(), "attivo" | "attesa"));
            true
        }
        _ => false,
    };
    state.push_soon();
    result
}

pub fn kill_all(app: &AppHandle) {
    let state: tauri::State<EngineState> = app.state();
    let mut children = state.children.lockp();
    for run in children.values_mut() {
        let _ = run.child.kill();
    }
    // i JobHandle droppati qui chiudono i job: muoiono anche ffmpeg e i
    // nipoti rimasti (M04)
    children.clear();
}
pub fn start_poller(app: AppHandle) {
    thread::spawn(move || loop {
        let (subs, minutes) = {
            let holder: tauri::State<SettingsHolder> = app.state();
            let s = holder.0.lockp();
            (s.subscriptions.clone(), s.poll_minutes)
        };
        if !subs.is_empty() {
            let state: tauri::State<EngineState> = app.state();
            let existing: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(
                state
                    .tasks
                    .lock()
                    .unwrap()
                    .iter()
                    .map(|t| t.url.clone())
                    .collect(),
            ));
            let existing = existing.lockp().clone();
            let new_urls: Vec<String> =
                subs.into_iter().filter(|u| !existing.contains(u)).collect();
            if !new_urls.is_empty() {
                enqueue(&app, new_urls, true);
            }
        }
        thread::sleep(Duration::from_secs(minutes.max(5) * 60));
    });
}
