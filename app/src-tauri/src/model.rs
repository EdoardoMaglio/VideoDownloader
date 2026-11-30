// Strutture dati condivise dal nucleo: nessuna dipendenza da Tauri.
use serde::{Deserialize, Serialize};

// Un elemento della coda di download, cosi' come lo vede l'interfaccia.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Task {
    pub id: u64,
    pub url: String,
    // video | audio | subs | audio_track | images (solo informativo)
    pub mode: String,
    pub status: String,
    pub progress: f32,
    pub speed: String,
    pub eta: String,
    pub title: String,
    pub file: String,
    pub message: String,
    pub subscription: bool,
}
