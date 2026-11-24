// Browser integrato: seconda webview agganciata alla finestra principale,
// con script iniettato che aggiunge il pulsante "Scarica questo contenuto".
// La pagina remota manda l'url all'app con lo schema personalizzato vdl://.
use tauri::{AppHandle, Emitter, Manager, WebviewUrl};

pub const BROWSER_LABEL: &str = "browser";
pub const DEFAULT_HEIGHT: f64 = 420.0;
// altezza della barra del browser (parte della UI principale, sempre sopra)
pub const TOPBAR: f64 = 48.0;

#[derive(Clone)]
pub struct BrowserLayout {
    pub open: bool,
    pub height: f64,
    pub last_url: String,
    pub last_recreate: Option<std::time::Instant>,
}

impl Default for BrowserLayout {
    fn default() -> Self {
        Self {
            open: false,
            height: DEFAULT_HEIGHT,
            last_url: String::new(),
            last_recreate: None,
        }
    }
}

pub struct BrowserState(pub std::sync::Mutex<BrowserLayout>);

// log diagnostico: attivo solo con VDL_BROWSER_SELFTEST=1
pub fn dlog(msg: &str) {
    if std::env::var("VDL_BROWSER_SELFTEST").as_deref() != Ok("1") {
        return;
    }
    use std::io::Write;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("C:/Users/user/VideoDownloader/app/browser-debug.log")
    {
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}

fn services() -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    // (nome, colore, home, url di ricerca con {q})
    vec![
        ("YouTube", "#ff0000", "https://www.youtube.com/", "https://www.youtube.com/results?search_query={q}"),
        ("SoundCloud", "#ff5500", "https://soundcloud.com/", "https://soundcloud.com/search?q={q}"),
        ("Facebook", "#1877f2", "https://www.facebook.com/", "https://www.facebook.com/search/top?q={q}"),
        ("Vimeo", "#22d6d6", "https://vimeo.com/", "https://vimeo.com/search?q={q}"),
        ("Twitch", "#9146ff", "https://www.twitch.tv/", "https://www.twitch.tv/search?term={q}"),
        ("Dailymotion", "#0066dc", "https://www.dailymotion.com/", "https://www.dailymotion.com/search/{q}"),
        ("Bilibili", "#00a1d6", "https://www.bilibili.com/", "https://search.bilibili.com/all?keyword={q}"),
        ("TikTok", "#111111", "https://www.tiktok.com/", "https://www.tiktok.com/search?q={q}"),
        ("Pinterest", "#e60023", "https://it.pinterest.com/", "https://it.pinterest.com/search/pins/?q={q}"),
        ("Instagram", "#e4405f", "https://www.instagram.com/", "https://www.instagram.com/"),
        ("Reddit", "#ff4500", "https://www.reddit.com/", "https://www.reddit.com/search/?q={q}"),
        ("X/Twitter", "#1d9bf0", "https://x.com/", "https://x.com/search?q={q}"),
    ]
}

pub fn layout(app: &AppHandle) {
    // WebView2 su Windows esige che bounds/show/hide di una webview figlia
    // partano dal thread principale (UI); da altri thread falliscono in
    // silenzio. Qualsiasi chiamata arriva a layout_on_main via main thread.
    let h = app.clone();
    let _ = app.run_on_main_thread(move || layout_on_main(&h));
}

fn layout_on_main(app: &AppHandle) {
    dlog("layout_on_main: enter");
    // NB: get_webview_window("main") ritorna None dopo la prima add_child
    // (finestra multi-webview): serve get_window, che resta valido
    let Some(win) = app.get_window("main") else {
        dlog("layout_on_main: NO main window");
        return;
    };
    let scale = win.scale_factor().unwrap_or(1.0);
    let Ok(physical) = win.inner_size() else { return };
    let logical = physical.to_logical(scale);

    let st = app.state::<BrowserState>();
    let bl = st.0.lock().unwrap().clone();
    let bopen = bl.open;
    let h = if bopen { bl.height } else { 0.0 };

    if let Some(wv) = app.get_webview(BROWSER_LABEL) {
        dlog(&format!(
            "layout_on_main: webview found, open={} h={} logical={}x{}",
            bopen, h, logical.width, logical.height
        ));
        if h > 0.0 {
            // sotto la barra del browser: da TOPBAR fino al fondo finestra
            let pos = tauri::LogicalPosition::<f64>::new(0.0, TOPBAR);
            let size = tauri::LogicalSize::<f64>::new(
                logical.width,
                (logical.height - TOPBAR).max(80.0),
            );
            // sizetarget in pixel fisici, per confrontarla con i bounds
            // reali riportati dalla webview
            let exp_w = (size.width * scale).round() as i32;
            let exp_h = (size.height * scale).round() as i32;
            let mut wrong_size = false;
            if let Ok(b) = wv.bounds() {
                let (bw, bh) = match b.size {
                    tauri::Size::Physical(s) => (s.width as i32, s.height as i32),
                    tauri::Size::Logical(s) => {
                        ((s.width * scale).round() as i32, (s.height * scale).round() as i32)
                    }
                };
                wrong_size = (bw - exp_w).abs() > 24 || (bh - exp_h).abs() > 24;
            }
            if wrong_size {
                // set_bounds non ha effetto in questo contesto: ricreare la
                // webview alla dimensione giusta (limite anti-loop: max
                // una ricreazione ogni 2 secondi)
                let now = std::time::Instant::now();
                let late = bl
                    .last_recreate
                    .map(|t| now.duration_since(t).as_secs_f64() > 2.0)
                    .unwrap_or(true);
                if late {
                    dlog("layout_on_main: RECREATE (size wrong)");
                    st.0.lock().unwrap().last_recreate = Some(now);
                    let url = wv
                        .url()
                        .map(|u| u.to_string())
                        .ok()
                        .filter(|u| !u.is_empty())
                        .unwrap_or_else(|| bl.last_url.clone());
                    let _ = wv.close();
                    let h2 = app.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        let _ = ensure_webview(&h2, &url);
                    });
                    return;
                }
            }
            let rect = tauri::Rect {
                position: pos.into(),
                size: size.into(),
            };
            let r1 = wv.set_bounds(rect);
            let r2 = wv.show();
            dlog(&format!(
                "layout_on_main: set_bounds={r1:?} show={r2:?}"
            ));
        } else {
            // chiuso: la webview viene DISTRUTTA, cosi' non puo' restare
            // a vista in nessun caso
            let r = wv.close();
            dlog(&format!(
                "layout_on_main: CLOSE branch, close() result={r:?}"
            ));
        }
    } else {
        dlog(&format!(
            "layout_on_main: webview NOT found (open={} h={})",
            bopen, h
        ));
    }
    let _ = win.emit(
        "ui://layout",
        serde_json::json!({ "browserOpen": bl.open, "browserHeight": h }),
    );
}

pub fn ensure_webview(app: &AppHandle, start_url: &str) -> Result<(), String> {
    let Some(win) = app.get_window("main") else {
        return Err("finestra principale non trovata".into());
    };
    if app.get_webview(BROWSER_LABEL).is_some() {
        {
            let st = app.state::<BrowserState>();
            let mut o = st.0.lock().unwrap();
            o.open = true;
            o.last_url = start_url.to_string();
        }
        layout(app);
        return Ok(());
    }
    {
        let st = app.state::<BrowserState>();
        let mut o = st.0.lock().unwrap();
        o.open = true;
        o.height = DEFAULT_HEIGHT;
        o.last_url = start_url.to_string();
    }
    let url: tauri::Url = start_url
        .parse()
        .map_err(|e| format!("url non valido: {}", e))?;
    let builder = tauri::webview::WebviewBuilder::new(BROWSER_LABEL, WebviewUrl::External(url));
    // NB: in questo setup l'initialization_script NON viene eseguito dalle
    // pagine della webview figlia (verificato con self-test + telemetria),
    // quindi lo stesso blob viene iniettato via eval() a ogni caricamento
    // pagina (Started e Finished). Tutti gli script hanno guardie
    // di idempotenza (window.__flag), quindi doppie iniezioni sono innocue.
    let blob = init_script_for(app);
    let blob_for_load = blob.clone();
    let builder = builder.on_page_load(move |wv, ev| {
        let ev_name = match ev.event() {
            tauri::webview::PageLoadEvent::Started => "started",
            tauri::webview::PageLoadEvent::Finished => "finished",
        };
        let url = wv.url().map(|u| u.to_string()).unwrap_or_default();
        dlog("page_load fired");
        dlog(&format!("page_load event={} url={}", ev_name, url));
        let _ = wv.eval(&blob_for_load);
    });
    let builder = builder.initialization_script(blob);

    let scale = win.scale_factor().unwrap_or(1.0);
    let physical = win.inner_size().map_err(|e| e.to_string())?;
    let logical = physical.to_logical(scale);
    let rect = tauri::Rect {
        position: tauri::LogicalPosition::new(0.0, TOPBAR).into(),
        size: tauri::LogicalSize::<f64>::new(
            logical.width,
            (logical.height - TOPBAR).max(80.0),
        )
        .into(),
    };
    win.add_child(builder, rect.position, rect.size)
        .map_err(|e| e.to_string())?;
    layout(app);
    Ok(())
}

pub fn toggle(app: &AppHandle, open: bool) {
    {
        let st = app.state::<BrowserState>();
        let mut o = st.0.lock().unwrap();
        o.open = open;
    }
    layout(app);
}

pub fn navigate(app: &AppHandle, url: &str) -> Result<(), String> {
    ensure_webview(app, url)?;
    let wv = app.get_webview(BROWSER_LABEL).ok_or("webview assente")?;
    wv.eval(&format!("window.location.href = {}", json_str(url)))
        .map_err(|e| e.to_string())
}

pub fn eval_js(app: &AppHandle, js: &str) -> Result<(), String> {
    let wv = app
        .get_webview(BROWSER_LABEL)
        .ok_or("il browser non è aperto")?;
    wv.eval(js).map_err(|e| e.to_string())
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "''".into())
}

pub fn search_url(engine: &str, q: &str) -> Option<String> {
    let svc = services()
        .into_iter()
        .find(|(name, ..)| name.eq_ignore_ascii_case(engine))?;
    Some(svc.3.replace("{q}", &uri_encode(q)))
}

pub fn list_services() -> serde_json::Value {
    serde_json::json!(services()
        .into_iter()
        .map(|(n, c, home, search)| serde_json::json!({
            "name": n, "color": c, "home": home, "search": search
        }))
        .collect::<Vec<_>>())
}

pub fn url_encode(s: &str) -> String {
    uri_encode(s)
}

fn uri_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

// script base dell'app (pulsanti Scarica/Chiudi iniettati nelle pagine)
pub const VDL_SCRIPT: &str = r#"
(function () {
  if (window.__vdlInstalled) return;
  window.__vdlInstalled = true;
  function closeBrowser() {
    window.location.href = 'https://vdl.localhost/close';
  }
  // ESC chiude il browser quando non c'e' un video a tutto schermo
  document.addEventListener('keydown', function (e) {
    if (e.key === 'Escape' && !document.fullscreenElement) closeBrowser();
  }, true);
  function install() {
    var root = document.body || document.documentElement;
    if (!root || document.getElementById('vdl-grab')) return;
    var b = document.createElement('button');
    b.id = 'vdl-grab';
    b.textContent = 'Scarica questo contenuto';
    b.style.cssText = 'position:fixed;right:18px;bottom:18px;z-index:2147483647;' +
      'background:#5cb85c;color:#fff;border:none;padding:12px 20px;border-radius:24px;' +
      'font:600 14px system-ui;box-shadow:0 4px 14px rgba(0,0,0,.4);cursor:pointer;';
    b.addEventListener('click', function () { b.style.opacity = '0.5'; send(); });
    root.appendChild(b);
    // pulsante di chiusura sempre visibile (anche a tutto schermo)
    var x = document.createElement('button');
    x.id = 'vdl-close';
    x.textContent = '\u2715';
    x.title = 'Chiudi browser (ESC)';
    x.style.cssText = 'position:fixed;top:10px;right:10px;z-index:2147483647;' +
      'background:rgba(217,83,79,.92);color:#fff;border:none;width:36px;height:36px;' +
      'border-radius:50%;font:700 15px system-ui;cursor:pointer;box-shadow:0 2px 10px rgba(0,0,0,.5);';
    x.addEventListener('click', closeBrowser);
    root.appendChild(x);
  }
  function send() {
    var u = window.location.href;
    var t = document.title || u;
    window.location.href = 'https://vdl.localhost/add?u=' + encodeURIComponent(u) + '&t=' + encodeURIComponent(t);
  }
  install();
  // l'observer puo' girare prima che documentElement esista (inizione via
  // eval a navigazione in corso): riprova finche' il documento non c'e'
  function vdlObserve() {
    try {
      new MutationObserver(install).observe(document.documentElement, { childList: true, subtree: true });
    } catch (e) { setTimeout(vdlObserve, 100); }
  }
  vdlObserve();
  document.addEventListener('DOMContentLoaded', install);
})();
"#;

// ============ integrazione AegisBlock (adblock personale) ============
// WebView2 non supporta le estensioni Chrome: i componenti dell'estensione
// youtube-adblock vengono iniettati come script di inizializzazione.
pub const ADBLOCK_MAIN: &str = include_str!("./adblock/main-world.js");
pub const ADBLOCK_NET: &str = include_str!("./adblock/netban.js");
pub const ADBLOCK_YT: &str = include_str!("./adblock/youtube.js");

// probe: conferma che il protocollo vdl:// risponde dalla pagina; se non
// risponde nasconde i pulsanti iniettati che dipendono da esso
pub const AEGIS_PING: &str = r#"
function vdlCookie() {
  var r = window.__AEGIS_DEBUG || {};
  try {
    document.cookie = 'vdlaegis=' + (window.__AEGIS_INCLUDED ? 'M' : '-') +
      (window.__vdlNetBan ? 'N' : '-') + (window.__VDL_YT_COSM ? 'Y' : '-') +
      '|ST' + (r.stripped || 0) + '|AP' + (r.playerApi || 0) +
      '; path=/; max-age=300';
  } catch (e) {}
}
vdlCookie();
setInterval(vdlCookie, 5000);
try {
  document.cookie = 'vdlaegis=' + (window.__AEGIS_INCLUDED ? 'M' : '-') +
    (window.__vdlNetBan ? 'N' : '-') + (window.__VDL_YT_COSM ? 'Y' : '-') +
    '; path=/; max-age=300';
} catch (e) {}
function vdlRep(m) {
  try {
    new Image().src = 'https://vdl.localhost/ajs?r=' + encodeURIComponent(m) +
      '&u=' + encodeURIComponent(location.hostname + location.pathname.slice(0, 60));
  } catch (e) {}
}
setTimeout(function () {
  var r = window.__AEGIS_DEBUG || {};
  vdlRep('YT=' + (location.hostname.indexOf('youtube') !== -1 ? 1 : 0) +
    ',MAIN=' + (window.__AEGIS_INCLUDED ? 1 : 0) +
    ',NET=' + (window.__vdlNetBan ? 1 : 0) +
    ',COSM=' + (window.__VDL_YT_COSM ? 1 : 0) +
    ',FH=' + (r.fetchHook ? 1 : 0) +
    ',ST=' + (r.stripped || 0));
  fetch('https://vdl.localhost/ajs?r=ALIVE&u=' + encodeURIComponent(location.hostname))
    .catch(function () {
      var b = document.getElementById('vdl-grab');
      if (b) b.style.display = 'none';
      var x = document.getElementById('vdl-close');
      if (x) x.style.display = 'none';
    });
}, 4000);
"#;

pub fn init_script_for(app: &AppHandle) -> String {
    let st = app.state::<crate::settings::SettingsHolder>();
    let adblock = st.0.lock().unwrap().adblock;
    let mut s = VDL_SCRIPT.to_string();
    if adblock {
        // JSON-prune di YouTube + ban di rete (fetch/XHR/beacon) + cosmetici/skipper
        s.push_str(ADBLOCK_MAIN);
        s.push('\n');
        s.push_str(ADBLOCK_NET);
        s.push('\n');
        s.push_str(ADBLOCK_YT);
        s.push('\n');
        s.push_str(AEGIS_PING);
    }
    s
}

// log di telemetria aegis (sempre attivo, un file di poche righe)
pub fn ping_log(msg: &str) {
    use std::io::Write;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("C:/Users/user/VideoDownloader/app/aegis-ping.log")
    {
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}
