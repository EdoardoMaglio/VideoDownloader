// Carica la UI reale (app/src/index.html + app.js) in jsdom con un backend
// Tauri simulato che si comporta come quello Rust:
//  - update_settings applica SOLO i campi della patch (come lib.rs)
//  - save_settings SOSTITUISCE tutte le impostazioni con quelle ricevute
//  - export_browser_cookies* scrive cookies_file lato backend
"use strict";
const fs = require("fs");
const path = require("path");
const { JSDOM } = require("jsdom");

const SRC = path.join(__dirname, "..", "..", "app", "src");

function defaultSettings() {
  return {
    language: "it", download_mode: "video", quality: "best", framerate: "",
    codec: "", container: "auto", save_dir: "", max_concurrent: 2,
    autoplay: true, prevent_sleep: true, playlist_subdirs: true,
    number_files: false, skip_duplicates: true, make_m3u: false,
    embed_subs: false, search_audio_tags: true, notify_on_complete: true,
    confirm_exit: true, start_with_system: false, cookies_file: "",
    subscriptions: [], poll_minutes: 30, adblock: true, speed_limit: "",
    retries: 10, close_to_tray: false, audio_fmt: "mp3", audio_quality: "0",
    sub_langs: "", svg360: false, check_updates: true, img_format: "",
    img_container: "folder", temp_accounts: [], custom_engine: "",
  };
}

const tick = (ms = 0) => new Promise((r) => setTimeout(r, ms));

async function boot(opts = {}) {
  const backend = {
    settings: Object.assign(defaultSettings(), opts.settings || {}),
    calls: [],
    latest: opts.latest === undefined ? null : opts.latest,
    version: opts.version || "0.3.4",
  };
  const handlers = {};
  const clone = (o) => JSON.parse(JSON.stringify(o));

  async function invoke(cmd, args) {
    backend.calls.push({ cmd, args: args && clone(args) });
    switch (cmd) {
      case "get_settings": return clone(backend.settings);
      case "save_settings": backend.settings = clone(args.settings); return clone(backend.settings);
      case "update_settings":
        // come update_settings in lib.rs: merge solo dei campi inviati
        backend.settings = Object.assign(backend.settings, clone(args.patch || {}));
        return clone(backend.settings);
      case "export_browser_cookies":
      case "export_browser_cookies_current": {
        const p = "C:\\Users\\user\\AppData\\Roaming\\com.videodownloader.pro\\cookies.txt";
        await tick(5);
        backend.settings.cookies_file = p; // come lib.rs:154-159
        return p;
      }
      case "pick_folder": return "D:\\Video\\Progetti";
      case "pick_file": return "C:\\cookies\\yt.txt";
      case "list_services": return [{ name: "YouTube", color: "#f00", home: "https://www.youtube.com/" }];
      case "get_tasks": return { tasks: [], active: 0 };
      case "check_updates": return { current: backend.version, latest: backend.latest };
      default: return null;
    }
  }
  function listen(evt, cb) {
    (handlers[evt] = handlers[evt] || []).push(cb);
    return Promise.resolve(() => {});
  }

  const html = fs.readFileSync(path.join(SRC, "index.html"), "utf8")
    .replace('<script src="app.js"></script>', "");
  const dom = new JSDOM(html, { runScripts: "outside-only", pretendToBeVisual: true });
  const w = dom.window;
  w.__TAURI__ = { core: { invoke }, event: { listen } };
  // registra ogni messaggio mostrato nella barra di stato
  const statusLog = [];
  new w.MutationObserver(() => {
    const t = w.document.getElementById("statusText").textContent;
    if (t) statusLog.push(t);
  }).observe(w.document.getElementById("statusText"), { childList: true, characterData: true, subtree: true });
  w.eval(fs.readFileSync(path.join(SRC, "app.js"), "utf8"));
  await tick(30);

  return {
    window: w,
    doc: w.document,
    $: (id) => w.document.getElementById(id),
    backend,
    statusLog,
    emit(evt, payload) { (handlers[evt] || []).forEach((cb) => cb({ payload })); },
    change(id, value) {
      const el = w.document.getElementById(id);
      if (el.type === "checkbox") el.checked = value; else el.value = value;
      el.dispatchEvent(new w.Event("change"));
    },
    close() { w.close(); },
  };
}

function task(over = {}) {
  return Object.assign({
    id: 1, url: "https://www.youtube.com/watch?v=x", mode: "video",
    status: "attivo", progress: 10, speed: "1MiB/s", eta: "00:30",
    title: "Video di prova", file: "", message: "", subscription: false,
  }, over);
}

module.exports = { boot, tick, task, defaultSettings };
