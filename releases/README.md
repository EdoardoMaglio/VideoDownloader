# VideoDownloader — eseguibili pronti all'uso

- `VideoDownloader-v0.3.3.exe` — app Windows (Tauri 2), frontend incorporato: nessuna installazione, basta avviare il doppio clic. Include AegisBlock (adblock nel browser), browser integrato, selettori codec/framerate, limite di velocita', retry, cookie dal browser (anche del sito corrente, per Instagram), vassoio di sistema, opzioni audio (formato/bitrate), lingue sottotitoli, VR/360, **modalita' Immagini** (singole e caroselli, formato JPG/PNG/WEBP, salvataggio in cartella o ZIP per post; conversione richiede Pillow: `py -m pip install pillow`), account temporanei (email usa-e-getta via mail.tm con inbox integrata) e check aggiornamenti.

## Requisiti

- **Windows 10/11** (WebView2 è già incluso in Windows 11 e nella maggior parte dei Windows 10 aggiornati).
- **yt-dlp** per i download: se non è nel PATH, l'app usa automaticamente `python -m yt_dlp` — quindi serve **Python** con `yt-dlp` installato:

  ```
  py -m pip install -U yt-dlp
  ```

- (Facoltativo) **ffmpeg** nel PATH per unire audio/video alle massime qualità.
- (Facoltativo) `gallery-dl` per gallerie/pinterest/instagram/reddit (`py -m pip install -U gallery-dl`).

In alternativa puoi impostare un motore custom dalle Impostazioni → Avanzati (es. percorso di yt-dlp.exe).

## URL/versioni

- Sorgenti: https://github.com/EdoardoMaglio/VideoDownloader
- Per compilare dai sorgenti: `cd app/src-tauri && cargo build --release` → `target/release/videodownloader.exe`.
