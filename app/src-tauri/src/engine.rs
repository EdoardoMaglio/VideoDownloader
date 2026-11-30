// Motore di download: coda dei task, processi yt-dlp / gallery-dl,
// progresso analizzato riga per riga, pausa / ripresa / annullamento.
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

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

#[derive(Serialize, Clone)]
pub struct Task {
    pub id: u64,
    pub url: String,
    pub mode: String,
    pub status: String, // attesa | attivo | pausa | fatto | errore | annullato
    pub progress: f32,
    pub speed: String,
    pub eta: String,
    pub title: String,
    pub file: String,
    pub message: String,
    pub subscription: bool,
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

fn is_gallery_site(url: &str) -> bool {
    let mut u = url.to_lowercase();
    for p in ["https://", "http://", "www."] {
        if u.starts_with(p) {
            u = u[p.len()..].to_string();
        }
    }
    // host = parte prima del primo '/'
    let mut host = u.split('/').next().unwrap_or("");
    // porta e credenziali nella url non fanno parte dell'host
    if let Some(at) = host.rfind('@') {
        host = &host[at + 1..];
    }
    if let Some(colon) = host.find(':') {
        host = &host[..colon];
    }
    // riconosce sia "pinterest.com" che i sottodomini nazionali ("it.pinterest.com")
    let is_host = |d: &str| host == d || host.ends_with(&format!(".{d}"));
    // siti con caroselli / gallerie di immagini: meglio gallery-dl di yt-dlp
    is_host("pinterest.com")
        || host == "pin.it"
        || is_host("instagram.com")
        || is_host("reddit.com")
        || is_host("redd.it")
        || is_host("imgur.com")
        || is_host("flickr.com")
        || is_host("tumblr.com")
        || is_host("deviantart.com")
        || is_host("artstation.com")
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

fn build_format(s: &Settings) -> String {
    match s.download_mode.as_str() {
        "audio" => "bestaudio/best".to_string(),
        "audio_track" => "ba*".to_string(),
        "subs" => "best".to_string(),
        _ => {
            let h = &s.quality;
            let mut base = if h == "best" || h.is_empty() {
                "bv*+ba/b".to_string()
            } else {
                format!("bv*[height<={}]+ba/b[height<={}]", h, h)
            };
            if !s.codec.is_empty() {
                let v = match s.codec.as_str() {
                    "h264" => "avc1",
                    "vp9" => "vp9",
                    "av1" => "av01",
                    _ => "",
                };
                if !v.is_empty() {
                    base = base.replace("bv*", &format!("bv*[vcodec^={}]", v));
                }
            }
            if !s.framerate.is_empty() {
                base = base.replace("bv*", &format!("bv*[fps<={}]", s.framerate));
            }
            base
        }
    }
}

fn build_outtmpl(s: &Settings) -> String {
    let use_playlist_dir = s.playlist_subdirs;
    let name = if s.number_files {
        "%(playlist_index)s - %(title)s.%(ext)s".to_string()
    } else {
        "%(title)s.%(ext)s".to_string()
    };
    if use_playlist_dir {
        format!("%(playlist_title|Uploads)s/{}", name)
    } else {
        name
    }
}

fn archive_path(data: &Path, url: &str, subscription: bool) -> PathBuf {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let dir = if subscription {
        data.join("subscriptions")
    } else {
        data.join("archive")
    };
    let _ = std::fs::create_dir_all(&dir);
    let mut h = DefaultHasher::new();
    url.to_lowercase().hash(&mut h);
    dir.join(format!("{:016x}.txt", h.finish()))
}

// Validazione dell'url: l'UNICO punto in cui si decide cosa e' un link
// accettabile. La usano add_urls (via enqueue), il protocollo vdl://,
// l'import e le sottoscrizioni.
pub fn validate_url(raw: &str) -> Option<String> {
    let u = raw.trim();
    if u.is_empty() || u.len() > 2048 {
        return None;
    }
    // niente spazi / caratteri di controllo: un url non li contiene mai
    if u.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let lower = u.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        Some(u.to_string())
    } else {
        None
    }
}

// Ultima difesa dentro build_args: anche se un url non valido arrivasse qui,
// non deve poter diventare un'opzione del motore. Piu' permissiva di
// validate_url (che gira alle porte d'ingresso): scarta gli schemi diversi da
// http/https (file:, javascript:, ...) e qualunque testo con spazi; il
// separatore "--" prima dell'url neutralizza tutto il resto (es. "-...").
fn plausible_target(raw: &str) -> Option<String> {
    let u = raw.trim();
    if u.is_empty() || u.len() > 2048 {
        return None;
    }
    if u.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let lower = u.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(u.to_string());
    }
    // un ':' prima del primo '/' indica uno schema che non e' http/https
    if let Some(colon) = u.find(':') {
        match u.find('/') {
            Some(slash) if slash > colon => return None,
            None => return None,
            _ => {}
        }
    }
    Some(u.to_string())
}

pub fn build_args(s: &Settings, url: &str, data: &Path, subscription: bool) -> Vec<String> {
    build_args_in(s, url, data, subscription, None)
}

// dir_override: cartella di download alternativa (cartella temporanea dei
// download immagini, svuotata e spostata a fine lavoro)
pub fn build_args_in(
    s: &Settings,
    url: &str,
    data: &Path,
    subscription: bool,
    dir_override: Option<&str>,
) -> Vec<String> {
    let outdir = dir_override
        .map(|d| d.to_string())
        .unwrap_or_else(|| out_dir(s));
    let Some(url) = plausible_target(url) else {
        return Vec::new();
    };
    if is_gallery_site(&url.to_lowercase()) || s.download_mode == "images" {
        // immagini singole e caroselli: pinterest, instagram, reddit, imgur, ecc.
        // gestite da gallery-dl; conversione/zip fatte dopo il download
        // (postprocess_images) perche' i postprocessor di gallery-dl sono
        // limitati: "convert" non esiste e "zip" crea un solo archivio per cartella
        // NB: solo gli argomenti, il prefisso del motore lo aggiunge lo spawn
        let mut a = vec!["--directory".to_string(), outdir];
        // cookie, limite di velocita' e tentativi valgono anche per gallery-dl
        if !s.cookies_file.is_empty() && Path::new(&s.cookies_file).is_file() {
            a.push("--cookies".into());
            a.push(s.cookies_file.clone());
        }
        if !s.speed_limit.is_empty() {
            a.push("-r".into());
            a.push(s.speed_limit.clone());
        }
        if s.retries > 0 {
            a.push("-R".into());
            a.push(s.retries.to_string());
        }
        // "--" impedira' sempre al motore di leggere l'url come opzione
        a.push("--".into());
        a.push(url);
        return a;
    }
    let mut a = vec![
        "--newline".to_string(),
        "--no-colors".to_string(),
        "--no-warnings".to_string(),
        "--ignore-config".to_string(),
        "--output".to_string(),
        build_outtmpl(s),
        "--paths".to_string(),
        outdir,
    ];
    let mode = if subscription { "video" } else { s.download_mode.as_str() };
    match mode {
        "audio" => {
            a.push("-x".into());
            a.push("--audio-format".into());
            let fmt = if s.audio_fmt.is_empty() { "mp3" } else { &s.audio_fmt };
            a.push(fmt.to_string());
            a.push("--audio-quality".into());
            let q = if s.audio_quality.is_empty() { "0" } else { &s.audio_quality };
            a.push(q.to_string());
            if s.search_audio_tags {
                a.push("--embed-metadata".into());
                a.push("--embed-thumbnail".into());
            }
        }
        "subs" => {
            a.push("--skip-download".into());
            a.push("--write-subs".into());
            a.push("--sub-langs".into());
            if s.sub_langs.is_empty() {
                a.push("all".into());
            } else {
                a.push(s.sub_langs.clone());
            }
        }
        "audio_track" => {
            a.push("-f".into());
            a.push("ba*".into());
            a.push("--audio-multistreams".into());
        }
        _ => {
            // contenitore scelto dall'utente
            let c = s.container.as_str();
            let mut fmt = build_format(s);
            // mov e avi reggono solo h264+aac, webm solo vp9/vp8+opus:
            // forzo i codec compatibili, altrimenti la conversione fallisce
            match c {
                "mov" | "avi" => {
                    fmt = fmt.replace("bv*", "bv*[vcodec^=avc1]");
                    fmt = fmt.replace("+ba/", "+ba[acodec^=mp4a]/");
                    fmt.push_str("/b");
                }
                "webm" => {
                    fmt = fmt.replace("bv*", "bv*[vcodec^=vp9]");
                    fmt = fmt.replace("+ba/", "+ba[acodec^=opus]/");
                }
                _ => {}
            }
            a.push("-f".into());
            a.push(fmt);
            a.push("--merge-output-format".into());
            match c {
                "mkv" | "webm" | "mov" | "avi" => a.push(c.to_string()),
                _ => a.push("mp4".into()),
            }
            if s.embed_subs {
                a.push("--embed-subs".into());
                if !s.sub_langs.is_empty() {
                    a.push("--sub-langs".into());
                    a.push(s.sub_langs.clone());
                }
                a.push("--embed-metadata".into());
            }
            if s.svg360 {
                // VR/360: conserva i metadati sferici quando ffmpeg li copia
                a.push("--embed-metadata".into());
            }
        }
    }
    if s.skip_duplicates || subscription {
        a.push("--download-archive".into());
        a.push(
            archive_path(data, &url, subscription)
                .to_string_lossy()
                .to_string(),
        );
    }
    if !s.speed_limit.is_empty() {
        a.push("--limit-rate".into());
        a.push(s.speed_limit.clone());
    }
    if s.retries > 0 {
        a.push("--retries".into());
        a.push(s.retries.to_string());
        a.push("--fragment-retries".into());
        a.push(s.retries.to_string());
    }
    if !s.cookies_file.is_empty() && Path::new(&s.cookies_file).is_file() {
        a.push("--cookies".into());
        a.push(s.cookies_file.clone());
    }
    // "--" impedira' sempre a yt-dlp di leggere l'url come opzione
    a.push("--".into());
    a.push(url);
    a
}

fn out_dir(s: &Settings) -> String {
    let named = match s.save_dir.as_str() {
        "Downloads" => Some(("USERPROFILE", "Downloads")),
        "Documents" => Some(("USERPROFILE", "Documents")),
        "Videos" => Some(("USERPROFILE", "Videos")),
        "" => Some(("USERPROFILE", "Videos")),
        _ => None,
    };
    if let Some((env, sub)) = named {
        if let Some(home) = std::env::var_os(env) {
            let d = Path::new(&home).join(sub);
            let _ = std::fs::create_dir_all(&d);
            return d.to_string_lossy().to_string();
        }
        return ".".to_string();
    }
    if !s.save_dir.is_empty() {
        let d = s.save_dir.clone();
        let _ = std::fs::create_dir_all(&d);
        return d;
    }
    if let Some(home) = std::env::var_os("USERPROFILE") {
        let d = Path::new(&home).join("Videos");
        let _ = std::fs::create_dir_all(&d);
        return d.to_string_lossy().to_string();
    }
    ".".to_string()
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

fn parse_progress(line: &str, t: &mut Task) {
    // parsing stretto: solo le righe "[download] <numero>%" parlano di
    // progresso. Tutto il resto ("at ", "%" dentro titoli e messaggi come
    // "Live at Wembley" o "Sconti 50%") non deve toccare lo stato.
    let Some(rest) = line.strip_prefix("[download]") else {
        return;
    };
    let rest = rest.trim_start();
    // la percentuale deve venire SUBITO dopo "[download]"
    let num: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let Ok(v) = num.parse::<f32>() else {
        return;
    };
    if !rest[num.len()..].starts_with('%') {
        return;
    }
    t.progress = v.clamp(0.0, 100.0);
    let after = &rest[num.len() + 1..];
    if let Some(i) = after.find(" at ") {
        let s = after[i + 4..].trim_start();
        let end = s.find(" ETA").unwrap_or(s.len());
        let spd = s[..end].trim();
        if !spd.is_empty() {
            t.speed = spd.to_string();
        }
    }
    if let Some(j) = after.find("ETA ") {
        let e = after[j + 4..].trim_start();
        // gli scaricamenti a frammenti aggiungono "(frag 12/200)": via
        let end = e.find('(').unwrap_or(e.len());
        let eta = e[..end].trim();
        if !eta.is_empty() {
            t.eta = eta.to_string();
        }
    }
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
    let gallery_mode =
        is_gallery_site(&url.to_lowercase()) || settings.download_mode == "images";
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
        postprocess_images(&app, &settings, &img_tmp, &outdir_str, id);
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

fn generate_m3u(file: &str, settings: &Settings) {
    if !settings.make_m3u || file.is_empty() {
        return;
    }
    let f = Path::new(file);
    let dir = match f.parent() {
        Some(d) if d.is_dir() => d.to_path_buf(),
        _ => return,
    };
    let mut entries: Vec<String> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            let ext = p
                .extension()
                .map(|x| x.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if ["mp4", "mkv", "webm", "mp3", "m4a", "opus"].contains(&ext.as_str()) {
                entries.push(p.to_string_lossy().to_string());
            }
        }
    }
    if entries.is_empty() {
        return;
    }
    entries.sort();
    let mut out = String::from("#EXTM3U\n");
    for e in &entries {
        let name = Path::new(e)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        out.push_str(&name);
        out.push('\n');
    }
    let _ = std::fs::write(dir.join("playlist.m3u"), out);
}

// ---------- post-elaborazione immagini (gallery-dl) ----------

const IMG_EXTS: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "bmp"];

fn task_message(app: &AppHandle, id: u64, msg: &str) {
    let state: tauri::State<EngineState> = app.state();
    let mut tasks = state.tasks.lockp();
    if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
        t.message = msg.chars().take(220).collect();
    }
}

fn img_ext(p: &Path) -> String {
    p.extension()
        .map(|x| x.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

// conversione in Rust con il crate image (niente piu' python/Pillow)
fn convert_image(path: &Path, target: &str) -> bool {
    use image::ImageFormat;
    let cur_ext = img_ext(path);
    if cur_ext == target || (target == "jpg" && cur_ext == "jpeg") {
        return true; // gia' nel formato richiesto
    }
    let fmt = match target {
        "jpg" => ImageFormat::Jpeg,
        "png" => ImageFormat::Png,
        "webp" => ImageFormat::WebP,
        "gif" => ImageFormat::Gif,
        _ => return false,
    };
    let Ok(img) = image::open(path) else {
        return false;
    };
    let newpath = path.with_extension(target);
    let res = if target == "jpg" {
        img.to_rgb8().save_with_format(&newpath, fmt)
    } else {
        img.save_with_format(&newpath, fmt)
    };
    if res.is_ok() {
        let _ = std::fs::remove_file(path);
        true
    } else {
        false
    }
}

// zip in Rust con il crate zip: i percorsi NON passano dalla riga di
// comando (su Windows argv ha un limite di 32 767 caratteri, T3.05)
fn zip_files(files: &[PathBuf], zip_path: &Path) -> bool {
    let Ok(f) = std::fs::File::create(zip_path) else {
        return false;
    };
    let mut w = zip::ZipWriter::new(f);
    let opts: zip::write::SimpleFileOptions = Default::default();
    let mut ok = true;
    for p in files {
        let Some(name) = p.file_name() else { continue };
        if w.start_file(name.to_string_lossy(), opts).is_err() {
            ok = false;
            break;
        }
        match std::fs::File::open(p)
            .and_then(|mut src| std::io::copy(&mut src, &mut w))
        {
            Ok(_) => {}
            Err(_) => {
                ok = false;
                break;
            }
        }
    }
    ok = ok && w.finish().is_ok();
    if ok {
        for p in files {
            let _ = std::fs::remove_file(p);
        }
    }
    ok
}

// sposta tutti i file della cartella temporanea nella destinazione,
// conservando la struttura delle sottocartelle (site/utente/post)
fn move_all_into(src: &Path, dst: &Path) {
    let Ok(rd) = std::fs::read_dir(src) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            let rel = p.strip_prefix(src).unwrap_or(&p).to_path_buf();
            let d2 = dst.join(rel);
            let _ = std::fs::create_dir_all(&d2);
            move_all_into(&p, &d2);
            let _ = std::fs::remove_dir(&p);
        } else {
            let rel = p.strip_prefix(src).unwrap_or(&p).to_path_buf();
            let target = dst.join(rel);
            if let Some(parent) = target.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            // rename funziona solo dentro lo stesso disco: altrimenti copia
            if std::fs::rename(&p, &target).is_err()
                && std::fs::copy(&p, &target).is_ok() {
                    let _ = std::fs::remove_file(&p);
                }
        }
    }
}

// Elabora i file scaricati da gallery-dl nella cartella temporanea del task
// (conversione al formato scelto, zip per i caroselli) e li sposta nella
// destinazione finale.
fn postprocess_images(
    app: &AppHandle,
    settings: &Settings,
    tmp: &Path,
    outdir: &str,
    id: u64,
) {
    // solo le immagini scaricate in QUESTA cartella temporanea: nessun
    // confronto per differenza con la cartella di destinazione
    let mut files = Vec::new();
    let mut stack = vec![tmp.to_path_buf()];
    while let Some(d) = stack.pop() {
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if IMG_EXTS.contains(&img_ext(&p).as_str()) {
                    files.push(p);
                }
            }
        }
    }
    if files.is_empty() {
        return;
    }
    files.sort();

    // conversione al formato scelto
    let target = settings.img_format.clone();
    let mut fail = 0usize;
    if !target.is_empty() {
        for f in &files {
            if !convert_image(f, &target) {
                fail += 1;
            }
        }
        if fail > 0 {
            task_message(
                app,
                id,
                &format!(
                    "Immagini: {fail} conversioni non riuscite (file lasciati nel formato originale)"
                ),
            );
        }
        if target != "gif" {
            // ricava l'elenco aggiornato: i convertiti hanno estensione nuova
            let mut conv = Vec::new();
            for f in &files {
                let np = f.with_extension(&target);
                if np.is_file() {
                    conv.push(np);
                } else {
                    conv.push(f.clone());
                }
            }
            files = conv;
        }
    }

    // zip per post/carosello
    if settings.img_container == "zip" {
        let stem = files[0]
            .file_stem()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "immagini".into());
        let name = if files.len() > 1 {
            format!("{stem}_e_{}_altri", files.len() - 1)
        } else {
            stem
        };
        let zip_path = tmp.join(format!("{name}.zip"));
        if zip_files(&files, &zip_path) {
            task_message(
                app,
                id,
                &format!("Archiviato in {}", zip_path.to_string_lossy()),
            );
        } else {
            task_message(app, id, "Creazione dello zip non riuscita");
        }
    }

    move_all_into(tmp, Path::new(outdir));
}

pub fn enqueue(app: &AppHandle, urls: Vec<String>, subscription: bool) {
    let state: tauri::State<EngineState> = app.state();
    let mode = {
        let holder: tauri::State<SettingsHolder> = app.state();
        let m = holder.0.lockp().download_mode.clone();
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
                mode: mode.clone(),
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
