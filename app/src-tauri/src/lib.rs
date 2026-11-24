// Colleghamento di tutto: finestra, comandi, motore, browser, impostazioni.
mod browser;
mod engine;
mod settings;

use engine::EngineState;
use settings::{Settings, SettingsHolder};
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{Emitter, Manager};

#[tauri::command]
fn get_settings(state: tauri::State<SettingsHolder>) -> Settings {
    state.0.lock().unwrap().clone()
}

#[tauri::command]
fn save_settings(
    app: tauri::AppHandle,
    state: tauri::State<SettingsHolder>,
    settings: Settings,
) -> Settings {
    let start = settings.start_with_system;
    {
        let mut s = state.0.lock().unwrap();
        *s = settings;
        settings::store_settings(&app, &s);
    }
    apply_autostart(&app, start);
    state.0.lock().unwrap().clone()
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
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty() && (l.contains("http") || l.starts_with("www.")))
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
                    .header("Access-Control-Allow-Origin", "*")
                    .body(body.into_bytes())
                    .unwrap_or_else(|_| http_err())
            };
            // .../close = chiudi il browser (via di fuga: ESC o pulsante in pagina)
            if uri.contains("/close") {
                browser::toggle(app, false);
                return okresp("<!doctype html><html><body>chiuso</body></html>".into());
            }
            // telemetria aegis: quali hook hanno girato nella pagina
            if uri.contains("/ajs") {
                browser::ping_log(&uri);
                return okresp("ok".into());
            }
            let query = uri.split('?').nth(1).unwrap_or("");
            let mut got_url = String::new();
            let mut got_title = String::new();
            for pair in query.split('&') {
                let mut it = pair.splitn(2, '=');
                let k = it.next().unwrap_or("");
                let v = it.next().unwrap_or("");
                match k {
                    "u" => got_url = browser::percent_decode(v),
                    "t" => got_title = browser::percent_decode(v),
                    _ => {}
                }
            }
            if !got_url.is_empty() {
                engine::enqueue(app, vec![got_url], false);
            }
            let _ = got_title;
            let body = format!(
                "<!doctype html><html><head><meta charset='utf-8'><style>body{{background:#171717;color:#eee;font:14px system-ui;display:flex;align-items:center;justify-content:center;height:100vh}}</style></head><body><button onclick='window.history.back()'>Aggiunto alla coda. Torna indietro</button><script>setTimeout(function(){{ window.history.back(); }}, 900);</script></body></html>"
            );
            okresp(body)
        })
        .setup(|app| {
            let handle = app.handle().clone();
            let s = settings::load_settings(&handle);
            // cartella dati (per archivi duplicati e sottoscrizioni)
            if let Ok(dir) = handle.path().app_data_dir() {
                let _ = std::fs::create_dir_all(&dir);
                *handle
                    .state::<EngineState>()
                    .data_dir
                    .lock()
                    .unwrap() = dir;
            }
            *handle.state::<SettingsHolder>().0.lock().unwrap() = s.clone();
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

            // telemetria permanente aegis: legge il cookie vdlaegis scritto
            // dagli script iniettati nel browser e lo logga solo quando cambia
            {
                let h = handle.clone();
                std::thread::spawn(move || {
                    let mut last = String::new();
                    loop {
                        std::thread::sleep(Duration::from_secs(10));
                        if let Some(wv) = h.get_webview(browser::BROWSER_LABEL) {
                            if let Ok(cs) = wv.cookies_for_url(
                                "https://www.youtube.com/".parse().unwrap(),
                            ) {
                                for c in cs {
                                    if c.name() == "vdlaegis" {
                                        let v = c.value().to_string();
                                        if v != last {
                                            browser::ping_log(&format!("COOKIE {v}"));
                                            last = v;
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
            }

            // rinfresco periodico del layout del browser: massimizzo/schermo
            // intero a volte non generano (o li perdiamo) eventi affidabili,
            // cosi' la webview resta alla dimensione vecchia; qui la
            // ritarghiamo comunque entro un secondo
            {
                let h = handle.clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(Duration::from_millis(800));
                    browser::layout(&h);
                });
            }

            // layout della finestra: la webview ui occupa tutto, il browser si
            // sovrappone in basso quando aperto
            let win = handle.get_webview_window("main").unwrap();
            win.on_window_event(move |e| match e {
                tauri::WindowEvent::Resized(_) => {
                    browser::layout(&handle);
                    // massimizza/ripristino/schermo intero: a volte aliqua il
                    // layout arriva prima che le dimensioni siano definitive;
                    // ripetuto il posizionamento con ritardo
                    for ms in [120u64, 400u64, 1000u64] {
                        let h2 = handle.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(ms));
                            let h3 = h2.clone();
                            let _ = h2.run_on_main_thread(move || browser::layout(&h3));
                        });
                    }
                }
                tauri::WindowEvent::ScaleFactorChanged { .. } => {
                    browser::layout(&handle);
                }
                tauri::WindowEvent::CloseRequested { api, .. } => {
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
                _ => {}
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            add_urls,
            get_tasks,
            task_control,
            pick_folder,
            import_links,
            export_links,
            browser_open,
            browser_toggle,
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
