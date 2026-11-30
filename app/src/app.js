// VideoDownloader - logica UI (Tauri 2, API globali __TAURI__)

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const EVT_TASKS = "dl://tasks";
const $ = (id) => document.getElementById(id);

let settings = null;
let tasks = [];
let services = [];
let currentService = "YouTube";
let customDir = "";
let LANG = "it";

// ---------- i18n ----------
const I18N = {
  it: {
    paste: "Incolla il collegamento",
    autoDl: "Scarica subito",
    dlLabel: "Scarica",
    qualityLabel: "Qualità",
    formatLabel: "Formato",
    saveLabel: "Salva in",
    codecLabel: "Codec",
    fpsLabel: "FPS",
    modeImages: "Immagini",
    imgFmtLabel: "Immagini",
    imgContLabel: "Contenitore",
    imgFmtT: "Formato immagini (modalita' Immagini)",
    imgContT: "Come salvare i caroselli",
    retry: "Riprova",
    speedRow: "Limite di velocita' dei download",
    retriesRow: "Tentativi automatici in caso di errore",
    trayRow: "Alla chiusura, resta nel vassoio di sistema",
    cookiesExtracting: "Estrazione cookie in corso...",
    cookiesOk: "Cookie estratti: ",
    vrRow: "Video VR/360: forza mp4 e conserva i metadati sferici",
    subLangsRow: "Lingue sottotitoli (es. it,en; vuoto = tutte)",
    audioFmtRow: "Formato audio",
    audioQualRow: "Qualita'",
    updRow: "Controlla aggiornamenti all'avvio (funziona se il repo GitHub e' pubblico)",
    btnUpdate: "Verifica aggiornamenti",
    updUpToDate: "Sei aggiornato (v",
    updFound: "Aggiornamento disponibile: v",
    updNone: "Nessun aggiornamento trovato (repo privato o offline)",
    accHint: "Crea caselle email usa-e-getta (mail.tm) da usare per registrarti nel browser integrato. Qui ricevi la posta e i link di verifica.",
    tempPh: "nota (es. pinterest - canale rock)",
    tempCreate: "Crea email",
    tempCreating: "Creazione email temporanea...",
    tempCreated: "Email creata: ",
    tempCopy: "Copia indirizzo",
    tempRefresh: "Aggiorna inbox",
    tempEmpty: "Nessun account: creane uno qui sopra.",
    tempInboxSel: "Prima seleziona un account (clicca \"inbox\").",
    tempInboxOk: "Messaggi: ",
    noMsgs: "(posta vuota)",
    tempLoading: "Aggiorno la posta...",
    tempDelete: "elimina",
    tempInboxB: "inbox",
    copied: "Copiato",
    modeVideo: "Video",
    modeAudio: "Audio",
    modeSubs: "Sottotitoli",
    modeTrack: "Tracce audio",
    qBest: "Il meglio",
    saveCustom: "Sfoglia...",
    dlNow: "Scarica ora",
    importLinks: "Importa link",
    exportLinks: "Esporta link",
    clear: "Svuota",
    linksPh: "Incolla qui i link (uno o piu', uno per riga) e premi \u00abScarica ora\u00bb...",
    pasteHint: "Link incollati: premi \u00abScarica ora\u00bb per avviare il download.",
    pasteAuto: "Link aggiunti alla coda: download avviati.",
    addrPh: "Cerca o incolla un url...",
    quickPh: "Incolla qui i link (uno o piu', uno per riga) e premi Invio...",
    quickAdd: "Scarica",
    search: "Ricerca",
    homeT: "Home",
    backT: "Indietro",
    fwdT: "Avanti",
    closeT: "Chiudi browser",
    gearT: "Impostazioni",
    statusReady: "Pronto.",
    statusActive: "Download in corso: ",
    statusActiveSuffix: " attivo/i",
    remain: "rimane ",
    pause: "Pausa",
    cancel: "Annulla",
    resume: "Riprendi",
    remove: "Rimuovi",
    openFolder: "Apri cartella",
    srvT: "Sito su cui cercare (YouTube, SoundCloud...) — poi scrivi e premi Ricerca",
    s_attivo: "attivo",
    s_attesa: "attesa",
    s_pausa: "pausa",
    s_fatto: "fatto",
    s_errore: "errore",
    s_annullato: "annullato",
    tabGenerale: "Generale",
    tabAvanzati: "Avanzati",
    tabNotifica: "Notifica",
    tabAutorizzazione: "Autorizzazione",
    tabSottoscrizioni: "Sottoscrizioni",
    langLabel: "Lingua",
    adblockRow: "Blocca la pubblicita' nel browser (AegisBlock)",
    adblockHint: "AdBlock aggiornato: riapri il browser per applicarlo.",
    engineRow: "Motore yt-dlp personalizzato (percorso, vuoto = auto)",
    withSystem: "Avvia con il sistema",
    autoPaste: "Scarica automaticamente i link incollati",
    confirmExitRow: "Conferma l'uscita se ci sono download attivi",
    concurrent: "Download simultanei: ",
    hintConc: "Un valore alto accelera ma puo' portare a limitazioni temporanee da parte dei servizi.",
    preventSleep: "Previeni la sospensione durante i download",
    subdirs: "Sottocartelle per playlist e canali",
    numberFiles: "Numera i file nelle playlist",
    skipDup: "Salta i duplicati gia' scaricati",
    m3u: "Genera file .m3u per le playlist",
    embedSubs: "Incorpora sottotitoli nel video se possibili",
    tags: "Cerca tag audio in base al titolo",
    notifyRow: "Mostra una notifica quando il download e' finito",
    hintNotify: "Le notifiche usano quelle di Windows: nessun dato lascia il PC.",
    hintCookies: "Per i video privati o con restrinzioni di eta' importa un file cookies.txt (Netscape) esportato dal browser con un'estensione tipo \"Get cookies.txt\".",
    cookiesBtn: "Scegli cookies.txt",
    cookiesPh: "nessun file selezionato",
    hintSubs: "Canali o playlist controllati ogni ciclo: i nuovi video vengono scaricati automaticamente (solo contenuti mai scaricati).",
    subPh: "url di canale o playlist",
    subAdd: "Aggiungi",
    pollLabel: "Frequenza di controllo: ",
    pollSuffix: " min",
    done: "Fatto",
    exitTitle: "Download in corso",
    exitMsg: "Chiudere l'app ora interrompe i download attivi. Continuare?",
    exitCancel: "Annulla",
    exitConfirm: "Chiudi comunque",
    clipboardErr: "Autorizza l'accesso alla clipboard e riprova.",
    importedPrefix: "Importati ",
    importedSuffix: " link.",
    notifTitle: "Download completato",
    notifBody_ok: "Fatto!",
    notifBody_err: "Errore: ",
  },
  en: {
    paste: "Paste the link",
    autoDl: "Download now",
    dlLabel: "Download",
    qualityLabel: "Quality",
    formatLabel: "Format",
    saveLabel: "Save to",
    codecLabel: "Codec",
    fpsLabel: "FPS",
    modeImages: "Images",
    imgFmtLabel: "Images",
    imgContLabel: "Container",
    imgFmtT: "Image format (Images mode)",
    imgContT: "How to save carousels",
    retry: "Retry",
    speedRow: "Download speed limit",
    retriesRow: "Automatic retries on error",
    trayRow: "Keep in system tray on close",
    cookiesExtracting: "Extracting cookies...",
    cookiesOk: "Cookies extracted: ",
    vrRow: "VR/360 video: force mp4 and keep spherical metadata",
    subLangsRow: "Subtitle languages (e.g. it,en; empty = all)",
    audioFmtRow: "Audio format",
    audioQualRow: "Quality",
    updRow: "Check for updates at startup (works if the GitHub repo is public)",
    btnUpdate: "Check for updates",
    updUpToDate: "You are up to date (v",
    updFound: "Update available: v",
    updNone: "No update found (private repo or offline)",
    accHint: "Create throwaway mailboxes (mail.tm) to register in the integrated browser. Mail and verification links arrive here.",
    tempPh: "note (e.g. pinterest - rock channel)",
    tempCreate: "Create email",
    tempCreating: "Creating temporary mailbox...",
    tempCreated: "Mailbox created: ",
    tempCopy: "Copy address",
    tempRefresh: "Refresh inbox",
    tempEmpty: "No account yet: create one above.",
    tempInboxSel: "Select an account first (click \"inbox\").",
    tempInboxOk: "Messages: ",
    noMsgs: "(empty mailbox)",
    tempLoading: "Refreshing inbox...",
    tempDelete: "delete",
    tempInboxB: "inbox",
    copied: "Copied",
    modeVideo: "Video",
    modeAudio: "Audio",
    modeSubs: "Subtitles",
    modeTrack: "Audio tracks",
    qBest: "Best quality",
    saveCustom: "Browse...",
    dlNow: "Download now",
    importLinks: "Import links",
    exportLinks: "Export links",
    clear: "Clear",
    linksPh: "Paste links here (one or more, one per line) and press \"Download now\"...",
    pasteHint: "Links pasted: press \"Download now\" to start the download.",
    pasteAuto: "Links added to the queue: download started.",
    addrPh: "Search or paste a url...",
    quickPh: "Paste links here (one or more, one per line) and press Enter...",
    quickAdd: "Download",
    search: "Search",
    homeT: "Home",
    backT: "Back",
    fwdT: "Forward",
    closeT: "Close browser",
    gearT: "Settings",
    statusReady: "Ready.",
    statusActive: "Downloading: ",
    statusActiveSuffix: " active",
    remain: "left ",
    pause: "Pause",
    cancel: "Cancel",
    resume: "Resume",
    remove: "Remove",
    openFolder: "Open folder",
    srvT: "Site to search on (YouTube, SoundCloud...) — then type and press Search",
    s_attivo: "active",
    s_attesa: "waiting",
    s_pausa: "paused",
    s_fatto: "done",
    s_errore: "error",
    s_annullato: "cancelled",
    tabGenerale: "General",
    tabAvanzati: "Advanced",
    tabNotifica: "Notifications",
    tabAutorizzazione: "Authorization",
    tabSottoscrizioni: "Subscriptions",
    langLabel: "Language",
    adblockRow: "Block ads in the browser (AegisBlock)",
    adblockHint: "AdBlock updated: reopen the browser to apply it.",
    engineRow: "Custom yt-dlp engine (path, empty = auto)",
    withSystem: "Start with the system",
    autoPaste: "Download pasted links automatically",
    confirmExitRow: "Confirm exit when downloads are active",
    concurrent: "Simultaneous downloads: ",
    hintConc: "High values are faster but may cause temporary service limitations.",
    preventSleep: "Prevent sleep while downloading",
    subdirs: "Subfolders for playlists and channels",
    numberFiles: "Number files in playlists",
    skipDup: "Skip already downloaded duplicates",
    m3u: "Generate .m3u files for playlists",
    embedSubs: "Embed subtitles in the video when possible",
    tags: "Look up audio tags from the title",
    notifyRow: "Show a notification when the download finishes",
    hintNotify: "Notifications use the Windows ones: no data leaves your PC.",
    hintCookies: "For private or age-restricted videos import a cookies.txt (Netscape) file exported from your browser with an extension like \"Get cookies.txt\".",
    cookiesBtn: "Choose cookies.txt",
    cookiesPh: "no file selected",
    hintSubs: "Channels or playlists checked every cycle: new videos are downloaded automatically (only content never downloaded before).",
    subPh: "channel or playlist url",
    subAdd: "Add",
    pollLabel: "Check frequency: ",
    pollSuffix: " min",
    done: "Done",
    exitTitle: "Download in progress",
    exitMsg: "Closing the app now stops active downloads. Continue?",
    exitCancel: "Cancel",
    exitConfirm: "Close anyway",
    clipboardErr: "Authorize clipboard access and try again.",
    importedPrefix: "Imported ",
    importedSuffix: " links.",
    notifTitle: "Download completed",
    notifBody_ok: "Done!",
    notifBody_err: "Error: ",
  },
};

function tr(key) {
  return (I18N[LANG] && I18N[LANG][key]) || I18N.it[key] || key;
}

function qs(sel) {
  return document.querySelector(sel);
}

function setOption(id, value, key) {
  const sel = $(id);
  if (!sel) return;
  const opt = sel.querySelector('option[value="' + value + '"]');
  if (opt) opt.textContent = tr(key);
}

function rowText(inputId, key) {
  const el = $(inputId);
  if (!el) return;
  const row = el.closest(".row");
  const span = row && row.querySelector("span");
  if (span) span.textContent = tr(key);
}

function labelText(inputId, key, suffix) {
  const el = $(inputId);
  if (!el) return;
  const lab = el.closest("label");
  if (lab && lab.firstChild && lab.firstChild.nodeType === 3) {
    lab.firstChild.nodeValue = tr(key) + (suffix || "");
  }
}

function hintText(tabId, key) {
  const tab = $("tab-" + tabId);
  if (tab) {
    tab.querySelectorAll(".hint").forEach(function (h) {
      h.textContent = tr(key);
    });
  }
}

function applyI18n() {
  try {
    const lang = (settings && settings.language) || "it";
    if (I18N[lang]) LANG = lang;
    document.documentElement.lang = LANG;

  $("pasteBtn").textContent = tr("paste");
  $("tbSub").textContent = tr("autoDl");
  $("tbLbDl").textContent = tr("dlLabel");
  $("tbLbQ").textContent = tr("qualityLabel");
  $("tbLbFmt").textContent = tr("formatLabel");
  $("tbLbCd").textContent = tr("codecLabel");
  $("tbLbFps").textContent = tr("fpsLabel");
  $("tbLbImg").textContent = tr("imgFmtLabel");
  $("tbLbIc").textContent = tr("imgContLabel");
  $("imgFmtSel").title = tr("imgFmtT");
  $("imgContSel").title = tr("imgContT");
  $("tbLbSave").textContent = tr("saveLabel");
  setOption("modeSel", "video", "modeVideo");
  setOption("modeSel", "audio", "modeAudio");
  setOption("modeSel", "subs", "modeSubs");
  setOption("modeSel", "audio_track", "modeTrack");
  setOption("modeSel", "images", "modeImages");
  setOption("qualitySel", "best", "qBest");
  setOption("saveSel", "custom", "saveCustom");
  $("links").placeholder = tr("linksPh");
  $("addr").placeholder = tr("addrPh");
  $("quickLinks").placeholder = tr("quickPh");
  $("quickAdd").textContent = tr("quickAdd");
  $("bGo").textContent = tr("search");
  $("bHome").title = tr("homeT");
  $("bBack").title = tr("backT");
  $("bFwd").title = tr("fwdT");
  $("bClose").title = tr("closeT");
  $("srvSel").title = tr("srvT");
  $("gearBtn").title = tr("gearT");
  $("downloadBtn").textContent = tr("dlNow");
  $("importBtn").textContent = tr("importLinks");
  $("exportBtn").textContent = tr("exportLinks");
  $("clearBtn").textContent = tr("clear");

  document.querySelectorAll(".settings-nav button").forEach(function (b) {
    const k = "tab" + b.dataset.tab.charAt(0).toUpperCase() + b.dataset.tab.slice(1);
    b.textContent = tr(k);
    const tab = $("tab-" + b.dataset.tab);
    if (tab) {
      const h = tab.querySelector("h2");
      if (h) h.textContent = tr(k);
    }
  });
  labelText("setLang", "langLabel");
  if ($("adblockLabel")) $("adblockLabel").textContent = tr("adblockRow");
  rowText("setEngine", "engineRow");
  rowText("setAutoStart", "withSystem");
  rowText("setAutoplay", "autoPaste");
  rowText("setConfirmExit", "confirmExitRow");
  labelText("setConc", "concurrent");
  hintText("avanzati", "hintConc");
  rowText("setPreventSleep", "preventSleep");
  rowText("setSubdirs", "subdirs");
  rowText("setNumber", "numberFiles");
  rowText("setSkipDup", "skipDup");
  rowText("setM3u", "m3u");
  rowText("setEmbedSubs", "embedSubs");
  rowText("setTags", "tags");
  rowText("setNotify", "notifyRow");
  rowText("setSpeed", "speedRow");
  rowText("setRetries", "retriesRow");
  rowText("setTray", "trayRow");
  rowText("setVr360", "vrRow");
  rowText("setSubLangs", "subLangsRow");
  rowText("setCheckUpdates", "updRow");
  $("btnUpdate").textContent = tr("btnUpdate");
  hintText("account", "accHint");
  $("tempLabel").placeholder = tr("tempPh");
  $("tempCreate").textContent = tr("tempCreate");
  $("tempCopy").textContent = tr("tempCopy");
  $("tempRefresh").textContent = tr("tempRefresh");
  hintText("notifica", "hintNotify");
  hintText("autorizzazione", "hintCookies");
  $("cookiesBtn").textContent = tr("cookiesBtn");
  $("setCookies").placeholder = tr("cookiesPh");
  hintText("sottoscrizioni", "hintSubs");
  $("subInput").placeholder = tr("subPh");
  $("subAdd").textContent = tr("subAdd");
  labelText("setPoll", "pollLabel");
  const pollLab = $("setPoll").closest("label");
  if (pollLab && pollLab.lastChild && pollLab.lastChild.nodeType === 3) {
    pollLab.lastChild.nodeValue = tr("pollSuffix");
  }
  $("settingsClose").textContent = tr("done");
  $("exitTitle").textContent = tr("exitTitle");
  $("exitMsg").textContent = tr("exitMsg");
  $("exitCancel").textContent = tr("exitCancel");
  $("exitConfirm").textContent = tr("exitConfirm");

  if (!$("statusText").textContent.startsWith(tr("statusActive"))) {
    setStatus("");
  }
  } catch (e) {
    // mai bloccare l'avvio della UI per un problema di traduzione
    console.error("i18n:", e);
  }
}

function openFolder(file) {
  const i = Math.max(file.lastIndexOf("\\"), file.lastIndexOf("/"));
  if (i > 0) {
    const dir = file.slice(0, i);
    invoke("open_folder", { path: dir });
  }
}

function setStatus(msg) {
  const bar = document.getElementById("statusBar");
  const el = document.getElementById("statusText");
  if (!bar || !el) return;
  el.textContent = msg || "";
  bar.classList.toggle("show", !!msg);
}

// ---------- coda ----------
function renderTasks() {
  const list = $("taskList");
  list.innerHTML = "";
  const active = tasks.filter((t) => t.status === "attivo").length;
  const badge = $("badge");
  badge.hidden = active === 0;
  badge.textContent = active;
  setStatus(active
    ? tr("statusActive") + active + tr("statusActiveSuffix")
    : "");

  for (const t of tasks) {
    const el = document.createElement("div");
    el.className = "task";
    const url = t.url.length > 70 ? t.url.slice(0, 70) + "..." : t.url;
    const meta = [];
    if (t.status === "attivo") {
      if (t.speed) meta.push(t.speed);
      if (t.eta) meta.push(tr("remain") + t.eta);
      meta.push(Math.round(t.progress) + "%");
    }
    el.innerHTML =
      '<div class="t-head">' +
      '<span class="chip ' + t.status + '">' + esc(tr("s_" + t.status) || t.status) + "</span>" +
      '<span class="t-title">' + esc(t.title) + "</span>" +
      '<div class="t-actions"></div></div>' +
      '<div class="t-url" title="' + esc(t.url) + '">' + esc(url) + "</div>" +
      '<div class="bar ' + (t.status === "fatto" ? "done" : t.status === "errore" ? "err" : "") + '">' +
      '<div style="width:' + t.progress + '%"></div></div>' +
      (meta.length ? '<div class="t-meta">' + meta.map(esc).join(" · ") + "</div>" : "") +
      (t.status === "errore" && t.message
        ? '<div class="t-msg">' + esc(t.message) + "</div>"
        : "");
    const act = el.querySelector(".t-actions");
    if (t.status === "attivo") {
      act.appendChild(btn(tr("pause"), () => invoke("task_control", { id: t.id, action: "pausa" })));
      act.appendChild(btn(tr("cancel"), () => invoke("task_control", { id: t.id, action: "annulla" })));
    } else if (t.status === "pausa") {
      act.appendChild(btn(tr("resume"), () => invoke("task_control", { id: t.id, action: "riprendi" })));
      act.appendChild(btn(tr("remove"), () => invoke("task_control", { id: t.id, action: "rimuovi" })));
    } else if (t.status === "fatto" && t.file) {
      act.appendChild(btn(tr("openFolder"), () => openFolder(t.file)));
      act.appendChild(btn(tr("remove"), () => invoke("task_control", { id: t.id, action: "rimuovi" })));
    } else {
      if (t.status === "errore" || t.status === "annullato") {
        act.appendChild(btn(tr("retry"), () => invoke("add_urls", { urls: [t.url] })));
      }
      act.appendChild(btn(tr("remove"), () => invoke("task_control", { id: t.id, action: "rimuovi" })));
    }
    list.appendChild(el);
  }
}

const renderTasksSoon = debounce(renderTasks, 150);

function esc(s) {
  return String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  }[c]));
}

function debounce(fn, ms) {
  let t = null;
  return function () {
    const args = arguments;
    clearTimeout(t);
    t = setTimeout(() => fn.apply(null, args), ms);
  };
}

function btn(label, fn) {
  const b = document.createElement("button");
  b.textContent = label;
  b.onclick = fn;
  return b;
}

// ---------- toolbar ----------
function startFromLinks() {
  const urls = $("links").value.split(/\r?\n/).map((u) => u.trim()).filter(Boolean);
  if (!urls.length) return;
  invoke("add_urls", { urls: urls });
  $("links").value = "";
}

function computeSaveDir() {
  const v = $("saveSel").value;
  if (v === "custom" && customDir) return customDir;
  if (v === "downloads") return "Downloads";
  if (v === "documents") return "Documents";
  return ""; // vuoto = cartella Videos di default
}

// patch = solo i campi toccati qui: il backend non riceve l'oggetto
// impostazioni intero, quindi un campo che la UI non gestisce (cookies_file,
// sottoscrizioni, ...) non puo' essere sovrascritto con un valore vecchio
function saveUiSettings() {
  const patch = {
    download_mode: $("modeSel").value,
    quality: $("qualitySel").value,
    container: $("formatSel").value,
    codec: $("codecSel").value,
    framerate: $("fpsSel").value,
    img_format: $("imgFmtSel").value,
    img_container: $("imgContSel").value,
    autoplay: $("autoplay").checked,
    save_dir: computeSaveDir(),
  };
  return updateSettings(patch);
}

// chiama update_settings e adotta SEMPRE la risposta del backend come stato
async function updateSettings(patch) {
  try {
    settings = await invoke("update_settings", { patch: patch });
  } catch (e) {
    setStatus(String(e));
  }
  return settings;
}

$("downloadBtn").onclick = startFromLinks;
$("clearBtn").onclick = function () { $("links").value = ""; };

$("pasteBtn").onclick = async function () {
  try {
    const text = await navigator.clipboard.readText();
    const urls = text.split(/\r?\n/).map((u) => u.trim()).filter(function (u) {
      return u && u.indexOf(".") > 0;
    });
    if (!urls.length) return;
    if (settings.autoplay) {
      await invoke("add_urls", { urls: urls });
      setStatus(tr("pasteAuto"));
    } else {
      $("links").value = ($("links").value ? $("links").value.trimEnd() + "\n" : "") + urls.join("\n");
      setStatus(tr("pasteHint"));
    }
  } catch (e) {
    setStatus(tr("clipboardErr"));
  }
};

$("modeSel").onchange = saveUiSettings;
$("qualitySel").onchange = saveUiSettings;
$("formatSel").onchange = saveUiSettings;
$("codecSel").onchange = saveUiSettings;
$("fpsSel").onchange = saveUiSettings;
$("imgFmtSel").onchange = saveUiSettings;
$("imgContSel").onchange = saveUiSettings;
$("autoplay").onchange = saveUiSettings;

$("saveSel").onchange = async function () {
  const v = $("saveSel").value;
  if (v === "custom") {
    const dir = await invoke("pick_folder");
    if (dir) customDir = dir;
    $("saveSel").selectedIndex = 0;
  }
  saveUiSettings();
};

// ---------- browser ----------
// aggiunto/rimosso subito anche lato UI (l'evento backend arriva dopo e riallinea)
function markBrowser(openNow) {
  document.body.classList.toggle("browser-open", openNow);
  document.documentElement.style.setProperty(
    "--browser-h",
    (openNow ? 420 : 0) + "px"
  );
}
function openBrowserAt(url) {
  markBrowser(true);
  invoke("browser_open", { url: url });
}
function closeBrowserUi() {
  markBrowser(false);
  invoke("browser_toggle", { open: false });
}
// Esc nell'interfaccia principale: se il browser e' aperto, chiude il browser
document.addEventListener("keydown", function (e) {
  if (e.key === "Escape" && document.body.classList.contains("browser-open")) {
    closeBrowserUi();
  }
});
function addQuick() {
  const v = $("quickLinks").value;
  const urls = v.split(/\s+/).map(function (u) { return u.trim(); }).filter(Boolean);
  if (!urls.length) return;
  invoke("add_urls", { urls: urls });
  $("quickLinks").value = "";
  const b = $("quickAdd");
  const old = b.textContent;
  b.textContent = "\u2713";
  setTimeout(function () { b.textContent = old; }, 1200);
}
$("bGo").onclick = function () {
  const q = $("addr").value.trim();
  if (!q) return;
  markBrowser(true);
  invoke("browser_search", { service: $("srvSel").value, query: q });
};
$("addr").addEventListener("keydown", function (e) {
  if (e.key === "Enter") $("bGo").onclick();
});
$("bHome").onclick = function () { markBrowser(true); invoke("browser_home"); };
$("bBack").onclick = function () { invoke("browser_back"); };
$("bFwd").onclick = function () { invoke("browser_forward"); };
$("bClose").onclick = closeBrowserUi;
$("quickAdd").onclick = addQuick;
$("quickLinks").addEventListener("keydown", function (e) {
  if (e.key === "Enter") addQuick();
});

// ---------- impostazioni ----------
function fillSettings(s) {
  $("setLang").value = s.language || "it";
  $("setEngine").value = s.custom_engine || "";
  $("setAutoStart").checked = s.start_with_system;
  $("setAutoplay").checked = s.autoplay;
  $("setConfirmExit").checked = s.confirm_exit;
  $("setConc").value = s.max_concurrent;
  $("concVal").textContent = s.max_concurrent;
  $("setPreventSleep").checked = s.prevent_sleep;
  $("setSubdirs").checked = s.playlist_subdirs;
  $("setNumber").checked = s.number_files;
  $("setSkipDup").checked = s.skip_duplicates;
  $("setM3u").checked = s.make_m3u;
  $("setEmbedSubs").checked = s.embed_subs;
  $("setTags").checked = s.search_audio_tags;
  $("setNotify").checked = s.notify_on_complete;
  $("setAdblock").checked = s.adblock !== false;
  $("setSpeed").value = s.speed_limit || "";
  $("setRetries").value = s.retries || 10;
  $("setTray").checked = !!s.close_to_tray;
  $("setVr360").checked = !!s.svg360;
  $("setSubLangs").value = s.sub_langs || "";
  $("setAudioFmt").value = s.audio_fmt || "mp3";
  $("setAudioQual").value = s.audio_quality || "0";
  $("setCheckUpdates").checked = s.check_updates !== false;
  $("setCookies").value = s.cookies_file || "";
  $("setPoll").value = s.poll_minutes;
  $("pollVal").textContent = s.poll_minutes;
  // "Salva in" e cartella personalizzata risincronizzati con le impostazioni
  // salvate: altrimenti il primo salvataggio cancella la cartella scelta
  // prima del riavvio
  customDir = s.save_dir && !["Downloads", "Documents", "Videos"].includes(s.save_dir)
    ? s.save_dir
    : "";
  $("saveSel").value = customDir
    ? "custom"
    : ({ "Downloads": "downloads", "Documents": "documents" }[s.save_dir] || "videos");
  // contenitore risincronizzato: cambiare la qualita' non deve resettarlo
  $("formatSel").value = s.container || "auto";
  renderSubs(s.subscriptions || []);
}

function renderSubs(subs) {
  const ul = $("subList");
  ul.innerHTML = "";
  subs.forEach(function (u, i) {
    const li = document.createElement("li");
    const span = document.createElement("span");
    span.textContent = u;
    li.appendChild(span);
    li.appendChild(btn(tr("remove"), async function () {
      const next = subs.slice();
      next.splice(i, 1);
      await updateSettings({ subscriptions: next });
      fillSettings(settings);
    }));
    ul.appendChild(li);
  });
}

async function saveAllSettings() {
  const adblockBefore = settings.adblock !== false;
  const adblockAfter = $("setAdblock").checked;
  // patch: solo i campi gestiti dalle impostazioni. cookies_file NON viene
  // inviato: lo scrive il backend quando i cookie vengono estratti/scelti.
  const patch = {
    language: $("setLang").value,
    custom_engine: $("setEngine").value.trim(),
    start_with_system: $("setAutoStart").checked,
    autoplay: $("setAutoplay").checked,
    confirm_exit: $("setConfirmExit").checked,
    max_concurrent: parseInt($("setConc").value, 10) || 2,
    prevent_sleep: $("setPreventSleep").checked,
    playlist_subdirs: $("setSubdirs").checked,
    number_files: $("setNumber").checked,
    skip_duplicates: $("setSkipDup").checked,
    make_m3u: $("setM3u").checked,
    embed_subs: $("setEmbedSubs").checked,
    search_audio_tags: $("setTags").checked,
    notify_on_complete: $("setNotify").checked,
    speed_limit: $("setSpeed").value,
    retries: parseInt($("setRetries").value, 10) || 10,
    close_to_tray: $("setTray").checked,
    svg360: $("setVr360").checked,
    sub_langs: $("setSubLangs").value.trim(),
    audio_fmt: $("setAudioFmt").value,
    audio_quality: $("setAudioQual").value,
    check_updates: $("setCheckUpdates").checked,
    poll_minutes: parseInt($("setPoll").value, 10) || 30,
    save_dir: computeSaveDir(),
    container: $("formatSel").value,
  };
  await updateSettings(patch);
  // l'adblock viene iniettato alla creazione della webview del browser:
  // se e' cambiato, chiudi il browser cosi' al prossimo utilizzo riparte
  // con l'impostazione aggiornata
  if (adblockBefore !== adblockAfter) {
    if (document.body.classList.contains("browser-open")) {
      markBrowser(false);
      invoke("browser_toggle", { open: false });
      setStatus(tr("adblockHint"));
    }
  }
  $("modeSel").value = settings.download_mode;
  $("qualitySel").value = settings.quality;
  $("formatSel").value = settings.container || "auto";
  $("autoplay").checked = settings.autoplay;
  $("imgFmtSel").value = settings.img_format || "";
  $("imgContSel").value = settings.img_container || "folder";
  applyI18n();
}

["setLang","setEngine","setAutoStart","setAutoplay","setConfirmExit",
 "setPreventSleep","setSubdirs","setNumber","setSkipDup","setM3u",
 "setEmbedSubs","setTags","setNotify","setAdblock","setSpeed","setRetries",
 "setTray","setVr360","setSubLangs","setCheckUpdates"].forEach(function (id) {
  $(id).onchange = saveAllSettings;
});
$("setConc").oninput = function () { $("concVal").textContent = $("setConc").value; };
$("setConc").onchange = saveAllSettings;
$("setPoll").oninput = function () { $("pollVal").textContent = $("setPoll").value; };
$("setPoll").onchange = saveAllSettings;

$("gearBtn").onclick = function () { $("settingsModal").hidden = false; };
$("settingsClose").onclick = function () { $("settingsModal").hidden = true; };

Array.prototype.forEach.call(
  document.querySelectorAll(".settings-nav button"),
  function (b) {
    b.onclick = function () {
      Array.prototype.forEach.call(
        document.querySelectorAll(".settings-nav button"),
        function (x) { x.classList.remove("active"); }
      );
      Array.prototype.forEach.call(
        document.querySelectorAll(".tab"),
        function (x) { x.classList.remove("active"); }
      );
      b.classList.add("active");
      $("tab-" + b.dataset.tab).classList.add("active");
    };
  }
);

$("cookiesBtn").onclick = async function () {
  const f = await invoke("pick_file");
  if (f) {
    // solo il campo interessato: la patch non tocca il resto
    await updateSettings({ cookies_file: f });
    $("setCookies").value = settings.cookies_file || f;
  }
};

$("btnCookiesExtract").onclick = async function () {
  setStatus(tr("cookiesExtracting"));
  try {
    const path = await invoke("export_browser_cookies");
    // il backend ha gia' salvato cookies_file: lo adottiamo, senza
    // rimandare le impostazioni vecchie sopra la sua scrittura
    settings = await invoke("get_settings");
    $("setCookies").value = settings.cookies_file || path;
    setStatus(tr("cookiesOk") + path);
  } catch (e) {
    setStatus(String(e));
  }
};

$("btnCookiesSite").onclick = async function () {
  setStatus(tr("cookiesExtracting"));
  try {
    const path = await invoke("export_browser_cookies_current");
    settings = await invoke("get_settings");
    $("setCookies").value = settings.cookies_file || path;
    setStatus(tr("cookiesOk") + path);
  } catch (e) {
    setStatus(String(e));
  }
};

$("subAdd").onclick = async function () {
  const u = $("subInput").value.trim();
  if (!u) return;
  const next = (settings.subscriptions || []).slice();
  if (!next.some(function (x) { return x === u; })) {
    next.push(u);
  }
  $("subInput").value = "";
  await updateSettings({ subscriptions: next });
  fillSettings(settings);
};

// ---------- import / export ----------
$("importBtn").onclick = async function () {
  const urls = await invoke("import_links");
  if (urls && urls.length) {
    $("links").value =
      ($("links").value ? $("links").value.trimEnd() + "\n" : "") + urls.join("\n");
    setStatus(tr("importedPrefix") + urls.length + tr("importedSuffix"));
  }
};
$("exportBtn").onclick = function () {
  const all = $("links").value.split(/\r?\n/).map(function (u) { return u.trim(); })
    .filter(Boolean);
  if (!all.length) return;
  invoke("export_links", { links: all });
};

// ---------- account temporanei + aggiornamenti ----------
let curTemp = "";

function renderTemps() {
  const list = $("tempList");
  list.innerHTML = "";
  const accs = (settings && settings.temp_accounts) || [];
  if (!accs.length) {
    const li = document.createElement("li");
    li.textContent = tr("tempEmpty");
    list.appendChild(li);
  }
  accs.forEach(function (a) {
    const li = document.createElement("li");
    const sp = document.createElement("span");
    sp.textContent = (a.label ? a.label + "  \u2014  " : "") + a.address;
    li.appendChild(sp);
    li.appendChild(btn(tr("tempInboxB"), async function () {
      curTemp = a.address;
      await loadInbox();
    }));
    li.appendChild(btn(tr("tempCopy"), function () {
      navigator.clipboard.writeText(a.address);
      setStatus(tr("copied"));
    }));
    li.appendChild(btn(tr("tempDelete"), async function () {
      await invoke("temp_remove", { address: a.address });
      if (curTemp === a.address) curTemp = "";
      settings = await invoke("get_settings");
      renderTemps();
    }));
    list.appendChild(li);
  });
}

function renderLinks(text) {
  const box = $("tempLinks");
  box.innerHTML = "";
  const re = /https?:\/\/[^\s<>"']+/g;
  const found = text.match(re) || [];
  found.forEach(function (u) {
    const b = btn(u.length > 60 ? u.slice(0, 60) + "..." : u, function () {
      navigator.clipboard.writeText(u);
      setStatus(tr("copied"));
    });
    box.appendChild(b);
  });
}

async function loadInbox() {
  if (!curTemp) { setStatus(tr("tempInboxSel")); return; }
  setStatus(tr("tempLoading"));
  try {
    const msgs = await invoke("temp_refresh", { address: curTemp });
    $("tempMsg").textContent = "";
    $("tempLinks").innerHTML = "";
    const list = $("tempInbox");
    list.innerHTML = "";
    if (!msgs.length) {
      const li = document.createElement("li");
      li.textContent = tr("noMsgs");
      list.appendChild(li);
    }
    msgs.forEach(function (m) {
      const li = document.createElement("li");
      li.textContent = (m.seen ? "" : "\u25CF ") + m.subject + "  \u2014  " + m.from;
      li.onclick = async function () {
        try {
          const b = await invoke("temp_read", { address: curTemp, id: m.id });
          const body = b.text || String(b.html || "").replace(/<[^>]+>/g, " ");
          $("tempMsg").textContent = body.trim();
          renderLinks(body);
        } catch (e) { setStatus(String(e)); }
      };
      list.appendChild(li);
    });
    setStatus(tr("tempInboxOk") + msgs.length);
  } catch (e) {
    setStatus(String(e));
  }
}

$("tempCreate").onclick = async function () {
  setStatus(tr("tempCreating"));
  try {
    await invoke("temp_create", { label: $("tempLabel").value.trim() });
    $("tempLabel").value = "";
    settings = await invoke("get_settings");
    renderTemps();
    setStatus(tr("tempCreated"));
  } catch (e) {
    setStatus(String(e));
  }
};
$("tempRefresh").onclick = loadInbox;
$("tempCopy").onclick = function () {
  if (!curTemp) { setStatus(tr("tempInboxSel")); return; }
  navigator.clipboard.writeText(curTemp);
  setStatus(tr("copied"));
};

async function doUpdateCheck(manual) {
  try {
    const info = await invoke("check_updates");
    if (info && info.latest) {
      const lat = String(info.latest).replace(/^v/, "");
      if (lat !== info.current) {
        setStatus(tr("updFound") + lat + " \u2014 attuale v" + info.current);
      } else if (manual) {
        setStatus(tr("updUpToDate") + info.current + ")");
      }
    } else if (manual) {
      setStatus(tr("updNone"));
    }
  } catch (e) {
    if (manual) setStatus(String(e));
  }
}
$("btnUpdate").onclick = function () { doUpdateCheck(true); };

// ---------- avvio ----------
async function init() {
  await listen(EVT_TASKS, function (e) {
    tasks = (e.payload && e.payload.tasks) || [];
    renderTasksSoon();
  });

  await listen("ui://layout", function (e) {
    const p = e.payload;
    if (typeof p.browserOpen === "boolean") {
      document.body.classList.toggle("browser-open", p.browserOpen);
      document.documentElement.style.setProperty(
        "--browser-h",
        (p.browserOpen ? p.browserHeight : 0) + "px"
      );
    }
  });

  await listen("ui://confirm-exit", function () {
    $("exitModal").hidden = false;
  });
  $("exitCancel").onclick = function () { $("exitModal").hidden = true; };
  $("exitConfirm").onclick = function () { invoke("app_exit"); };

  // la frascia browser e' sempre visibile; la sua webview si apre a richiesta
  document.body.classList.add("browser-strip-visible");

  settings = await invoke("get_settings");
  fillSettings(settings);
  applyI18n();
  $("modeSel").value = settings.download_mode;
  $("qualitySel").value = settings.quality;
  $("autoplay").checked = settings.autoplay;
  $("codecSel").value = settings.codec || "";
  $("fpsSel").value = settings.framerate || "";
  $("imgFmtSel").value = settings.img_format || "";
  $("imgContSel").value = settings.img_container || "folder";
  renderTemps();
  if (settings.check_updates !== false) doUpdateCheck(false);

  services = await invoke("list_services");
  const icons = $("srvIcons");
  const sel = $("srvSel");
  sel.innerHTML = "";
  icons.innerHTML = "";
  services.forEach(function (s) {
    const chip = document.createElement("span");
    chip.className = "srv";
    chip.innerHTML = '<span class="dot" style="background:' + s.color + '"></span>' + s.name;
    chip.onclick = function () {
      currentService = s.name;
      openBrowserAt(s.home);
    };
    icons.appendChild(chip);

    const opt = document.createElement("option");
    opt.value = s.name;
    opt.textContent = s.name;
    sel.appendChild(opt);
  });
  sel.value = "YouTube";

  const summary = await invoke("get_tasks");
  tasks = summary.tasks || [];
  renderTasks();
}

init();
