//! Banco di prova del motore di VideoDownloader.
//! `extracted.rs` e' generato da extract.py copiando il codice reale.
pub mod extracted;
pub use extracted::*;

/// Settings di default con USERPROFILE puntato a una cartella temporanea,
/// cosi' out_dir() non scrive nel profilo reale.
pub fn test_settings() -> Settings {
    let tmp = std::env::temp_dir().join("vd-tests-home");
    let _ = std::fs::create_dir_all(&tmp);
    std::env::set_var("USERPROFILE", &tmp);
    Settings::default()
}

pub fn blank_task() -> Task {
    Task {
        id: 1,
        url: String::new(),
        mode: "video".into(),
        status: "attivo".into(),
        progress: 0.0,
        speed: String::new(),
        eta: String::new(),
        title: String::new(),
        file: String::new(),
        message: String::new(),
        subscription: false,
    }
}
