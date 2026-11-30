// Post-elaborazione delle immagini scaricate da gallery-dl: conversione al
// formato scelto, zip per i caroselli, spostamento nella destinazione.
// Nucleo puro (solo std + image + zip), senza Tauri.
use crate::settings::{ImgContainer, Settings};
use std::path::{Path, PathBuf};

const IMG_EXTS: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "bmp"];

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
pub fn zip_files(files: &[PathBuf], zip_path: &Path) -> bool {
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
                && std::fs::copy(&p, &target).is_ok()
            {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
}

// Elabora i file scaricati da gallery-dl nella cartella temporanea del task
// (conversione al formato scelto, zip per i caroselli) e li sposta nella
// destinazione finale. I messaggi per l'utente passano da `on_message`:
// il nucleo non conosce l'app.
pub fn postprocess_core(
    settings: &Settings,
    tmp: &Path,
    outdir: &str,
    on_message: &mut dyn FnMut(&str),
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
    let target = settings.img_format.as_str().to_string();
    let mut fail = 0usize;
    if !target.is_empty() {
        for f in &files {
            if !convert_image(f, &target) {
                fail += 1;
            }
        }
        if fail > 0 {
            on_message(&format!(
                "Immagini: {fail} conversioni non riuscite (file lasciati nel formato originale)"
            ));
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
    if settings.img_container == ImgContainer::Zip {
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
            on_message(&format!("Archiviato in {}", zip_path.to_string_lossy()));
        } else {
            on_message("Creazione dello zip non riuscita");
        }
    }

    move_all_into(tmp, Path::new(outdir));
}
