# Test di rottura — VideoDownloader

Ogni test descrive il comportamento **corretto**. Un test rosso è un bug riprodotto sul codice
attuale; il lavoro di riparazione è finito quando sono tutti verdi.

Stato al 30/11/2026, sul codice in `app/` (con le modifiche non ancora committate di engine.rs):
**40 test automatici, 32 falliscono** (18 su 25 nel motore, 14 su 15 nell'interfaccia).

## 1. Motore (Rust): `rust-engine/`

`extract.py` copia le funzioni "pure" vere da `app/src-tauri/src` (build_args, build_format,
parse_progress, percent_decode, ...) in `src/extracted.rs`, così i test girano sul codice reale
senza compilare Tauri. I test di concorrenza (T3) riproducono la stessa logica di `run_task` con
thread e processi veri.

```
cd tests\rust-engine
python extract.py
cargo test --no-fail-fast
```

Su Windows T3.03 e T3.04 usano `sleep` e `python3`: con Git Bash nel PATH funzionano; altrimenti
lanciali da WSL o salta con `cargo test -- --skip t3_03 --skip t3_04`.

## 2. Interfaccia (JS): `ui/`

Carica `app/src/index.html` + `app.js` in jsdom con un backend Tauri finto che si comporta come
quello Rust (`save_settings` sostituisce tutte le impostazioni).

```
cd tests\ui
npm install
npm test
```

## 3. Prove manuali: `manual/`

`CHECKLIST.md` (casi che richiedono Windows/WebView2) e `check-ambiente.ps1` (cosa trova l'app
sul PC: yt-dlp, gallery-dl, ffmpeg, Pillow, alias "python" del Microsoft Store).

## Dopo il refactor

Quando le funzioni passeranno in moduli senza dipendenze Tauri (piano, fase 2), questi test
diventano `#[cfg(test)]` dentro il crate e `extract.py` si può eliminare.
