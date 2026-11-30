// Costruzione degli argomenti per yt-dlp / gallery-dl e validazione degli
// url. Tutto qui non conosce Tauri: si puo' testare con un normale cargo test.
use crate::settings::{Codec, Container, DownloadMode, Settings};
use std::path::{Path, PathBuf};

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

// riconosce sia "pinterest.com" che i sottodomini nazionali ("it.pinterest.com")
pub fn is_gallery_site(url: &str) -> bool {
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
    // siti con caroselli / gallerie di immagini: meglio gallery-dl di yt-dlp
    let is_host = |d: &str| host == d || host.ends_with(&format!(".{d}"));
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

fn build_format(s: &Settings) -> String {
    match s.download_mode {
        DownloadMode::Audio => "bestaudio/best".to_string(),
        DownloadMode::AudioTrack => "ba*".to_string(),
        DownloadMode::Subs => "best".to_string(),
        _ => {
            let h = s.quality.as_str();
            let mut base = if h == "best" || h.is_empty() {
                "bv*+ba/b".to_string()
            } else {
                format!("bv*[height<={}]+ba/b[height<={}]", h, h)
            };
            // codec effettivo: mov e avi reggono solo h264+aac, webm solo
            // vp9/vp8+opus. Se il codec scelto e' incompatibile col
            // contenitore vince il contenitore: mai due filtri vcodec
            // contrastanti nel selettore (T1.05)
            let vcodec = match s.container {
                Container::Mov | Container::Avi => Some("avc1"),
                Container::Webm => Some("vp9"),
                _ => match s.codec {
                    Codec::H264 => Some("avc1"),
                    Codec::Vp9 => Some("vp9"),
                    Codec::Av1 => Some("av01"),
                    _ => None,
                },
            };
            if let Some(v) = vcodec {
                base = base.replace("bv*", &format!("bv*[vcodec^={}]", v));
            }
            if !s.framerate.as_str().is_empty() {
                base = base.replace("bv*", &format!("bv*[fps<={}]", s.framerate.as_str()));
            }
            base
        }
    }
}

fn build_outtmpl(s: &Settings) -> String {
    let use_playlist_dir = s.playlist_subdirs;
    // %(playlist_index&...|)s: il prefisso "n - " esce solo DENTRO una
    // playlist; su un video singolo playlist_index vale NA e il prefisso
    // sparisce invece di diventare "NA - Titolo.mp4" (T1.07)
    let name = if s.number_files {
        "%(playlist_index&%(playlist_index)s - |)s%(title)s.%(ext)s".to_string()
    } else {
        "%(title)s.%(ext)s".to_string()
    };
    if use_playlist_dir {
        format!("%(playlist_title|Uploads)s/{}", name)
    } else {
        name
    }
}

// Archivio duplicati GLOBALE (T1.08): yt-dlp lo indicizza per id del video,
// non per url, quindi lo stesso video aperto da youtu.be o da youtube.com
// (o prima da solo e poi dentro una playlist) non viene riscaricato.
fn archive_path(data: &Path) -> PathBuf {
    let p = data.join("archive.txt");
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    p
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
    // immagini singole e caroselli: pinterest, instagram, reddit, imgur, ecc.
    // gestite da gallery-dl; conversione/zip fatte dopo il download
    // (postprocess_images) perche' i postprocessor di gallery-dl sono
    // limitati: "convert" non esiste e "zip" crea un solo archivio per cartella
    // NB: solo gli argomenti, il prefisso del motore lo aggiunge lo spawn.
    // La modalita' Immagini NON dirotta qui i siti video (T1.11): chi scarica
    // un link YouTube in modalita' Immagini deve ricevere il video da yt-dlp,
    // non un errore criptico da gallery-dl; a decidere e' is_gallery_site
    if is_gallery_site(&url.to_lowercase()) {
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
    let mode = if subscription { DownloadMode::Video } else { s.download_mode };
    match mode {
        DownloadMode::Audio => {
            a.push("-x".into());
            a.push("--audio-format".into());
            a.push(s.audio_fmt.as_str().to_string());
            a.push("--audio-quality".into());
            a.push(s.audio_quality.as_str().to_string());
            if s.search_audio_tags {
                a.push("--embed-metadata".into());
                a.push("--embed-thumbnail".into());
            }
        }
        DownloadMode::Subs => {
            a.push("--skip-download".into());
            a.push("--write-subs".into());
            a.push("--sub-langs".into());
            if s.sub_langs.is_empty() {
                a.push("all".into());
            } else {
                a.push(s.sub_langs.clone());
            }
        }
        DownloadMode::AudioTrack => {
            a.push("-f".into());
            a.push("ba*".into());
            a.push("--audio-multistreams".into());
        }
        _ => {
            // contenitore scelto dall'utente; il codec compatibile l'ha gia'
            // scelto build_format (T1.05): qui restano solo i filtri audio
            let c = s.container.as_str();
            let mut fmt = build_format(s);
            match s.container {
                Container::Mov | Container::Avi => {
                    fmt = fmt.replace("+ba/", "+ba[acodec^=mp4a]/");
                    fmt.push_str("/b");
                }
                Container::Webm => {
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
        a.push(archive_path(data).to_string_lossy().to_string());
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

pub fn out_dir(s: &Settings) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Codec, Container, DownloadMode, Framerate, ImgFormat, Quality};

    fn data() -> &'static Path {
        Path::new("/tmp/vd-data")
    }

    fn test_settings() -> Settings {
        let tmp = std::env::temp_dir().join("vd-tests-home");
        let _ = std::fs::create_dir_all(&tmp);
        std::env::set_var("USERPROFILE", &tmp);
        Settings::default()
    }

    /// T1.01 [CRITICO, sicurezza] Un "url" che inizia con "-" non deve poter
    /// diventare un'opzione del motore: arriva sempre dopo il separatore "--".
    #[test]
    fn t1_01_url_che_inizia_con_trattino_non_diventa_opzione() {
        let s = test_settings();
        let evil = "--batch-file=\\\\attacker.example\\share\\x.txt";
        let a = build_args(&s, evil, data(), false);
        let pos_url = a.iter().position(|x| x == evil).unwrap();
        let separated = pos_url > 0 && a[pos_url - 1] == "--";
        assert!(
            separated,
            "l'url malevolo arriva a yt-dlp come opzione: ...{:?}",
            &a[a.len().saturating_sub(3)..]
        );
    }

    /// T1.02 [CRITICO] Solo http/https devono essere accettati come sorgente.
    #[test]
    fn t1_02_schemi_non_http_rifiutati() {
        let s = test_settings();
        for bad in [
            "file:///C:/Windows/win.ini",
            "javascript:alert(1)",
            "ciao mondo",
        ] {
            let a = build_args(&s, bad, data(), false);
            assert!(
                !a.iter().any(|x| x == bad),
                "url non valido inoltrato al motore: {bad}"
            );
        }
    }

    /// T1.03 [ALTO] Il file cookie estratto dal browser arriva anche a
    /// gallery-dl: i post privati/che richiedono login non devono fallire.
    #[test]
    fn t1_03_gallery_dl_riceve_i_cookie() {
        let mut s = test_settings();
        let ck = std::env::temp_dir().join("vd-cookies-instagram.txt");
        std::fs::write(&ck, "# Netscape HTTP Cookie File\n").unwrap();
        s.cookies_file = ck.to_string_lossy().to_string();
        let a = build_args(&s, "https://www.instagram.com/p/ABC/", data(), false);
        assert!(
            a.iter().any(|x| x == "--cookies"),
            "gallery-dl avviato senza cookie: {a:?}"
        );
    }

    /// T1.04 [MEDIO] Anche limite di velocita' e tentativi valgono per
    /// gallery-dl.
    #[test]
    fn t1_04_gallery_dl_rispetta_limite_velocita() {
        let mut s = test_settings();
        s.speed_limit = "1M".into();
        let a = build_args(&s, "https://it.pinterest.com/pin/123/", data(), false);
        assert!(
            a.iter().any(|x| x == "--limit-rate" || x.starts_with("-r")),
            "limite di velocita' ignorato per gallery-dl: {a:?}"
        );
    }

    /// T1.05 [MEDIO] Codec e contenitore in conflitto non producono un
    /// selettore impossibile: codec VP9 + contenitore MOV => "bv*[vcodec^=
    /// avc1][vcodec^=vp9]" non soddisfa nessun formato e ricade su "b".
    #[test]
    fn t1_05_codec_e_contenitore_non_si_contraddicono() {
        let mut s = test_settings();
        s.codec = Codec::Vp9;
        s.container = Container::Mov;
        let a = build_args(&s, "https://www.youtube.com/watch?v=x", data(), false);
        let f = &a[a.iter().position(|x| x == "-f").unwrap() + 1];
        let both = f.contains("vcodec^=vp9") && f.contains("vcodec^=avc1");
        assert!(!both, "selettore impossibile: {f}");
    }

    /// T1.06 [MEDIO] framerate non validato finirebbe nel selettore -f:
    /// un valore che non e' 30 o 60 torna al default al caricamento.
    #[test]
    fn t1_06_framerate_validato() {
        let s: Settings = serde_json::from_str(r#"{"framerate":"60]+ba/b["}"#).unwrap();
        let f = build_format(&s);
        assert!(
            !f.contains("60]+ba/b["),
            "valore non validato iniettato nel selettore: {f}"
        );
        // i valori leciti passano
        let mut ok = test_settings();
        ok.framerate = Framerate::Fps60;
        assert!(build_format(&ok).contains("fps<=60"));
    }

    /// T1.07 [BASSO] "Numera i file" su un video singolo non produce
    /// "NA - Titolo.mp4": il prefisso esce solo dentro una playlist.
    #[test]
    fn t1_07_numerazione_non_produce_na_sui_video_singoli() {
        let mut s = test_settings();
        s.number_files = true;
        let t = build_outtmpl(&s);
        assert!(
            t.contains("playlist_index&") || !t.contains("%(playlist_index)s - "),
            "template che genera 'NA - ' sui video singoli: {t}"
        );
    }

    /// T1.08 [MEDIO] "Salta i duplicati" usa UN archivio globale: lo stesso
    /// video aperto da youtu.be e da youtube.com non viene riscaricato.
    #[test]
    fn t1_08_archivio_duplicati_condiviso() {
        let s = test_settings();
        let a = build_args(&s, "https://youtu.be/dQw4w9WgXcQ", data(), false);
        let b = build_args(&s, "https://www.youtube.com/watch?v=dQw4w9WgXcQ", data(), false);
        let pa = &a[a.iter().position(|x| x == "--download-archive").unwrap() + 1];
        let pb = &b[b.iter().position(|x| x == "--download-archive").unwrap() + 1];
        assert_eq!(pa, pb, "archivi separati: il duplicato non viene riconosciuto");
    }

    /// T1.09 [OK atteso] Caso base: video al meglio in mp4.
    #[test]
    fn t1_09_caso_base_video() {
        let s = test_settings();
        let a = build_args(&s, "https://www.youtube.com/watch?v=x", data(), false);
        assert!(a.contains(&"--newline".to_string()));
        assert!(a.contains(&"bv*+ba/b".to_string()));
        assert_eq!(a.last().unwrap(), "https://www.youtube.com/watch?v=x");
    }

    /// T1.10 [OK atteso] Modalita' audio: estrazione mp3 qualita' 0.
    #[test]
    fn t1_10_caso_base_audio() {
        let mut s = test_settings();
        s.download_mode = DownloadMode::Audio;
        let a = build_args(&s, "https://soundcloud.com/a/b", data(), false);
        assert!(a.windows(2).any(|w| w[0] == "--audio-format" && w[1] == "mp3"));
    }

    /// T1.11 [BASSO] La modalita' "Immagini" NON dirotta su gallery-dl i link
    /// YouTube/Vimeo, che gallery-dl non supporta: l'utente riceveva un errore
    /// criptico invece del video.
    #[test]
    fn t1_11_modalita_immagini_su_sito_video() {
        let mut s = test_settings();
        s.download_mode = DownloadMode::Images;
        let a = build_args(&s, "https://www.youtube.com/watch?v=x", data(), false);
        assert!(
            a.contains(&"--newline".to_string()),
            "link video mandato a gallery-dl in modalita' Immagini: {a:?}"
        );
    }

    /// La modalita' Immagini continua a funzionare per i siti di gallerie.
    #[test]
    fn immagini_su_sito_galleria_usa_gallery_dl() {
        let mut s = test_settings();
        s.download_mode = DownloadMode::Images;
        let a = build_args(&s, "https://www.instagram.com/p/ABC/", data(), false);
        assert!(a.contains(&"--directory".to_string()));
    }

    /// T2.08 [OK atteso] Sottodomini nazionali Pinterest; un dominio che
    /// CONTIENE il nome non basta.
    #[test]
    fn t2_08_gallery_sottodomini() {
        assert!(is_gallery_site("https://it.pinterest.com/pin/1/"));
        assert!(is_gallery_site("https://www.instagram.com/p/x/"));
        assert!(!is_gallery_site("https://evil.com/?r=instagram.com"));
        assert!(!is_gallery_site("https://instagram.com.evil.com/x"));
    }

    /// T2.09 [BASSO] Host con porta o credenziali non riconosciuti.
    #[test]
    fn t2_09_gallery_con_porta() {
        assert!(is_gallery_site("https://www.instagram.com:443/p/x/"));
    }

    /// La qualita' e il formato immagini restano argomenti lecitil.
    #[test]
    fn qualita_e_formato_immagini() {
        let mut s = test_settings();
        s.quality = Quality::Q1080;
        s.img_format = ImgFormat::Webp;
        let a = build_args(&s, "https://www.youtube.com/watch?v=x", data(), false);
        let f = &a[a.iter().position(|x| x == "-f").unwrap() + 1];
        assert!(f.contains("height<=1080"), "qualita' ignorata: {f}");
        assert_eq!(s.img_format.as_str(), "webp");
    }
}
