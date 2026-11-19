// Avvio dell'app Windows: in release senza finestra console.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    videodownloader_lib::run();
}
