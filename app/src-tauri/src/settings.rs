use serde::{Deserialize, Serialize};

fn default_true() -> bool {
    true
}

// Enum per i campi di impostazioni che hanno un insieme chiuso di valori:
// un valore non valido (settings.json a mano, versione vecchia, patch del
// frontend manipolata) torna al default del campo invece di arrivare al
// motore dentro un selettore -f (T1.05, T1.06).
macro_rules! str_enum {
    ($name:ident, default = $default:literal, { $($variant:ident = $s:literal,)+ }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name {
            $($variant,)+
            // valore non riconosciuto: si comporta come il default
            Invalid,
        }
        impl $name {
            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $s,)+
                    $name::Invalid => $default,
                }
            }
        }
        impl Default for $name {
            fn default() -> Self {
                <$name>::parse($default)
            }
        }
        impl $name {
            fn parse(s: &str) -> Self {
                match s {
                    $($s => $name::$variant,)+
                    _ => $name::Invalid,
                }
            }
        }
        impl Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, ser: S) -> Result<S::Ok, S::Error> {
                ser.serialize_str(self.as_str())
            }
        }
        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = String::deserialize(d)?;
                Ok(<$name>::parse(&s))
            }
        }
    };
}

str_enum!(DownloadMode, default = "video", {
    Video = "video",
    Audio = "audio",
    Subs = "subs",
    AudioTrack = "audio_track",
    Images = "images",
});

str_enum!(Quality, default = "best", {
    Best = "best",
    Q4320 = "4320",
    Q2160 = "2160",
    Q1440 = "1440",
    Q1080 = "1080",
    Q720 = "720",
    Q480 = "480",
    Q360 = "360",
    Q240 = "240",
    Q144 = "144",
});

str_enum!(Framerate, default = "", {
    Auto = "",
    Fps30 = "30",
    Fps60 = "60",
});

str_enum!(Codec, default = "", {
    Auto = "",
    H264 = "h264",
    Vp9 = "vp9",
    Av1 = "av1",
});

str_enum!(Container, default = "auto", {
    Auto = "auto",
    Mp4 = "mp4",
    Mkv = "mkv",
    Webm = "webm",
    Mov = "mov",
    Avi = "avi",
});

str_enum!(AudioFmt, default = "mp3", {
    Mp3 = "mp3",
    M4a = "m4a",
    Opus = "opus",
});

str_enum!(AudioQuality, default = "0", {
    Best = "0",
    K320 = "320K",
    K192 = "192K",
    K128 = "128K",
});

str_enum!(ImgFormat, default = "", {
    Auto = "",
    Jpg = "jpg",
    Png = "png",
    Webp = "webp",
});

str_enum!(ImgContainer, default = "folder", {
    Folder = "folder",
    Zip = "zip",
});

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub language: String,
    pub download_mode: DownloadMode,
    pub quality: Quality,
    pub framerate: Framerate,
    pub codec: Codec,
    pub container: Container,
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
    // formato audio per il download audio
    pub audio_fmt: AudioFmt,
    // qualita' audio utente: "0" (VBR migliore) | 320K | 192K | 128K
    pub audio_quality: AudioQuality,
    // lingue sottotitoli ("it,en"; vuoto = tutte/di default)
    pub sub_langs: String,
    // video VR/360: forza mp4 e incorpora i metadati
    pub svg360: bool,
    // controlla aggiornamenti all'avvio
    pub check_updates: bool,
    // immagini: formato di conversione (auto | jpg | png | webp)
    pub img_format: ImgFormat,
    // immagini: contenitore (folder | zip per i caroselli)
    pub img_container: ImgContainer,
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
            download_mode: DownloadMode::Video,
            quality: Quality::Best,
            framerate: Framerate::Auto,
            codec: Codec::Auto,
            container: Container::Auto,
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
            audio_fmt: AudioFmt::Mp3,
            audio_quality: AudioQuality::Best,
            sub_langs: String::new(),
            svg360: false,
            check_updates: true,
            img_format: ImgFormat::Auto,
            img_container: ImgContainer::Folder,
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

#[cfg(test)]
mod tests {
    use super::*;

    // un valore non valido nel json non arriva al motore: torna il default
    #[test]
    fn valore_non_valido_torna_al_default() {
        let s: Settings = serde_json::from_str(r#"{"framerate":"60]+ba/b["}"#).unwrap();
        assert_eq!(s.framerate.as_str(), "");
        let s2: Settings =
            serde_json::from_str(r#"{"codec":"h264","container":"zip"}"#).unwrap();
        assert_eq!(s2.codec, Codec::H264);
        assert_eq!(s2.container.as_str(), "auto");
        let s3: Settings = serde_json::from_str(r#"{"codec":"h264"}"#).unwrap();
        assert_eq!(s3.codec, Codec::H264);
    }

    // il round-trip conserva i valori e non introduce "Invalid" nel json
    #[test]
    fn round_trip_enum() {
        let s = Settings {
            download_mode: DownloadMode::AudioTrack,
            container: Container::Webm,
            ..Settings::default()
        };
        let text = serde_json::to_string(&s).unwrap();
        assert!(text.contains(r#""download_mode":"audio_track""#));
        assert!(text.contains(r#""container":"webm""#));
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.download_mode, DownloadMode::AudioTrack);
        assert_eq!(back.container, Container::Webm);
    }
}
