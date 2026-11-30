// Playlist M3U accanto ai file scaricati di una cartella. Nucleo puro.
use crate::settings::Settings;
use std::path::Path;

pub fn generate_m3u(file: &str, settings: &Settings) {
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
