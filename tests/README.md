# Test di rottura — VideoDownloader

Ogni test descrive il comportamento **corretto**. Un test rosso è un bug riprodotto sul codice
attuale; il lavoro di riparazione è finito quando sono tutti verdi.

## 1. Motore (Rust): dentro il crate `app/src-tauri`

I test vivono nel crate stesso (fase 2 del piano): unit test `#[cfg(test)]` nei moduli puri
(`args.rs`, `progress.rs`, `browser.rs`, `settings.rs`) e test di integrazione dei processi in
`app/src-tauri/tests/t3_concorrenza_processi.rs`. Nessuna estrazione: si testa il codice reale.

```
cd app\src-tauri
cargo test
```

## 2. Interfaccia (JS): `ui/`

Carica `app/src/index.html` + `app.js` in jsdom con un backend Tauri finto che si comporta come
quello Rust (`update_settings` applica la patch solo sui campi inviati).

```
cd tests\ui
npm install
npm test
```

## 3. Prove manuali: `manual/`

`CHECKLIST.md` (casi che richiedono Windows/WebView2) e `check-ambiente.ps1` (cosa trova l'app
sul PC: yt-dlp, gallery-dl, ffmpeg, Pillow, alias "python" del Microsoft Store).
