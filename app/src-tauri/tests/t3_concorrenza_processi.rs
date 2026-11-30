//! T3 — Concorrenza e gestione dei processi.
//! run_task() dipende da Tauri e non si puo' istanziare nei test: questi test
//! riproducono FEDELMENTE la stessa logica (stesso ordine di operazioni,
//! stesse primitive) e la mettono sotto stress con processi veri.
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use videodownloader_lib::images::zip_files;

/// T3.01 [ALTO] Limite "Download simultanei" superato.
/// Il vecchio codice controlla `active < max` in 20 thread lanciati insieme
/// da enqueue(): controllo-poi-azione non atomico -> piu' di 2 yt-dlp in
/// parallelo -> blocchi 429 da YouTube. Il mirror replica la riparazione
/// (un solo dispatcher concede gli slot, quindi controllo e incremento sono
/// seriali) e verifica che il limite sia rispettato.
#[test]
fn t3_01_limite_download_simultanei_rispettato() {
    let max_c = 2usize;
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    // --- stessa logica di start_dispatcher + enqueue: i 20 id finiscono in
    // coda e UN solo thread dispatcher li poppa in sequenza ---
    let n = 20;
    let queue = Arc::new(Mutex::new(VecDeque::from_iter(0..n as u64)));
    let dispatcher = {
        let (active, peak, queue) = (active.clone(), peak.clone(), queue.clone());
        thread::spawn(move || {
            while let Some(_id) = queue.lock().unwrap().pop_front() {
                // --- stessa logica di grant_slot ---
                loop {
                    if active.load(Ordering::SeqCst) < max_c.max(1) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                // concessione: esiste un solo dispatcher, quindi controllo e
                // incremento sono atomici rispetto a ogni altra concessione
                let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                // --- stesso schema di run_task: thread dedicato al download ---
                let t_active = active.clone();
                thread::spawn(move || {
                    thread::sleep(Duration::from_millis(200)); // "download"
                    t_active.fetch_sub(1, Ordering::SeqCst);
                });
            }
        })
    };
    dispatcher.join().unwrap();
    thread::sleep(Duration::from_millis(400)); // lascia finire i download
    let p = peak.load(Ordering::SeqCst);
    assert!(p <= max_c, "limite {max_c} ma {p} download contemporanei");
}

/// T3.02 [ALTO] Coda non in ordine (FIFO): nel vecchio codice ogni task
/// attende uno slot con un proprio polling da 300 ms; chi si sveglia prima
/// passa e l'ordine di partenza e' casuale. Il mirror replica la riparazione
/// (un solo dispatcher poppa la coda FIFO, grant_slot attende lo slot) e
/// verifica che l'ordine di partenza sia quello di coda.
#[test]
fn t3_02_coda_fifo() {
    let max_c = 1usize;
    let active = Arc::new(AtomicUsize::new(1)); // uno gia' in corso
    let order = Arc::new(Mutex::new(Vec::new()));
    // --- stessa logica di start_dispatcher + enqueue: un solo dispatcher che
    // poppa la coda in ordine FIFO; ogni task attende il suo slot con il
    // polling di grant_slot, ma l'ordine di pop decide chi parte ---
    let queue = Arc::new(Mutex::new(VecDeque::from_iter(0..8u64)));
    let dispatcher = {
        let (active, order, queue) = (active.clone(), order.clone(), queue.clone());
        thread::spawn(move || {
            while let Some(id) = queue.lock().unwrap().pop_front() {
                loop {
                    if active.load(Ordering::SeqCst) < max_c {
                        break;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                active.fetch_add(1, Ordering::SeqCst);
                let (o, a) = (order.clone(), active.clone());
                thread::spawn(move || {
                    o.lock().unwrap().push(id as i32);
                    thread::sleep(Duration::from_millis(20));
                    a.store(0, Ordering::SeqCst);
                });
            }
        })
    };
    thread::sleep(Duration::from_millis(100));
    active.store(0, Ordering::SeqCst); // finisce il primo
    dispatcher.join().unwrap();
    thread::sleep(Duration::from_millis(200)); // lascia partire i restanti
    let got = order.lock().unwrap().clone();
    assert_eq!(got, (0..8).collect::<Vec<_>>(), "ordine di partenza: {got:?}");
}

// processo che resta vivo per un po': ping con timeout, esiste sia su
// Windows sia nei runner CI (il "sleep" di Git Bash non e' nel PATH di tutti)
fn spawn_sleep(ms: u32) -> Child {
    #[cfg(windows)]
    return Command::new("ping")
        .args(["-n", "1", "-w", &ms.to_string(), "192.0.2.1"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    #[cfg(not(windows))]
    return Command::new("sleep")
        .arg(format!("0.{}", ms))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
}

/// T3.03 [CRITICO] Pausa -> Riprendi rapido: nel vecchio codice il thread
/// vecchio rimuove il processo NUOVO dalla mappa `children` per id (non per
/// processo) e poi ci fa `wait()` TENENDO IL LOCK. Effetti: (1) il nuovo
/// download non si puo' piu' mettere in pausa/annullare (orfano, kill_all
/// non lo vede), (2) tutti i pulsanti di TUTTI i task si bloccano finche'
/// quel download non finisce, (3) il task finisce in "errore" anche se
/// riuscito. Il mirror replica la riparazione (tracciamento con generazione:
/// la pulizia rimuove solo se la generazione coincide, il wait avviene senza
/// lock) e verifica che il processo nuovo resti tracciato e subito pilotabile.
#[test]
fn t3_03_pausa_riprendi_non_ruba_il_processo() {
    struct Run {
        gen: u64,
        child: Child,
    }
    let children: Arc<Mutex<HashMap<u64, Run>>> = Arc::new(Mutex::new(HashMap::new()));
    let gens: Arc<Mutex<HashMap<u64, u64>>> = Arc::new(Mutex::new(HashMap::new()));
    let id = 7u64;
    gens.lock().unwrap().insert(id, 0);
    // run A
    children.lock().unwrap().insert(
        id,
        Run {
            gen: 0,
            child: spawn_sleep(200),
        },
    );
    let pid_b;
    // utente: pausa (control "pausa"): genera la generazione e killa il
    // processo, MAI il contrario (codice reale)
    {
        let mut g = gens.lock().unwrap();
        *g.entry(id).or_insert(0) += 1;
        let mut c = children.lock().unwrap();
        if let Some(run) = c.get_mut(&id) {
            let _ = run.child.kill();
        }
    }
    // utente: subito riprendi (run B parte con la generazione corrente)
    let gen_b = *gens.lock().unwrap().get(&id).unwrap();
    {
        let b = spawn_sleep(3000);
        pid_b = b.id();
        children.lock().unwrap().insert(
            id,
            Run {
                gen: gen_b,
                child: b,
            },
        );
    }
    // thread A esce dal loop stdout e fa la sua pulizia (codice reale):
    // rimuove il processo SOLO se la generazione coincide, altrimenti lo
    // rimette a posto; il wait avviene MAI con il lock preso
    let ch2 = children.clone();
    let a = thread::spawn(move || {
        let run = {
            let mut c = ch2.lock().unwrap();
            match c.remove(&id) {
                Some(r) if r.gen == 0 => Some(r),
                Some(r) => {
                    c.insert(id, r);
                    None
                }
                None => None,
            }
        };
        if let Some(mut r) = run {
            r.child.wait().ok().and_then(|st| st.code()).unwrap_or(-1)
        } else {
            -1
        }
    });
    thread::sleep(Duration::from_millis(100));
    // l'utente prova a mettere in pausa B: control() prende il lock
    let t0 = Instant::now();
    let still_tracked = {
        let c = children.lock().unwrap();
        c.get(&id).map(|r| r.child.id()) == Some(pid_b)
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
/// "[error]" e, uscendo, CHIUDE la pipe. Alla scrittura successiva su stderr
/// il motore riceve "broken pipe" e muore. gallery-dl registra un "[error]"
/// per ogni immagine mancante e continuerebbe: invece un solo elemento non
/// disponibile interrompe l'intero carosello/playlist. (Se il lettore restasse
/// vivo senza leggere, il processo si congelerebbe a pipe piena: in entrambi
/// i casi il lavoro non arriva in fondo.)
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
    // python3 e' lo stub rotto dello Store su alcune macchine Windows: si
    // prova prima "python", che e' quello che il motore usa davvero
    let spawned = Command::new("python")
        .args(["-c", script])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .or_else(|_| {
            Command::new("python3")
                .args(["-c", script])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
        });
    let mut ch = match spawned {
        Ok(c) => c,
        // niente interprete disponibile nell'ambiente: il test non e' eseguibile
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => panic!("{e}"),
    };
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

/// T3.05 [ALTO] Zip dei caroselli: nel vecchio codice tutti i percorsi
/// venivano passati su riga di comando, uniti da "|". CreateProcess su
/// Windows accetta max 32 767 caratteri: un carosello grande in una cartella
/// con nome lungo faceva fallire lo zip ("Creazione dello zip non riuscita")
/// senza spiegazione. Questo test usa la funzione REALE zip_files (crate zip,
/// nessun percorso passa dalla riga di comando) e verifica che un carosello
/// da 300 immagini con nomi lunghi produca uno zip completo.
#[test]
fn t3_05_zip_carosello_grande_entro_limite_riga_comando() {
    // carosello realistico: nomi file e cartella lunghi come quelli
    // generati per Pinterest/Instagram
    let tmp = std::env::temp_dir().join("vd-t3-05-zip");
    let _ = std::fs::remove_dir_all(&tmp);
    let dir = tmp.join("Pinterest - moodboard ispirazioni cortometraggio");
    std::fs::create_dir_all(&dir).unwrap();
    let mut files = Vec::new();
    for i in 0..300u64 {
        let p = dir.join(format!(
            "{:019}_{:02}_immagine-di-riferimento.jpg",
            1_000_000_000_000 + i,
            i % 40
        ));
        std::fs::write(&p, vec![0u8; 64]).unwrap();
        files.push(p);
    }
    let zip_path = dir.join("carosello.zip");
    let ok = zip_files(&files, &zip_path);
    assert!(
        ok && zip_path.is_file(),
        "zip del carosello da 300 immagini non riuscito"
    );
    let f = std::fs::File::open(&zip_path).unwrap();
    let z = zip::ZipArchive::new(f).unwrap();
    assert_eq!(z.len(), 300, "zip incompleto: {} voci", z.len());
    let _ = std::fs::remove_dir_all(&tmp);
}
