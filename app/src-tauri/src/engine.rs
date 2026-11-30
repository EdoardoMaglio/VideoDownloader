// Motore di download: coda dei task, processi yt-dlp / gallery-dl,
// progresso analizzato riga per riga, pausa / ripresa / annullamento.
use serde::Serialize;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use crate::settings::{Settings, SettingsHolder};

pub const EVT_TASKS: &str = "dl://tasks";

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

pub struct EngineState {
    pub tasks: Mutex<Vec<Task>>,
    pub children: Mutex<HashMap<u64, Child>>,
    pub active: AtomicUsize,
    pub next_id: AtomicU64,
    pub awake: AtomicBool,
    pub busy: AtomicBool,
    pub data_dir: Mutex<PathBuf>,
}

impl EngineState {
    pub fn new() -> Self {
        Self {
            tasks: Mutex::new(Vec::new()),
            children: Mutex::new(HashMap::new()),
            active: AtomicUsize::new(0),
            next_id: AtomicU64::new(1),
            awake: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            data_dir: Mutex::new(PathBuf::from(".")),
        }
    }

    pub fn snap(&self) -> (Vec<Task>, usize, bool) {
        let tasks = self.tasks.lock().unwrap().clone();
        let active = tasks.iter().filter(|t| t.status == "attivo").count();
        let busy = tasks.iter().any(|t| t.status == "attivo" || t.status == "attesa");
        (tasks, active, busy)
    }

    fn push_state(&self, app: &AppHandle) {
        let (tasks, active, busy) = self.snap();
        self.busy.store(busy, Ordering::SeqCst);
        let _ = app.emit(EVT_TASKS, json_tasks(&tasks, active));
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
    let host = u.split('/').next().unwrap_or("");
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
    let mut guard = CACHE.lock().unwrap();
    if let Some(v) = guard.as_ref() {
        return v.clone();
    }
    let resolved = detect_ytdlp();
    *guard = Some(resolved.clone());
    resolved
}

fn find_gallery_dl() -> Vec<String> {
    static CACHE: Mutex<Option<Vec<String>>> = Mutex::new(None);
    let mut guard = CACHE.lock().unwrap();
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
    let outdir = out_dir(s);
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

pub fn keep_awake(on: bool) {
    #[cfg(windows)]
    {
        use windows::Win32::System::Power::{
            SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
        };
        unsafe {
            if on {
                SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
            } else {
                SetThreadExecutionState(ES_CONTINUOUS);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = on;
}

fn parse_progress(line: &str, t: &mut Task) {
    if let Some(pos) = line.find('%') {
        let before = &line[..pos];
        let start = before.rfind(' ').map(|i| i + 1).unwrap_or(0);
        if let Ok(v) = before[start..].trim().parse::<f32>() {
            t.progress = v.clamp(0.0, 100.0);
        }
    }
    if let Some(i) = line.find("at ") {
        let rest = &line[i + 3..];
        let end = rest.find("ETA").unwrap_or(rest.len());
        let spd = rest[..end].trim().to_string();
        if !spd.is_empty() {
            t.speed = spd;
        }
    }
    if let Some(j) = line.find("ETA ") {
        t.eta = line[j + 4..].trim().to_string();
    }
}

fn set_status(state: &EngineState, id: u64, status: &str) -> bool {
    let mut tasks = state.tasks.lock().unwrap();
    match tasks.iter_mut().find(|t| t.id == id) {
        Some(t) => {
            t.status = status.into();
            true
        }
        None => false,
    }
}

fn finalize(app: &AppHandle, id: u64, code: i32) {
    let state: tauri::State<EngineState> = app.state();
    let mut status = String::from("errore");
    {
        let mut tasks = state.tasks.lock().unwrap();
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
            let s = holder.0.lock().unwrap().clone();
            s
        };
        let file = {
            let tasks = state.tasks.lock().unwrap();
            tasks
                .iter()
                .find(|t| t.id == id)
                .map(|t| t.file.clone())
                .unwrap_or_default()
        };
        generate_m3u(&file, &settings);
        if settings.notify_on_complete {
            let title = {
                let tasks = state.tasks.lock().unwrap();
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
    state.push_state(app);
}

fn run_task(app: AppHandle, id: u64, url: String, subscription: bool) {
    let state: tauri::State<EngineState> = app.state();
    // attende uno slot libero in base ai download simultanei
    loop {
        let max_c = {
            let holder: tauri::State<SettingsHolder> = app.state();
            let m = holder.0.lock().unwrap().max_concurrent as usize;
            m
        };
        if state.active.load(Ordering::SeqCst) < max_c.max(1) {
            break;
        }
        thread::sleep(Duration::from_millis(300));
        let still_queued = state
            .tasks
            .lock()
            .unwrap()
            .iter()
            .any(|t| t.id == id && (t.status == "attesa" || t.status == "attivo"));
        if !still_queued {
            return;
        }
    }
    set_status_run(&app, id);
    state.active.fetch_add(1, Ordering::SeqCst);
    {
        let holder: tauri::State<SettingsHolder> = app.state();
        let prevent = holder.0.lock().unwrap().prevent_sleep;
        if !state.awake.swap(true, Ordering::SeqCst) && prevent {
            keep_awake(true);
        }
    }
    state.push_state(&app);

    let settings = {
        let holder: tauri::State<SettingsHolder> = app.state();
        let s = holder.0.lock().unwrap().clone();
        s
    };
    let data = state.data_dir.lock().unwrap().clone();
    let engine = if is_gallery_site(&url.to_lowercase()) || settings.download_mode == "images" {
        find_gallery_dl()
    } else {
        find_engine(&settings)
    };
    let gallery_mode =
        is_gallery_site(&url.to_lowercase()) || settings.download_mode == "images";
    let outdir_str = out_dir(&settings);
    let before: std::collections::HashSet<std::path::PathBuf> = if gallery_mode {
        snapshot_dir(Path::new(&outdir_str))
    } else {
        Default::default()
    };
    let args = build_args(&settings, &url, &data, subscription);
    elog(
        &app,
        &format!(
            "[spawn] engine={engine:?} gallery={gallery_mode} url={url} args={args:?}"
        ),
    );

    let mut spawned: Option<(Child, Option<BufReader<ChildStdout>>)> = None;
    if let Some(engine_exe) = engine.first() {
        let mut cmd = Command::new(engine_exe);
        cmd.args(&engine[1..])
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(0x08000000);
        match cmd.spawn() {
            Ok(mut ch) => {
                use std::process::ChildStdout;
                let stdout: Option<BufReader<ChildStdout>> =
                    ch.stdout.take().map(BufReader::new);
                spawned = Some((ch, stdout));
            }
            Err(e) => {
                let mut tasks = state.tasks.lock().unwrap();
                if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
                    t.status = "errore".into();
                    t.message = format!("Impossibile avviare il motore di download: {}", e);
                }
            }
        }
    }

    if let Some((ch, stdout)) = spawned {
        let mut ch = ch;
        // lo stderr va letto: contiene gli ERROR di yt-dlp; se il pipe si
        // riempie il processo figlio resta bloccato
        let stderr = ch.stderr.take().map(std::io::BufReader::new);
        state.children.lock().unwrap().insert(id, ch);

        {
            let app_err = app.clone();
            thread::spawn(move || {
                let st: tauri::State<EngineState> = app_err.state();
                let Some(mut err) = stderr else {
                    return;
                };
                // si legge FINO A EOF: fermarsi al primo errore chiuderebbe la
                // pipe e ucciderebbe il motore alla scrittura successiva
                // (un'immagine mancante interromperebbe tutto il carosello)
                loop {
                    let mut line = String::new();
                    match err.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let line = line.trim_end();
                            if line.contains("ERROR") || line.contains("[error]") {
                                elog(&app_err, &format!("[err] {line}"));
                                let mut tasks = st.tasks.lock().unwrap();
                                if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
                                    if t.status == "attivo" {
                                        // resta l'ultimo errore utile; lo stato
                                        // lo decide finalize() dal codice d'uscita
                                        t.message = line.chars().take(300).collect();
                                    }
                                }
                                drop(tasks);
                                st.push_state(&app_err);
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
                        let mut tasks = state.tasks.lock().unwrap();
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
                        let snapshot = t.clone();
                        drop(tasks);
                        let (tasks_all, active, busy) = state.snap();
                        let _ = app.emit(EVT_TASKS, json_tasks(&tasks_all, active));
                        state.busy.store(busy, Ordering::SeqCst);
                        let _ = snapshot;
                    }
                }
            }
        }

        let code = {
            let mut guard = state.children.lock().unwrap();
            match guard.remove(&id) {
                Some(mut ch) => ch.wait().ok().and_then(|st| st.code()).unwrap_or(-1),
                None => -1,
            }
        };
        let _ = id;
        elog(&app, &format!("[exit] code={code}"));
        if code == 0 && gallery_mode {
            postprocess_images(&app, &settings, &outdir_str, &before, id);
        }
        finalize(&app, id, code);
    } else {
        finalize(&app, id, -1);
    }

    let was_last = state.active.fetch_sub(1, Ordering::SeqCst) == 1;
    if was_last && state.awake.swap(false, Ordering::SeqCst) {
        keep_awake(false);
    }
    state.push_state(&app);
}

fn set_status_run(app: &AppHandle, id: u64) {
    let state: tauri::State<EngineState> = app.state();
    let mut tasks = state.tasks.lock().unwrap();
    if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
        t.status = "attivo".into();
        t.progress = 0.0;
        t.speed.clear();
        t.eta.clear();
        t.message.clear();
    }
}

// log diagnostico del motore in app_data_dir/logs/engine.log
fn elog(app: &AppHandle, line: &str) {
    use tauri::Manager;
    use std::io::Write;
    if let Some(dir) = app.path().app_data_dir().ok().map(|d| d.join("logs")) {
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("engine.log"))
        {
            let _ = writeln!(f, "{line}");
        }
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

fn snapshot_dir(dir: &Path) -> std::collections::HashSet<std::path::PathBuf> {
    let mut out = std::collections::HashSet::new();
    snapshot_walk(dir, &mut out);
    out
}

fn snapshot_walk(dir: &Path, out: &mut std::collections::HashSet<std::path::PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                snapshot_walk(&p, out);
            } else {
                out.insert(p);
            }
        }
    }
}

fn task_message(app: &AppHandle, id: u64, msg: &str) {
    let state: tauri::State<EngineState> = app.state();
    let mut tasks = state.tasks.lock().unwrap();
    if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
        t.message = msg.chars().take(220).collect();
    }
}

// python + Pillow: converte un'immagine nel formato scelto e cancella l'originale
fn py_convert(path: &Path, target: &str) -> bool {
    let target_ext = format!(".{}", target);
    let cur_ext = path
        .extension()
        .map(|x| x.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if cur_ext == target || (target == "jpg" && cur_ext == "jpeg") {
        return true; // gia' nel formato richiesto
    }
    let code = "import sys,os;from PIL import Image;p=sys.argv[1];r,e=os.path.splitext(p);o=r+sys.argv[2];im=Image.open(p);im.convert('RGB').save(o,'JPEG',quality=90) if sys.argv[2]=='.jpg' else im.save(o);os.remove(p)";
    Command::new("python")
        .args(["-c", code])
        .arg(path.to_string_lossy().as_ref())
        .arg(&target_ext)
        .creation_flags(0x08000000)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

// python: crea uno zip con i file del carosello e cancella gli originali
fn py_zip(files: &[std::path::PathBuf], zip_path: &Path) -> bool {
    let list = files
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("|");
    let code = "import sys,os,zipfile;parts=sys.argv[1].split('|');z=zipfile.ZipFile(sys.argv[2],'w',zipfile.ZIP_DEFLATED);[z.write(f,os.path.basename(f)) for f in parts];z.close();[os.remove(f) for f in parts]";
    Command::new("python")
        .args(["-c", code])
        .arg(&list)
        .arg(zip_path.to_string_lossy().as_ref())
        .creation_flags(0x08000000)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn postprocess_images(
    app: &AppHandle,
    settings: &Settings,
    outdir: &str,
    before: &std::collections::HashSet<std::path::PathBuf>,
    id: u64,
) {
    let mut files = Vec::new();
    let root = Path::new(outdir);
    if let Ok(rd) = std::fs::read_dir(root) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                continue;
            }
            if !before.contains(&p) {
                let ext = p
                    .extension()
                    .map(|x| x.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                if IMG_EXTS.contains(&ext.as_str()) {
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
            if !py_convert(f, &target) {
                fail += 1;
            }
        }
        if fail > 0 {
            task_message(
                app,
                id,
                &format!(
                    "Immagini: {fail} conversioni non riuscite (serve Pillow: py -m pip install pillow)"
                ),
            );
        }
        if target != "gif" {
            // ricava l'elenco aggiornato: i convertiti hanno estensione nuova
            let mut conv = Vec::new();
            for f in &files {
                let stem = f.with_extension("");
                let np = stem.with_extension(&target);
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
            format!("{}_e_{}_altri", stem, files.len() - 1)
        } else {
            stem
        };
        let zip_path = root.join(format!("{name}.zip"));
        if py_zip(&files, &zip_path) {
            task_message(
                app,
                id,
                &format!("Archiviato in {}", zip_path.to_string_lossy()),
            );
        } else {
            task_message(app, id, "Creazione dello zip non riuscita");
        }
    }
}

pub fn enqueue(app: &AppHandle, urls: Vec<String>, subscription: bool) {
    let state: tauri::State<EngineState> = app.state();
    let mode = {
        let holder: tauri::State<SettingsHolder> = app.state();
        let m = holder.0.lock().unwrap().download_mode.clone();
        m
    };
    let mut to_start: Vec<(u64, String)> = Vec::new();
    {
        let mut tasks = state.tasks.lock().unwrap();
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
            to_start.push((id, u));
        }
    }
    for (id, u) in to_start {
        let app2 = app.clone();
        thread::spawn(move || run_task(app2, id, u, subscription));
    }
    state.push_state(app);
}

pub fn control(app: &AppHandle, id: u64, action: &str) -> bool {
    let state: tauri::State<EngineState> = app.state();
    let result = match action {
        "annulla" | "pausa" => {
            let mut children = state.children.lock().unwrap();
            if let Some(ch) = children.get_mut(&id) {
                let _ = ch.kill();
            }
            drop(children);
            let mut tasks = state.tasks.lock().unwrap();
            if let Some(t) = tasks.iter_mut().find(|t| t.id == id) {
                if t.status == "attivo" {
                    t.status = if action == "annulla" { "annullato" } else { "pausa" }.into();
                    t.speed.clear();
                    t.eta.clear();
                } else if action == "annulla" {
                    t.status = "annullato".into();
                }
            }
            true
        }
        "riprendi" => {
            let found = {
                let tasks = state.tasks.lock().unwrap();
                tasks
                    .iter()
                    .find(|t| t.id == id && t.status == "pausa")
                    .map(|t| (t.url.clone(), t.subscription))
            };
            let Some((url, sub)) = found else {
                return false;
            };
            let state_inner = app.state::<EngineState>();
            set_status(&state_inner, id, "attesa");
            let app2 = app.clone();
            thread::spawn(move || run_task(app2, id, url, sub));
            true
        }
        "rimuovi" => {
            let mut children = state.children.lock().unwrap();
            if let Some(ch) = children.get_mut(&id) {
                let _ = ch.kill();
            }
            drop(children);
            state.tasks.lock().unwrap().retain(|t| t.id != id);
            true
        }
        "ripulisci" => {
            state
                .tasks
                .lock()
                .unwrap()
                .retain(|t| matches!(t.status.as_str(), "attivo" | "attesa"));
            true
        }
        _ => false,
    };
    state.push_state(app);
    result
}

pub fn kill_all(app: &AppHandle) {
    let state: tauri::State<EngineState> = app.state();
    let mut children = state.children.lock().unwrap();
    for (_, ch) in children.iter_mut() {
        let _ = ch.kill();
    }
    children.clear();
}

pub fn start_poller(app: AppHandle) {
    thread::spawn(move || loop {
        let (subs, minutes) = {
            let holder: tauri::State<SettingsHolder> = app.state();
            let s = holder.0.lock().unwrap();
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
            let existing = existing.lock().unwrap().clone();
            let new_urls: Vec<String> =
                subs.into_iter().filter(|u| !existing.contains(u)).collect();
            if !new_urls.is_empty() {
                enqueue(&app, new_urls, true);
            }
        }
        thread::sleep(Duration::from_secs(minutes.max(5) * 60));
    });
}
