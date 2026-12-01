// Colleghamento di tutto: finestra, comandi, motore, browser, impostazioni.
// I moduli args / images / media / model / progress sono il nucleo puro
// (nessuna dipendenza da Tauri): engine, browser, mail, settings sono il
// guscio con Tauri. Pubblici per i test di integrazione in tests/.
pub mod args;
mod browser;
mod engine;
pub mod images;
pub mod mail;
pub mod media;
pub mod model;
pub mod progress;
pub mod settings;

use engine::{EngineState, MutexLockExt};
use settings::{Settings, SettingsHolder};
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{Emitter, Manager};

#[tauri::command]
fn get_settings(state: tauri::State<SettingsHolder>) -> Settings {
    state.0.lockp().clone()
}

// Aggiorna SOLO i campi presenti nella patch: il frontend non rimanda piu'
// l'oggetto impostazioni intero, quindi un campo che non tocca (cookies_file,
// save_dir, ...) non puo' essere sovrascritto con un valore vecchio.
#[tauri::command]
fn update_settings(
    app: tauri::AppHandle,
    state: tauri::State<SettingsHolder>,
    patch: serde_json::Value,
) -> Result<Settings, String> {
    let applied = {
        let mut s = state.0.lockp();
        let mut cur = serde_json::to_value(&*s).map_err(|e| e.to_string())?;
        if let (Some(obj), Some(p)) = (cur.as_object_mut(), patch.as_object()) {
            for (k, v) in p {
                obj.insert(k.clone(), v.clone());
            }
        }
        let new_s: Settings =
            serde_json::from_value(cur).map_err(|e| format!("impostazioni non valide: {e}"))?;
        *s = new_s;
        settings::store_settings(&app, &s);
        s.clone()
    };
    apply_autostart(&app, applied.start_with_system);
    Ok(applied)
}

fn apply_autostart(_app: &tauri::AppHandle, enabled: bool) {
    use std::os::windows::process::CommandExt as _;
    let Some(exe) = std::env::current_exe().ok().map(|p| p.to_string_lossy().to_string())
    else {
        return;
    };
    let run_key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    if enabled {
        let _ = std::process::Command::new("reg")
            .args(["add", run_key, "/v", "VideoDownloader", "/t", "REG_SZ", "/d", &exe, "/f"])
            .creation_flags(0x08000000)
            .output();
    } else {
        let _ = std::process::Command::new("reg")
            .args(["delete", run_key, "/v", "VideoDownloader", "/f"])
            .creation_flags(0x08000000)
            .output();
    }
}

#[tauri::command]
fn add_urls(app: tauri::AppHandle, urls: Vec<String>) {
    engine::enqueue(&app, urls, false);
}

#[tauri::command]
fn get_tasks(app: tauri::AppHandle) -> serde_json::Value {
    let state: tauri::State<EngineState> = app.state();
    let (tasks, active, _) = state.snap();
    serde_json::json!({ "tasks": tasks, "active": active })
}

#[tauri::command]
fn task_control(app: tauri::AppHandle, id: u64, action: String) -> bool {
    engine::control(&app, id, &action)
}

// Estrae i cookie del browser integrato (YouTube) in un file cookies.txt
// formato Netscape e lo imposta come file cookie per yt-dlp.
#[tauri::command]
async fn export_browser_cookies(app: tauri::AppHandle) -> Result<String, String> {
    export_cookies_for(&app, "https://www.youtube.com/", "YouTube").await
}

// Estrae i cookie del sito attualmente aperto nel browser integrato
// (per Instagram, ecc. che richiedono l'accesso).
#[tauri::command]
async fn export_browser_cookies_current(app: tauri::AppHandle) -> Result<String, String> {
    use tauri::Manager;
    let wv = app
        .get_webview(browser::BROWSER_LABEL)
        .ok_or("Apri prima il browser integrato (barra in alto).")?;
    let u = wv.url().map_err(|e| format!("url non disponibile: {e}"))?;
    let host = u
        .host_str()
        .map(|h| h.trim_start_matches("www.").to_string())
        .unwrap_or_else(|| "sito".into());
    if u.scheme() != "https" && u.scheme() != "http" {
        return Err("Naviga prima su un sito (es. instagram.com) nel browser integrato, poi riprova.".into());
    }
    export_cookies_for(&app, u.as_ref(), &host).await
}

async fn export_cookies_for(
    app: &tauri::AppHandle,
    url_str: &str,
    site: &str,
) -> Result<String, String> {
    use tauri::Manager;
    let wv = app
        .get_webview(browser::BROWSER_LABEL)
        .ok_or("Apri prima il browser integrato (barra in alto).")?;
    let u: tauri::Url = url_str
        .parse()
        .map_err(|e| format!("url non valido: {e}"))?;
    let mut cs = wv
        .cookies_for_url(u)
        .map_err(|e| format!("lettura cookie fallita: {e}"))?;
    cs.retain(|c| !c.value().is_empty());
    if cs.is_empty() {
        return Err(format!(
            "Nessun cookie di {site} trovato: naviga su {site} nel browser integrato (ed eventualmente accedi), poi riprova."
        ));
    }
    let mut out = String::from("# Netscape HTTP Cookie File\n# generato da VideoDownloader\n");
    for c in cs {
        let domain = c
            .domain()
            .map(|d| {
                if d.starts_with('.') {
                    d.to_string()
                } else {
                    format!(".{d}")
                }
            })
            .unwrap_or_else(|| format!(".{site}"));
        let include_sub = if domain.starts_with('.') { "TRUE" } else { "FALSE" };
        let secure = if c.secure().unwrap_or(false) { "TRUE" } else { "FALSE" };
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t2145916800\t{}\t{}\n",
            domain,
            include_sub,
            c.path().unwrap_or("/"),
            secure,
            c.name(),
            c.value()
        ));
    }
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    let _ = std::fs::create_dir_all(&dir);
    let fname = if site == "YouTube" {
        "cookies.txt".to_string()
    } else {
        format!("cookies-{}.txt", site.replace(['.', ':'], "_"))
    };
    let path = dir.join(fname);
    std::fs::write(&path, &out).map_err(|e| format!("scrittura fallita: {e}"))?;
    {
        let st = app.state::<SettingsHolder>();
        let mut s = st.0.lockp();
        s.cookies_file = path.to_string_lossy().to_string();
        settings::store_settings(app, &s);
    }
    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
fn pick_folder(app: tauri::AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = std::sync::mpsc::channel::<Option<std::path::PathBuf>>();
    app.dialog()
        .file()
        .set_title("Scegli la cartella di salvataggio")
        .pick_folder(move |f| {
            tx.send(f.map(|p| p.into_path().unwrap_or_default())).ok();
        });
    rx.recv_timeout(Duration::from_secs(300))
        .ok()
        .flatten()
        .map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
fn import_links(app: tauri::AppHandle) -> Option<Vec<String>> {
    use tauri_plugin_dialog::{DialogExt, FilePath};
    let (tx, rx) = std::sync::mpsc::channel::<Option<FilePath>>();
    app.dialog()
        .file()
        .add_filter("File di testo", &["txt", "list", "csv"])
        .set_title("Importa link")
        .pick_file(move |f| {
            let _ = tx.send(f);
        });
    let path = rx.recv_timeout(Duration::from_secs(300)).ok().flatten()?;
    let path = match path {
        FilePath::Path(p) => p,
        FilePath::Url(u) => std::path::PathBuf::from(u.path()),
    };
    let text = std::fs::read_to_string(path).ok()?;
    Some(
        text.lines()
            .filter_map(|l| args::validate_url(l.trim()))
            .collect(),
    )
}

#[tauri::command]
fn export_links(app: tauri::AppHandle, links: Vec<String>) -> Option<String> {
    use tauri_plugin_dialog::{DialogExt, FilePath};
    let (tx, rx) = std::sync::mpsc::channel::<Option<FilePath>>();
    app.dialog()
        .file()
        .add_filter("File di testo", &["txt"])
        .set_title("Esporta link")
        .set_file_name("links.txt")
        .save_file(move |f| {
            let _ = tx.send(f);
        });
    let path = rx.recv_timeout(Duration::from_secs(300)).ok().flatten()?;
    let path = match path {
        FilePath::Path(p) => p,
        FilePath::Url(u) => std::path::PathBuf::from(u.path()),
    };
    let text = links.join("\n") + "\n";
    std::fs::write(&path, text).ok()?;
    Some(path.to_string_lossy().to_string())
}

#[tauri::command]
fn open_folder(path: String) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let _ = std::process::Command::new("explorer")
            .arg(path)
            .creation_flags(0x08000000)
            .spawn();
    }
}

#[tauri::command]
fn pick_file(app: tauri::AppHandle) -> Option<String> {
    use tauri_plugin_dialog::{DialogExt, FilePath};
    let (tx, rx) = std::sync::mpsc::channel::<Option<FilePath>>();
    app.dialog()
        .file()
        .add_filter("Cookies", &["txt"])
        .set_title("Scegli il file cookies.txt")
        .pick_file(move |f| {
            let _ = tx.send(f);
        });
    let path = rx.recv_timeout(Duration::from_secs(300)).ok().flatten()?;
    let path = match path {
        FilePath::Path(p) => p,
        FilePath::Url(u) => std::path::PathBuf::from(u.path()),
    };
    Some(path.to_string_lossy().to_string())
}

// async: la creazione della webview figlia (add_child) muore in deadlock se
// chiamata da un comando sincrono su Windows (limitazione WebView2)
#[tauri::command]
async fn browser_open(app: tauri::AppHandle, url: String) -> Result<(), String> {
    browser::toggle(&app, true);
    browser::navigate(&app, &url)
}

#[tauri::command]
// async: i bounds di una child webview su Windows (WebView2) vanno mai
// toccati da un comando sincrono, altrimenti si blocca tutto
async fn browser_toggle(app: tauri::AppHandle, open: bool) {
    browser::toggle(&app, open);
}

#[tauri::command]
async fn browser_reopen(app: tauri::AppHandle) {
    browser::reopen(&app);
}

#[tauri::command]
async fn browser_home(app: tauri::AppHandle) -> Result<(), String> {
    browser::eval_js(&app, "window.location.href = 'https://www.youtube.com/'")
}

#[tauri::command]
async fn browser_back(app: tauri::AppHandle) -> Result<(), String> {
    browser::eval_js(&app, "window.history.back()")
}

#[tauri::command]
async fn browser_forward(app: tauri::AppHandle) -> Result<(), String> {
    browser::eval_js(&app, "window.history.forward()")
}

#[tauri::command]
async fn browser_search(app: tauri::AppHandle, service: String, query: String) -> Result<(), String> {
    // se la casella contiene un url, navighiamo direttamente
    let q = query.trim();
    if q.starts_with("http://") || q.starts_with("https://") {
        return browser::navigate(&app, q);
    }
    let url = browser::search_url(&service, q)
        .unwrap_or_else(|| format!("https://duckduckgo.com/?q={}", browser::url_encode(q)));
    browser::navigate(&app, &url)
}

#[tauri::command]
fn list_services() -> serde_json::Value {
    browser::list_services()
}

#[tauri::command]
fn app_exit(app: tauri::AppHandle) {
    engine::kill_all(&app);
    app.exit(0);
}

#[tauri::command]
fn ui_busy(app: tauri::AppHandle) -> bool {
    let state: tauri::State<EngineState> = app.state();
    state.busy.load(Ordering::SeqCst)
}

pub fn run() {
    // Blocco di rete dei domini pubblicitari a livello WebView2 (Chromium
    // host-resolver-rules): complementa gli hook JS di AegisBlock e copre
    // anche script/iframe/img che il JS non puo' fermare. Va impostato
    // PRIMA della creazione di qualunque webview.
    std::env::set_var(
        "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
        "--host-resolver-rules=MAP *.doubleclick.net 127.0.0.1,MAP doubleclick.net 127.0.0.1,MAP *.googlesyndication.com 127.0.0.1,MAP googlesyndication.com 127.0.0.1,MAP *.googletagservices.com 127.0.0.1,MAP *.googleadservices.com 127.0.0.1,MAP *.2mdn.net 127.0.0.1,MAP *.ad.youtube.com 127.0.0.1,MAP *.ads.youtube.com 127.0.0.1,MAP *.adservice.google.com 127.0.0.1,MAP *.adservice.google.it 127.0.0.1,MAP *.an.facebook.com 127.0.0.1",
    );
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .manage(EngineState::new())
        .manage(SettingsHolder(Default::default()))
        .manage(browser::BrowserState(Default::default()))
        .register_uri_scheme_protocol("vdl", |ctx, request| {
            let app = ctx.app_handle();
            let uri = request.uri().to_string();
            let okresp = |body: String| {
                tauri::http::Response::builder()
                    .status(200)
                    .header("Content-Type", "text/html; charset=utf-8")
                    // la pagina del browser aggiunge il contenuto con fetch
                    // (M08): senza questo header la risposta e' opaca e il
                    // pulsante non distingue successo da rifiuto
                    .header("Access-Control-Allow-Origin", "*")
                    .body(body.into_bytes())
                    .unwrap_or_else(|_| http_err())
            };
            let deny = || {
                tauri::http::Response::builder()
                    .status(403)
                    .body(b"forbidden".to_vec())
                    .unwrap()
            };
            let query = uri.split('?').nth(1).unwrap_or("");
            let mut got_url = String::new();
            let mut got_title = String::new();
            let mut got_token = String::new();
            for pair in query.split('&') {
                let mut it = pair.splitn(2, '=');
                let k = it.next().unwrap_or("");
                let v = it.next().unwrap_or("");
                match k {
                    "u" => got_url = browser::percent_decode(v),
                    "t" => got_title = browser::percent_decode(v),
                    "k" => got_token = browser::percent_decode(v),
                    _ => {}
                }
            }
            // token di sessione: solo le pagine a cui noi stessi abbiamo
            // iniettato lo script lo conoscono; ogni altra pagina (anche
            // pubblicita' o siti terzi nel browser) viene respinta
            if got_token != browser::session_token() {
                return deny();
            }
            // .../close = chiudi il browser (via di fuga: ESC o pulsante in pagina)
            if uri.contains("/close") {
                browser::toggle(app, false);
                return okresp("<!doctype html><html><body>chiuso</body></html>".into());
            }
            let url = args::validate_url(&got_url);
            if let Some(url) = url {
                engine::enqueue(app, vec![url], false);
                // toast nella finestra principale: il browser non naviga piu'
                // verso vdl.localhost, quindi la conferma arriva via evento (M08)
                let _ = app.emit(
                    "ui://toast",
                    serde_json::json!({ "key": "addedQueue" }),
                );
            }
            let _ = got_title;
            let body = "<!doctype html><html><head><meta charset='utf-8'><style>body{background:#171717;color:#eee;font:14px system-ui;display:flex;align-items:center;justify-content:center;height:100vh}</style></head><body><button onclick='window.history.back()'>Aggiunto alla coda. Torna indietro</button><script>setTimeout(function(){ window.history.back(); }, 900);</script></body></html>".to_string();
            okresp(body)
        })
        .setup(|app| {
            let handle = app.handle().clone();
            let s = settings::load_settings(&handle);
            // cartella dati (per archivi duplicati e sottoscrizioni) e
            // cartella log dei moduli senza AppHandle (browser)
            if let Ok(dir) = handle.path().app_data_dir() {
                let _ = std::fs::create_dir_all(&dir);
                *handle
                    .state::<EngineState>()
                    .data_dir
                    .lock()
                    .unwrap() = dir.clone();
                let logs = dir.join("logs");
                let _ = std::fs::create_dir_all(&logs);
                browser::set_log_dir(logs);
            }
            *handle.state::<SettingsHolder>().0.lockp() = s.clone();
            engine::start_dispatcher(handle.clone());
            engine::start_emitter(handle.clone());
            engine::start_awake_keeper();
            engine::start_poller(handle.clone());

            // self-test del browser: solo con VDL_BROWSER_SELFTEST=1,
            // apre e chiude il browser e scrive ogni passo su
            // app/browser-debug.log
            if std::env::var("VDL_BROWSER_SELFTEST").as_deref() == Ok("1") {
                let h = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(4));
                    browser::dlog("SELFTEST: begin, opening browser");
                    // 1) probe diretto del protocollo handler
                    if let Err(e) = browser::navigate(
                        &h,
                        "https://vdl.localhost/ajs?r=SELFTEST&u=direct",
                    ) {
                        browser::dlog(&format!("SELFTEST: navigate err {e}"));
                    }
                    std::thread::sleep(Duration::from_secs(3));
                    // 2) pagina reale: il ping arrivera' dopo 5s dal load
                    if let Err(e) = browser::navigate(&h, "https://example.com") {
                        browser::dlog(&format!("SELFTEST: navigate err {e}"));
                    }
                    std::thread::sleep(Duration::from_secs(9));
                    if let Some(wv) = h.get_webview(browser::BROWSER_LABEL) {
                        for probe in [
                            "https://example.com/",
                            "https://www.youtube.com/",
                            "https://vdl.localhost/",
                        ] {
                            match wv
                                .cookies_for_url(probe.parse().unwrap())
                            {
                                Ok(cs) => {
                                    let vals: Vec<String> = cs
                                        .iter()
                                        .map(|c| format!("{}={}", c.name(), c.value()))
                                        .collect();
                                    browser::dlog(&format!(
                                        "SELFTEST: cookies[{probe}] = {:?}",
                                        vals
                                    ));
                                }
                                Err(e) => {
                                    browser::dlog(&format!(
                                        "SELFTEST: cookies[{probe}] err {e}"
                                    ));
                                }
                            }
                        }
                    }
                    browser::dlog(&format!(
                        "SELFTEST: done, wv_exists={}",
                        h.get_webview(browser::BROWSER_LABEL).is_some()
                    ));
                });
            }

            // relayout del browser (M06/M07): un solo thread dedicato con
            // debounce, svegliato dagli eventi resize/scale; niente piu' un
            // thread ogni 800 ms per sempre e niente 3 thread per ogni resize
            {
                let h = handle.clone();
                browser::start_layout_loop(h);
            }

            // === icona nel vassoio di sistema ===
            {
                let show_i = tauri::menu::MenuItem::with_id(
                    app.handle(),
                    "show",
                    "Mostra VideoDownloader",
                    true,
                    None::<&str>,
                )?;
                let quit_i = tauri::menu::MenuItem::with_id(
                    app.handle(),
                    "quit",
                    "Esci",
                    true,
                    None::<&str>,
                )?;
                let menu =
                    tauri::menu::Menu::with_items(app.handle(), &[&show_i, &quit_i])?;
                let _ = tauri::tray::TrayIconBuilder::with_id("vd-tray")
                    .icon(app.default_window_icon().unwrap().clone())
                    .tooltip("VideoDownloader")
                    .menu(&menu)
                    .on_menu_event(move |app, ev| match ev.id.as_ref() {
                        "show" => {
                            let h = app.clone();
                            let hw = h.clone();
                            let _ = h.run_on_main_thread(move || {
                                if let Some(w) = hw.get_window("main") {
                                    let _ = w.show();
                                    let _ = w.set_focus();
                                }
                            });
                        }
                        "quit" => {
                            engine::kill_all(app);
                            app.exit(0);
                        }
                        _ => {}
                    })
                    .build(app.handle())?;
            }

            // layout della finestra: la webview ui occupa tutto, il browser si
            // sovrappone in basso quando aperto
            let win = handle.get_webview_window("main").unwrap();
            win.on_window_event(move |e| match e {
                tauri::WindowEvent::Resized(_) => {
                    browser::request_layout(&handle);
                }
                tauri::WindowEvent::ScaleFactorChanged { .. } => {
                    browser::request_layout(&handle);
                }
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    // chiudi-nel-vassoio: nascondi la finestra invece di uscire
                    let close_tray = handle
                        .state::<SettingsHolder>()
                        .0
                        .lock()
                        .unwrap()
                        .close_to_tray;
                    if close_tray {
                        api.prevent_close();
                        let h2 = handle.clone();
                        let hw = h2.clone();
                        let _ = h2.run_on_main_thread(move || {
                            if let Some(w) = hw.get_window("main") {
                                let _ = w.hide();
                            }
                        });
                    } else {
                        let busy = handle.state::<EngineState>().busy.load(Ordering::SeqCst);
                        let confirm = handle
                            .state::<SettingsHolder>()
                            .0
                            .lock()
                            .unwrap()
                            .confirm_exit;
                        if busy && confirm {
                            api.prevent_close();
                            let _ = handle.emit("ui://confirm-exit", ());
                        } else {
                            engine::kill_all(&handle);
                        }
                    }
                }
                _ => {}
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            update_settings,
            add_urls,
            get_tasks,
            task_control,
            export_browser_cookies,
            export_browser_cookies_current,
            mail::temp_create,
            mail::temp_remove,
            mail::temp_refresh,
            mail::temp_read,
            mail::check_updates,
            pick_folder,
            import_links,
            export_links,
            browser_open,
            browser_toggle,
            browser_reopen,
            browser_home,
            browser_back,
            browser_forward,
            browser_search,
            list_services,
            open_folder,
            pick_file,
            app_exit,
            ui_busy
        ])
        .run(tauri::generate_context!())
        .expect("errore avvio app");
}

fn http_err() -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder().status(400).body(vec![]).unwrap()
}
