//! T3 — Concorrenza e gestione dei processi.
//! run_task() dipende da Tauri e non si puo' estrarre: questi test
//! riproducono FEDELMENTE la stessa logica (stesso ordine di operazioni,
//! stesse primitive) e la mettono sotto stress con processi veri.
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// T3.01 [ALTO] Limite "Download simultanei" superato.
/// engine.rs:490-511 controlla `active < max` e SOLO DOPO fa
/// `active.fetch_add(1)`: controllo-poi-azione non atomico. Incollando 20
/// link con limite 2, enqueue() lancia 20 thread insieme e piu' di 2
/// passano il controllo -> 20 yt-dlp in parallelo -> blocchi 429 da YouTube.
#[test]
fn t3_01_limite_download_simultanei_rispettato() {
    let max_c = 2usize;
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let n = 20;
    let barrier = Arc::new(Barrier::new(n));
    let mut hs = vec![];
    for _ in 0..n {
        let (active, peak, barrier) = (active.clone(), peak.clone(), barrier.clone());
        hs.push(thread::spawn(move || {
            barrier.wait();
            // --- stessa logica di run_task ---
            loop {
                if active.load(Ordering::SeqCst) < max_c.max(1) {
                    break;
                }
                thread::sleep(Duration::from_millis(300));
            }
            // set_status_run + push_state prendono lock: simuliamo il ritardo
            thread::sleep(Duration::from_millis(5));
            let now = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(200)); // "download"
            active.fetch_sub(1, Ordering::SeqCst);
        }));
    }
    for h in hs {
        h.join().unwrap();
    }
    let p = peak.load(Ordering::SeqCst);
    assert!(p <= max_c, "limite {max_c} ma {p} download contemporanei");
}

/// T3.02 [ALTO] Coda non in ordine (FIFO): ogni task attende uno slot con un
/// proprio polling da 300 ms; chi si sveglia prima passa. Con molti link
/// l'ordine di partenza e' casuale e ogni task in attesa tiene un thread vivo.
#[test]
fn t3_02_coda_fifo() {
    let max_c = 1usize;
    let active = Arc::new(AtomicUsize::new(1)); // uno gia' in corso
    let order = Arc::new(Mutex::new(Vec::new()));
    let mut hs = vec![];
    for i in 0..8 {
        let (active, order) = (active.clone(), order.clone());
        hs.push(thread::spawn(move || {
            // jitter realistico di avvio thread
            thread::sleep(Duration::from_millis((i * 37 % 11) as u64));
            loop {
                if active.load(Ordering::SeqCst) < max_c {
                    // prova a prendere lo slot (anche corretto con CAS)
                    if active
                        .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                    {
                        break;
                    }
                }
                thread::sleep(Duration::from_millis(300));
            }
            order.lock().unwrap().push(i);
            thread::sleep(Duration::from_millis(20));
            active.store(0, Ordering::SeqCst);
        }));
    }
    thread::sleep(Duration::from_millis(100));
    active.store(0, Ordering::SeqCst); // finisce il primo
    for h in hs {
        h.join().unwrap();
    }
    let got = order.lock().unwrap().clone();
    assert_eq!(got, (0..8).collect::<Vec<_>>(), "ordine di partenza: {got:?}");
}

fn spawn_sleep(secs: &str) -> Child {
    Command::new("sleep")
        .arg(secs)
        .stdout(Stdio::null())
        .spawn()
        .unwrap()
}

/// T3.03 [CRITICO] Pausa -> Riprendi rapido: il vecchio thread rimuove il
/// processo NUOVO dalla mappa `children` (engine.rs:653-659 fa
/// `children.remove(&id)` per id, non per processo) e poi ci fa `wait()`
/// TENENDO IL LOCK. Effetti: (1) il nuovo download non si puo' piu' mettere
/// in pausa/annullare (orfano, kill_all non lo vede), (2) tutti i pulsanti
/// di TUTTI i task si bloccano finche' quel download non finisce, (3) il task
/// finisce in "errore" anche se riuscito.
/// Il caso e' realistico: uccidendo `python -m yt_dlp` durante il merge,
/// ffmpeg (nipote) tiene aperta la pipe e il vecchio thread resta vivo.
#[test]
fn t3_03_pausa_riprendi_non_ruba_il_processo() {
    let children: Arc<Mutex<HashMap<u64, Child>>> = Arc::new(Mutex::new(HashMap::new()));
    let id = 7u64;
    // run A
    children.lock().unwrap().insert(id, spawn_sleep("0.2"));
    let pid_b;
    // utente: pausa (kill A) e subito riprendi (run B)
    {
        let mut c = children.lock().unwrap();
        let _ = c.get_mut(&id).unwrap().kill();
    }
    {
        let b = spawn_sleep("3");
        pid_b = b.id();
        children.lock().unwrap().insert(id, b); // run_task B: insert(id, ch)
    }
    // thread A esce dal loop stdout e fa la sua pulizia (codice reale):
    let ch2 = children.clone();
    let a = thread::spawn(move || {
        let mut guard = ch2.lock().unwrap();
        match guard.remove(&id) {
            Some(mut ch) => ch.wait().ok().and_then(|st| st.code()).unwrap_or(-1),
            None => -1,
        }
    });
    thread::sleep(Duration::from_millis(100));
    // l'utente prova a mettere in pausa B: control() prende il lock
    let t0 = Instant::now();
    let still_tracked = {
        let c = children.lock().unwrap();
        c.get(&id).map(|ch| ch.id()) == Some(pid_b)
    };
    let waited = t0.elapsed();
    let _ = a.join();
    assert!(
        still_tracked && waited < Duration::from_millis(500),
        "processo nuovo rubato dal vecchio thread (tracciato={still_tracked}), \
         pulsanti bloccati per {:?}",
        waited
    );
}

/// T3.04 [CRITICO] Il thread che legge stderr si FERMA al primo "ERROR" o
/// "[error]" (engine.rs:593-604, `break`) e, uscendo, CHIUDE la pipe.
/// Alla scrittura successiva su stderr il motore riceve "broken pipe" e
/// muore. gallery-dl registra un "[error]" per ogni immagine mancante e
/// continuerebbe: invece un solo elemento non disponibile interrompe
/// l'intero carosello/playlist. (Se il lettore restasse vivo senza leggere,
/// il processo si congelerebbe a pipe piena: in entrambi i casi il lavoro
/// non arriva in fondo.)
#[test]
fn t3_04_stderr_svuotato_dopo_un_errore() {
    let script = r#"
import sys
sys.stderr.write("[instagram][error] immagine 1 non disponibile\n"); sys.stderr.flush()
for i in range(20000):
    sys.stderr.write("[instagram][error] immagine %d non disponibile\n" % i)
sys.stderr.flush()
print("finito", flush=True)
"#;
    let mut ch = Command::new("python3")
        .args(["-c", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = ch.stderr.take().map(BufReader::new);
    let stdout = ch.stdout.take().map(BufReader::new).unwrap();
    // --- stessa logica del thread stderr di run_task (dopo la riparazione:
    // legge fino a EOF, non chiude mai la pipe) ---
    thread::spawn(move || {
        let Some(mut err) = stderr else { return };
        loop {
            let mut line = String::new();
            match err.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    // registra l'ultimo errore utile e CONTINUA a svuotare
                    let _ = line.contains("ERROR") || line.contains("[error]");
                }
            }
        }
    });
    // --- loop stdout di run_task, con timeout per non bloccare i test ---
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut out = String::new();
        for l in stdout.lines().map_while(Result::ok) {
            out.push_str(&l);
        }
        let _ = tx.send(out);
    });
    let res = rx.recv_timeout(Duration::from_secs(5));
    let _ = ch.kill();
    let _ = ch.wait();
    let out = res.unwrap_or_default();
    assert!(
        out.contains("finito"),
        "il motore non arriva in fondo: stderr chiuso dopo il primo errore"
    );
}

/// T3.05 [ALTO] Zip dei caroselli: tutti i percorsi vengono passati su riga
/// di comando, uniti da "|". CreateProcess su Windows accetta max 32 767
/// caratteri: un carosello grande in una cartella con nome lungo fa fallire
/// lo zip ("Creazione dello zip non riuscita") senza spiegazione.
#[test]
fn t3_05_zip_carosello_grande_entro_limite_riga_comando() {
    let dir = r"C:\Users\Edoardo Maglio\Videos\Pinterest - moodboard ispirazioni cortometraggio";
    let files: Vec<String> = (0..300)
        .map(|i| format!(r"{dir}\{:019}_{:02}_immagine-di-riferimento.jpg", 1_000_000_000_000u64 + i, i % 40))
        .collect();
    let arg = files.join("|");
    let total = arg.len() + 200 + 300; // + script python + percorso zip
    assert!(
        total < 32_767,
        "riga di comando di {total} caratteri: CreateProcess fallisce oltre 32767"
    );
}
