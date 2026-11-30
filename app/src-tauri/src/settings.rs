use serde::{Deserialize, Serialize};

fn default_true() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub language: String,
    // video | audio | subs | audio_track
    pub download_mode: String,
    // best | 4320 | 2160 | 1440 | 1080 | 720 | 480 | 360 | 240 | 144
    pub quality: String,
    // "" | 30 | 60
    pub framerate: String,
    // "" | h264 | vp9 | av1
    pub codec: String,
    // auto | mp4 | mkv | webm | mov | avi
    pub container: String,
    pub save_dir: String,
    pub max_concurrent: u32,
    pub autoplay: bool,
    pub prevent_sleep: bool,
    pub playlist_subdirs: bool,
    pub number_files: bool,
    pub skip_duplicates: bool,
    pub make_m3u: bool,
    pub embed_subs: bool,
    pub search_audio_tags: bool,
    pub notify_on_complete: bool,
    pub confirm_exit: bool,
    pub start_with_system: bool,
    pub cookies_file: String,
    pub subscriptions: Vec<String>,
    pub poll_minutes: u64,
    // adblock integrato nel browser (porting di AegisBlock)
    #[serde(default = "default_true")]
    pub adblock: bool,
    // limite di velocita' ("" = illimitata; es. 512K, 1M, 5M)
    pub speed_limit: String,
    // tentativi automatici yt-dlp per singolo download
    pub retries: u32,
    // alla chiusura della finestra: nascondi nel vassoio invece di uscire
    pub close_to_tray: bool,
    // formato audio per il download audio: mp3 | m4a | opus
    pub audio_fmt: String,
    // qualita' audio utente: "0" (VBR migliore) | 320K | 192K | 128K
    pub audio_quality: String,
    // lingue sottotitoli ("it,en"; vuoto = tutte/di default)
    pub sub_langs: String,
    // video VR/360: forza mp4 e incorpora i metadati
    pub svg360: bool,
    // controlla aggiornamenti all'avvio
    pub check_updates: bool,
    // immagini: formato di conversione ("" = auto | jpg | png | webp)
    pub img_format: String,
    // immagini: contenitore (folder | zip per i caroselli)
    pub img_container: String,
    // identita' create con email temporanee (mail.tm)
    pub temp_accounts: Vec<TempAccount>,
    // posizione scelta dall'utente per yt-dlp (opzionale)
    pub custom_engine: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct TempAccount {
    pub label: String,
    pub address: String,
    pub password: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "it".into(),
            download_mode: "video".into(),
            quality: "best".into(),
            framerate: String::new(),
            codec: String::new(),
            container: "auto".into(),
            save_dir: String::new(),
            max_concurrent: 2,
            autoplay: true,
            prevent_sleep: true,
            playlist_subdirs: true,
            number_files: false,
            skip_duplicates: true,
            make_m3u: false,
            embed_subs: false,
            search_audio_tags: true,
            notify_on_complete: true,
            confirm_exit: true,
            start_with_system: false,
            cookies_file: String::new(),
            adblock: true,
            speed_limit: String::new(),
            retries: 10,
            close_to_tray: false,
            audio_fmt: "mp3".into(),
            audio_quality: "0".into(),
            sub_langs: String::new(),
            svg360: false,
            check_updates: true,
            img_format: String::new(),
            img_container: "folder".into(),
            temp_accounts: Vec::new(),
            subscriptions: Vec::new(),
            poll_minutes: 30,
            custom_engine: String::new(),
        }
    }
}

#[derive(Default)]
pub struct SettingsHolder(pub std::sync::Mutex<Settings>);

pub fn settings_path(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    use tauri::Manager;
    app.path()
        .app_data_dir()
        .ok()
        .map(|d| d.join("settings.json"))
}

pub fn load_settings(app: &tauri::AppHandle) -> Settings {
    if let Some(p) = settings_path(app) {
        if let Ok(text) = std::fs::read_to_string(&p) {
            if let Ok(s) = serde_json::from_str::<Settings>(&text) {
                return s;
            }
        }
        // principale assente o corrotto (es. scrittura troncata): ripristino
        // dalla copia di riserva invece di ripartire dai valori di fabbrica
        let bak = p.with_extension("json.bak");
        if let Ok(text) = std::fs::read_to_string(&bak) {
            if let Ok(s) = serde_json::from_str::<Settings>(&text) {
                return s;
            }
        }
    }
    Settings::default()
}

// Scrittura atomica: prima la copia di riserva del file buono, poi il nuovo
// contenuto su un .tmp e solo alla fine la rinomina. Un'interruzione a meta'
// lascia intatto il principale (o al peggio un .bak valido).
pub fn store_settings(app: &tauri::AppHandle, s: &Settings) {
    if let Some(p) = settings_path(app) {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let Ok(text) = serde_json::to_string_pretty(s) else {
            return;
        };
        let tmp = p.with_extension("json.tmp");
        let bak = p.with_extension("json.bak");
        if p.is_file() {
            let _ = std::fs::copy(&p, &bak);
        }
        if std::fs::write(&tmp, &text).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}
