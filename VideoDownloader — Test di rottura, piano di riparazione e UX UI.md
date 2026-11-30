# VideoDownloader — Test di rottura, piano di riparazione e UX/UI

Nov 30, 2026 · @Edoardo

## Sintesi

Su 40 test automatici scritti per rompere l'app, 32 falliscono oggi: 18 su 25 nel motore Rust e 14 su 15 nell'interfaccia. A questi si aggiungono 11 prove manuali per Windows e una ventina di problemi trovati leggendo il codice. I test sono già nella cartella `tests\` del progetto.

I cinque problemi da chiudere per primi:

1. **Qualunque pagina aperta nel browser integrato può comandare l'app.** L'indirizzo `https://vdl.localhost/add?u=...` accetta richieste da ogni sito, senza token. E un "url" che inizia con `-` arriva a yt-dlp come opzione, perché manca il separatore `--` (T1.01, M01, M02).
2. **I cookie estratti si perdono subito.** Il frontend rimanda le impostazioni vecchie e sovrascrive `cookies_file` appena salvato dal backend. In più gallery-dl non riceve mai i cookie. Per questo Instagram non funziona (U01, U02, T1.03).
3. **Pausa e ripresa ravvicinate rubano il processo.** Il vecchio thread rimuove dalla mappa il download nuovo e ci aspetta sopra tenendo il lock. Tutti i pulsanti si bloccano finché quel download non finisce (T3.03).
4. **Un solo errore su stderr fa morire il motore.** Il lettore di stderr si ferma al primo "\[error\]" e chiude la pipe. Un'immagine mancante interrompe tutto il carosello (T3.04).
5. **La coda non si aggiorna durante i download.** Gli eventi arrivano ogni 100 ms, il debounce è di 150 ms, quindi il rendering non parte mai (U07). Intanto "Download simultanei" non viene rispettato (T3.01) e la cartella personalizzata sparisce al riavvio (U03).

Cosa funziona: il caso base video e audio, il parsing standard del progresso, il riconoscimento dei sottodomini Pinterest. L'escaping dei titoli regge (nessun XSS nella coda).

## Risultati dei test automatici

Ogni test descrive il comportamento corretto: rosso significa bug riprodotto. I test del motore girano sulle funzioni vere, copiate da `extract.py` dai sorgenti attuali (comprese le modifiche non committate a engine.rs). I test T3 riproducono la logica di `run_task` con thread e processi reali.

### Motore (Rust) — 7 verdi, 18 rossi

| ID | Gravità | Cosa rompe | Esito |
| --- | --- | --- | --- |
| T1.01 | Critico | Url che inizia con `-` arriva a yt-dlp come opzione (es. `--batch-file=\\server\x`) | Rosso |
| T1.02 | Critico | `file:///`, `javascript:` e testo libero inoltrati al motore | Rosso |
| T3.03 | Critico | Pausa → Riprendi: il vecchio thread ruba il processo nuovo, pulsanti bloccati 2,9 s nel test (nella realtà fino a fine download) | Rosso |
| T3.04 | Critico | Stderr chiuso dopo il primo "\[error\]": il motore muore alla scrittura successiva | Rosso |
| T1.03 | Alto | gallery-dl non riceve il file cookie | Rosso |
| T3.01 | Alto | Limite 2 download simultanei: 20 thread lo superano tutti (controllo poi incremento, non atomico) | Rosso |
| T3.02 | Alto | Coda non FIFO: partenza nell'ordine 0, 3, 6, 1, 4, 7, 2, 5 | Rosso |
| T3.05 | Alto | Zip di un carosello da 300 immagini supera i 32 767 caratteri della riga di comando Windows | Rosso |
| T1.04 | Medio | gallery-dl ignora limite di velocità e tentativi | Rosso |
| T1.05 | Medio | Codec VP9 + contenitore MOV = selettore impossibile, ricade su qualità bassa | Rosso |
| T1.06 | Medio | `framerate`/`quality` non validati: `60]+ba/b[` finisce nel selettore `-f` | Rosso |
| T1.08 | Medio | "Salta duplicati": un archivio per url, youtu.be e youtube.com riscaricano lo stesso video | Rosso |
| T2.02 | Medio | "Live at Wembley" nel titolo diventa la velocità | Rosso |
| T2.04 | Medio | "Sconti 50%" nel titolo fa saltare il progresso a 50 | Rosso |
| T1.07 | Basso | "Numera i file" su video singolo produce "NA - Titolo.mp4" | Rosso |
| T1.11 | Basso | Modalità Immagini manda link YouTube a gallery-dl | Rosso |
| T2.03 | Basso | ETA sporca: "05:12 (frag 12/200)" | Rosso |
| T2.09 | Basso | `instagram.com:443` non riconosciuto come galleria | Rosso |
| T1.09, T1.10, T2.01, T2.05, T2.06, T2.08, T2.10 | — | Casi base video/audio, progresso standard, decoding, sottodomini, encoding | Verde |

### Interfaccia (JS, jsdom + backend simulato) — 1 verde, 14 rossi

| ID | Gravità | Cosa rompe | Esito |
| --- | --- | --- | --- |
| U01 | Alto | Cookie estratti dal browser: `cookies_file` riportato a vuoto subito dopo | Rosso |
| U02 | Alto | Anche il cookies.txt scelto a mano non viene salvato | Rosso |
| U03 | Alto | Cartella personalizzata cancellata al primo cambio di un'opzione dopo il riavvio | Rosso |
| U07 | Alto | Con eventi ogni 100 ms la coda resta vuota per 1,5 s (debounce che non scatta mai) | Rosso |
| U04 | Medio | "Salva in" mostra sempre Videos, anche se il salvataggio è su Downloads | Rosso |
| U05 | Medio | Contenitore mkv mostrato come Auto; cambiare la qualità lo resetta | Rosso |
| U06 | Medio | Tutti i suggerimenti di una scheda ricevono lo stesso testo: le istruzioni per i cookie spariscono | Rosso |
| U08 | Medio | I pulsanti vengono ricreati a ogni aggiornamento: un click su Pausa può andare perso | Rosso |
| U09 | Medio | Con v0.3.4 installata e v0.3.3 pubblicata compare "Aggiornamento disponibile: v0.3.3" | Rosso |
| U11 | Medio | ESC non chiude le Impostazioni | Rosso |
| U13 | Medio | "Riprova" crea un task nuovo e lascia quello in errore | Rosso |
| U15 | Medio | Ogni conferma o errore nella barra di stato viene cancellato dal primo aggiornamento della coda | Rosso |
| U10 | Basso | In inglese il pulsante delle sottoscrizioni resta "Rimuovi" | Rosso |
| U14 | Basso | Nessuno stato vuoto: all'avvio l'area centrale è vuota | Rosso |
| U12 | — | Titoli con HTML malevolo mostrati come testo | Verde |

## Problemi trovati leggendo il codice

Questi richiedono Windows o WebView2 per essere riprodotti: le prove manuali sono in `tests\manual\CHECKLIST.md` (colonna M).

| Area | Problema | Dove | Prova |
| --- | --- | --- | --- |
| Sicurezza | Endpoint `vdl.localhost` aperto a ogni pagina: accoda download, chiude il browser, scrive log | lib.rs:332-374 | M01-M03 |
| Sicurezza | Log scritti su percorsi fissi `C:/Users/user/VideoDownloader/app/...`; `aegis-ping.log` cresce senza limite a ogni ping delle pagine | browser.rs:45, 449 | M03 |
| Sicurezza | cookies.txt esportato con tutti i cookie, scadenza forzata al 2038, sottodomini sempre TRUE (anche per i cookie host-only), cookie di telemetria `vdlaegis` incluso | lib.rs:118-141 | — |
| Sicurezza | Password degli account mail.tm in chiaro in settings.json; CSP disattivata (`csp: null`) | settings.rs, tauri.conf.json | — |
| Processi | `kill()` ferma solo `python`: ffmpeg (nipote) resta vivo e blocca il file | engine.rs:952-955 | M04 |
| Processi | `SetThreadExecutionState` vale per il thread che lo chiama: quando il primo download finisce, il PC può andare in sospensione | engine.rs:378-394 | M05 |
| Processi | Motore e Pillow cercati come `python`: se è l'alias del Microsoft Store, fallisce anche con tutto installato via `py` | engine.rs:116, 129, 785 | M11 |
| Processi | Post-elaborazione immagini per differenza della cartella intera: lenta su una cartella Video grande e mescola i file di due download contemporanei | engine.rs:535, 813-900 | — |
| Robustezza | `lock().unwrap()` ovunque: un panic avvelena il mutex e da lì ogni comando va in panic | tutti i file | — |
| Robustezza | settings.json scritto direttamente: un'interruzione lo tronca e al riavvio tutto torna ai valori di fabbrica, account compresi | settings.rs:137-146 | M10 |
| Robustezza | Dialoghi file in comandi sincroni con attesa fino a 300 s | lib.rs:163-255 | — |
| Robustezza | Sottoscrizioni confrontate con tutti i task, anche completati: non vengono ricontrollate finché non si svuota la lista | engine.rs:1018-1045 | — |
| Prestazioni | Thread di layout ogni 800 ms e di telemetria ogni 10 s, per sempre; evento `ui://layout` alla UI ogni 800 ms | lib.rs:447-482 | M07 |
| Prestazioni | Ogni evento di resize lancia 3 thread | lib.rs:529-543 | M06 |
| Prestazioni | Per ogni riga di yt-dlp: lista task intera clonata ed emessa alla UI, file di log riaperto | engine.rs:612-650, 690-703 | — |
| UX | "Scarica questo contenuto" naviga verso vdl.localhost e torna indietro: la pagina si ricarica e il video perde il punto | browser.rs:354-358 | M08 |
| UX | Titolo e file non aggiornati dopo il merge (`[Merger]`); le immagini non hanno "Apri cartella" | engine.rs:624-635 | — |
| Manutenzione | Versioni discordanti: Cargo 0.3.4, tauri.conf 0.2.0, release 0.3.3, user-agent 0.3 | Cargo.toml, tauri.conf.json, mail.rs | — |
| Manutenzione | Eseguibili da 13 MB committati in git; diff di 2 070 righe su engine.rs dovuto solo ai fine riga CRLF | releases/, .gitattributes assente | — |
| Manutenzione | Vecchia app Python (`app.py`, `.bat`, `make-shortcut.ps1` con percorso fisso) ancora nella radice | radice | — |

Da verificare: `capabilities/default.json` include la webview `browser` con `core:default`. Tauri 2 non dà l'IPC alle origini remote senza `remote`, quindi probabilmente è innocuo, ma conviene togliere `browser` per renderlo esplicito.

## Piano di riparazione

Quattro fasi in quest'ordine: prima ciò che è pericoloso o fa perdere dati, poi la stabilità, poi la pulizia, infine l'interfaccia. Ogni fase finisce quando i test indicati diventano verdi. Le stime sono indicative per sessioni di lavoro con Claude Code.

### Fase 0 — Sicurezza e perdita di dati (circa 1 giorno)

- [x] **Validare ogni url in un solo punto** (`validate_url`): solo `http`/`https`, niente spazi, lunghezza massima. Usarlo in `add_urls`, nel protocollo `vdl`, nell'import e nelle sottoscrizioni. In `build_args` mettere sempre `"--"` prima dell'url. Chiude T1.01, T1.02, M02.
- [x] **Token di sessione per `vdl.localhost`**: generare 32 byte casuali all'avvio, iniettarli nello script del pulsante, rifiutare ogni richiesta senza token. Eliminare `/ajs` e la telemetria dai build di release. Chiude M01, M03.
- [x] **Svuotare sempre stderr**: il thread legge fino a EOF, salva l'ultimo errore utile e non chiude mai la pipe prima. Chiude T3.04.
- [x] **Impostazioni a patch**: sostituire `save_settings(settings)` con `update_settings(patch)` che modifica solo i campi inviati, e far sì che il frontend usi sempre la risposta del backend. Chiude U01, U02, U03.
- [x] **Scrittura atomica di settings.json**: file `.tmp` + rinomina, con copia `.bak` letta se il principale è corrotto. Chiude M10.
- [x] **Passare a gallery-dl cookie, limite di velocità e tentativi** (`--cookies`, `-r`, `-R`). Chiude T1.03, T1.04.
- [x] Togliere i percorsi `C:/Users/user/...` e scrivere i log in `app_data_dir/logs`.

### Fase 1 — Motore stabile (2-4 giorni)

- [ ] **Un solo dispatcher della coda**: `VecDeque` di id in attesa + `Condvar`; un thread prende il prossimo solo se `attivi < max`, sotto lo stesso lock. Niente più un thread in polling per ogni link. Chiude T3.01, T3.02.
- [ ] **Ogni esecuzione ha un numero di generazione**: `children` diventa `HashMap<u64, (gen, Child)>` e la pulizia rimuove solo se la generazione coincide. Mai `wait()` con il lock preso. Chiude T3.03.
- [ ] **Job Object di Windows** con `KILL_ON_JOB_CLOSE` per ogni download: Pausa e Annulla chiudono anche ffmpeg. Il crate `windows` è già tra le dipendenze. Chiude M04.
- [ ] **Anti-sospensione su un thread dedicato** (o `PowerCreateRequest`) acceso dal dispatcher finché c'è almeno un download. Chiude M05.
- [ ] **Una cartella temporanea per download immagini**, poi spostamento nella destinazione. Conversione e zip in Rust (crate `image` e `zip`) al posto di Python. Chiude T3.05 e la contaminazione tra download.
- [ ] **Parser di progresso stretto**: applicare percentuale, velocità ed ETA solo a righe che iniziano con `[download]` seguito da un numero e `%`; meglio ancora usare `--progress-template` di yt-dlp con un formato JSON. Chiude T2.02, T2.03, T2.04.
- [ ] **Eventi limitati a 4 al secondo** per tutta la coda, con solo i task cambiati. Log in un writer bufferizzato con rotazione a 1 MB.
- [ ] `lock()` tollerante al poison (`unwrap_or_else(|e| e.into_inner())`) o `parking_lot::Mutex`.

### Fase 2 — Codice pulito e coerente (2-3 giorni)

- [ ] Dividere in moduli senza Tauri (vedi Architettura) e spostare i test dentro il crate con `#[cfg(test)]`; poi eliminare `extract.py`.
- [ ] **Impostazioni tipizzate**: `enum` serde per modalità, qualità, codec, contenitore, fps, formato audio; i valori non validi vengono rifiutati al caricamento. Chiude T1.05, T1.06, T1.11.
- [ ] Un unico archivio duplicati globale (`archive.txt`, che yt-dlp indicizza per id video, non per url). Chiude T1.08.
- [ ] Template `%(playlist_index&{} - |)s%(title)s.%(ext)s`. Chiude T1.07.
- [ ] Versione unica: `tauri.conf.json` senza `version` (Tauri legge quella di Cargo), user-agent da `CARGO_PKG_VERSION`.
- [ ] Eliminare thread di layout e telemetria; un solo relayout con debounce sul resize. Chiude M06, M07.
- [ ] `.gitattributes` con `* text=auto eol=lf`; eseguibili pubblicati come GitHub Release, non committati; vecchia app Python in `legacy/` o rimossa.
- [ ] CI su GitHub Actions (`windows-latest`): `cargo clippy -- -D warnings`, `cargo test`, `npm test` in `tests/ui`.

### Fase 3 — Interfaccia (3-5 giorni)

Dettagli nella sezione UX/UI. Chiude U04-U15 e M08.

### Definizione di "fatto"

Tutti i 40 test automatici verdi, le 11 prove manuali superate su Windows 11, `cargo clippy` senza avvisi, CPU a 0% con app inattiva, nessun processo figlio rimasto dopo Esci.

## Architettura target

La logica esce da `lib.rs` ed `engine.rs` (oggi 1 663 righe in due file) e va in moduli che non conoscono Tauri. I comandi restano un guscio sottile che valida e delega. Così il nucleo si testa con un normale `cargo test`, senza estrarre codice.

&#91;embedded content: architettura target · 4 livelli\]

La coda (in evidenza) è il cambio principale: un solo thread decide chi parte, al posto di un thread in attesa per ogni link. Tutto ciò che costruisce argomenti, legge l'output o converte immagini vive nel nucleo puro.

## UX/UI: cosa cambiare e perché

Oggi la barra in alto mostra 9 menu a tendina insieme, comprese le opzioni immagini in modalità video. Ci sono tre caselle diverse per incollare i link, e i messaggi di stato spariscono prima di poterli leggere. Le proposte sono ordinate per impatto. Il riferimento visivo resta quello delle schermate in `reference-upgrade` (4K Video Downloader+).

### Gerarchia e carico cognitivo

1. **Un solo "profilo di download" invece di 9 menu.** Un chip unico tipo `Video · 1080p · MP4 ▾` apre un pannello con le opzioni. Il pannello mostra solo ciò che vale per la modalità scelta: codec e fps solo per Video, formato e bitrate audio per Audio (oggi sono sepolti nelle Impostazioni), formato e contenitore per Immagini. Principi: legge di Hick e divulgazione progressiva.
2. **Una sola casella per i link.** Unire textarea, "Incolla il collegamento" e la casella rapida del browser in un omnibox. Un url diventa una scheda di anteprima (miniatura, titolo, durata, qualità disponibili da `yt-dlp -J`) con il pulsante Scarica. Un testo che non è un url diventa una ricerca. Ctrl+V ovunque nella finestra e trascinamento di link o file .txt.
3. **Stato vuoto della coda**: un'illustrazione semplice, "Incolla un link o apri un sito qui sotto", le scorciatoie da tastiera. L'area vuota di oggi non dice cosa fare.

### La coda dei download

4. **Schede stabili e più informative**: miniatura, icona del sito, titolo, dimensione, fase ("video", "audio", "unione", "conversione"), barra di avanzamento. Si aggiorna solo ciò che cambia, i pulsanti non vengono ricreati (U08).
5. **Azioni con icone e tooltip**, visibili al passaggio del mouse; menu contestuale con Apri file, Apri cartella, Copia link, Riprova, Rimuovi. Rinominare "Annulla" del download in "Interrompi": oggi la stessa parola chiude anche i dialoghi.
6. **Filtri sopra la coda**: Tutti, In corso, Completati, Errori, più "Pulisci completati". Progresso complessivo sull'icona della barra di Windows (`set_progress_bar` di Tauri).
7. **Rimuovere vs eliminare**: "Rimuovi dalla lista" separato da "Elimina file", con toast "Annulla" per 5 secondi.

### Feedback ed errori

8. **Toast al posto della barra di stato**: le conferme spariscono dopo 4 s, gli errori restano finché non li chiudi e portano un'azione. Gli aggiornamenti della coda non li cancellano (U15).
9. **Errori in linguaggio umano** con il rimedio a un clic:

| Messaggio di yt-dlp / gallery-dl | Cosa mostrare | Azione |
| --- | --- | --- |
| HTTP Error 429 | Troppe richieste al sito: aspetta qualche minuto | Riduci i download simultanei |
| Sign in to confirm your age / login required | Il sito chiede l'accesso | Estrai i cookie |
| ffmpeg not found | Serve ffmpeg per unire audio e video | Installa ffmpeg |
| Requested format is not available | Questa combinazione di qualità e formato non esiste | Riprova con Auto |
| No module named PIL | Manca il convertitore immagini | Installa Pillow |

10. **Primo avvio con controllo dipendenze**: stato di yt-dlp, ffmpeg, gallery-dl con versione e un pulsante di installazione. Meglio ancora: includere `yt-dlp.exe` e `ffmpeg.exe` accanto all'eseguibile, che `detect_ytdlp` già cerca.

### Browser integrato

11. **Non perdere di vista la coda**: quando il browser è aperto oggi sparisce tutto. Mettere nella barra del browser un indicatore con badge e progresso, che apre un pannello laterale con la coda.
12. **"Scarica questo contenuto" senza navigazione**: una `fetch` con token, il video resta dov'è e l'app mostra un toast (M08). Il pulsante adotta gli stessi colori e raggi dell'app.

### Impostazioni

13. **Interruttori invece delle caselle**, icone nella colonna di sinistra, gruppi con titoletti, X in alto e ESC per chiudere (U11), "Salvato" accanto al campo modificato.
14. **Cookie come procedura guidata in 3 passi** con lo stato visibile: "Cookie attivi per instagram.com, estratti il 30/11". Gli Account temporanei escono dalle Impostazioni e diventano un pannello a sé.

### Accessibilità (WCAG 2.2 AA)

15. **Contrasto del pulsante principale**: testo bianco su `#5cb85c` vale circa 2,5:1, sotto il minimo 4,5:1. Usare un verde più scuro (circa `#2e7d32`) o testo scuro.
16. **Tastiera e lettori di schermo**: `:focus-visible` evidente su tutti i controlli, `aria-label` sui pulsanti a icona, finestre con `role="dialog"`, `aria-modal` e focus intrappolato, toast in una regione `aria-live`, `prefers-reduced-motion` rispettato.

### Coerenza visiva

17. **Token di design**: spaziature a multipli di 4 (4/8/12/16/24), due raggi (8 e 999), una scala tipografica (12/14/16/20), colori semantici (successo, avviso, errore, informazione). Oggi convivono raggi di 6, 8, 10, 14 e 24 px.
18. **Traduzioni complete**: "Rimuovi", "attuale v", "Cartella" e "ZIP" sono scritti nel codice (U10). Un dizionario per lingua in file separati, con un test che controlla che le chiavi coincidano.

## Come eseguire i test

Tutto è in `C:\Users\user\VideoDownloader\tests\`, con un README. Dopo ogni intervento rilancia entrambe le suite: il numero di test rossi deve solo scendere.

```
cd tests\rust-engine
python extract.py
cargo test --no-fail-fast

cd ..\ui
npm install
npm test
```

Su Windows T3.03 e T3.04 usano `sleep` e `python3`: funzionano con Git Bash nel PATH, altrimenti si saltano con `cargo test -- --skip t3_03 --skip t3_04`. Per l'ambiente esegui `tests\manual\check-ambiente.ps1`: dice se l'app trova davvero yt-dlp, gallery-dl, ffmpeg e Pillow, e avvisa se `python` è l'alias del Microsoft Store.

Per lavorare con Claude Code conviene un intervento per sessione, partendo dalla Fase 0 nell'ordine della lista, e chiedere ogni volta di far passare i test indicati senza modificarli.
