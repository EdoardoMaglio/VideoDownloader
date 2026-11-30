# Prove manuali (servono Windows e l'app in esecuzione)

Questi casi non si possono automatizzare fuori da Windows/WebView2. Ognuno indica come
riprodurlo, cosa succede oggi e cosa deve succedere dopo la riparazione.
Usa la build di debug (`cargo tauri dev` o `target\debug\videodownloader.exe`): ha i DevTools.

| ID | Cosa provare | Oggi | Atteso |
|----|--------------|------|--------|
| M01 | Browser integrato su un sito qualsiasi, console DevTools: `new Image().src='https://vdl.localhost/add?u='+encodeURIComponent('https://www.youtube.com/watch?v=dQw4w9WgXcQ')` | Il video entra in coda senza che tu abbia cliccato nulla: qualunque pagina (o pubblicità) può farlo | Richiesta rifiutata (manca il token di sessione) |
| M02 | Come M01 ma con `u=--version` | yt-dlp riceve `--version` come opzione (vedi T1.01) | URL rifiutato prima del motore |
| M03 | Come M01 con un ciclo da 10 000 richieste `/ajs?r=x` | `app/aegis-ping.log` cresce senza limite (percorso scritto a mano nel codice) | Nessun file di log scritto dalle pagine |
| M04 | Avvia un download 1080p, premi **Pausa** mentre la riga mostra il merge (ffmpeg) | Rimane un `ffmpeg.exe` vivo in Gestione attività che tiene bloccato il file | Fermati tutti i processi figli (Job Object) |
| M05 | "Previeni la sospensione" attivo, 3 download in coda, schermo bloccato 30 min | Il PC può andare in sospensione dopo la fine del primo download (lo stato è per-thread) | PC sveglio fino all'ultimo download |
| M06 | Trascina il bordo della finestra per 5 secondi | Vengono creati 3 thread per ogni evento di resize (centinaia) | Un solo relayout con debounce |
| M07 | App aperta e inattiva 10 minuti, Gestione attività > CPU | Wakeup ogni 800 ms (layout) + ogni 10 s (telemetria cookie) | CPU a 0 quando inattiva |
| M08 | Pagina YouTube a metà video, clicca "Scarica questo contenuto" | La pagina naviga su vdl.localhost e torna indietro: il video si ricarica e si perde il punto | Nessuna navigazione, toast di conferma |
| M09 | Instagram: accedi nel browser integrato, "Estrai i cookie del sito corrente", scarica un post | Fallisce: il cookie viene perso (U01) e comunque non passato a gallery-dl (T1.03) | Il post si scarica |
| M10 | Spegni il PC (o termina il processo) mentre salva le impostazioni | `settings.json` può restare troncato: al riavvio tutto torna ai valori di fabbrica, account temporanei compresi | Scrittura atomica (file temporaneo + rinomina) |
| M11 | Esegui `check-ambiente.ps1` | Vedi se l'app trova davvero yt-dlp / gallery-dl / Pillow | Tutto [OK], oppure motori inclusi nell'app |
