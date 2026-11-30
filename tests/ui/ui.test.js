// Test dell'interfaccia: ogni test descrive il comportamento CORRETTO.
// Un test che fallisce = bug confermato sul codice attuale di app/src.
"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { boot, tick, task } = require("./harness");

test("U01 [ALTO] i cookie estratti dal browser restano salvati", async () => {
  const app = await boot();
  app.$("btnCookiesExtract").click();
  await tick(60);
  assert.match(
    app.backend.settings.cookies_file,
    /cookies\.txt$/,
    "saveAllSettings() rimanda le impostazioni vecchie e sovrascrive cookies_file appena scritto dal backend"
  );
  app.close();
});

test("U02 [ALTO] anche il cookies.txt scelto a mano resta salvato", async () => {
  const app = await boot();
  app.$("cookiesBtn").click();
  await tick(40);
  assert.equal(app.backend.settings.cookies_file, "C:\\cookies\\yt.txt");
  app.close();
});

test("U03 [ALTO] la cartella personalizzata sopravvive al riavvio", async () => {
  // sessione precedente: l'utente aveva scelto D:\Video\Progetti
  const app = await boot({ settings: { save_dir: "D:\\Video\\Progetti" } });
  // oggi cambia solo un'opzione qualsiasi nelle impostazioni
  app.change("setNotify", false);
  await tick(30);
  assert.equal(
    app.backend.settings.save_dir,
    "D:\\Video\\Progetti",
    "computeSaveDir() riparte da 'Videos' e cancella la cartella scelta"
  );
  app.close();
});

test("U04 [MEDIO] il menu 'Salva in' mostra la cartella salvata", async () => {
  const app = await boot({ settings: { save_dir: "Downloads" } });
  assert.equal(app.$("saveSel").value, "downloads");
  app.close();
});

test("U05 [MEDIO] il contenitore scelto (mkv) viene mostrato e non resettato", async () => {
  const app = await boot({ settings: { container: "mkv" } });
  assert.equal(app.$("formatSel").value, "mkv", "formatSel non inizializzato all'avvio");
  app.change("qualitySel", "720");
  await tick(20);
  assert.equal(app.backend.settings.container, "mkv", "cambiare la qualita' resetta il formato");
  app.close();
});

test("U06 [MEDIO] ogni suggerimento nelle impostazioni mantiene il suo testo", async () => {
  const app = await boot();
  for (const tab of ["autorizzazione", "notifica"]) {
    const hints = [...app.doc.querySelectorAll("#tab-" + tab + " .hint")].map((h) => h.textContent);
    const unique = new Set(hints);
    assert.equal(
      unique.size,
      hints.length,
      "tab " + tab + ": applyI18n() scrive lo stesso testo su tutti i .hint -> istruzioni perse"
    );
  }
  app.close();
});

test("U07 [ALTO] la coda si aggiorna anche durante un flusso continuo di eventi", async () => {
  const app = await boot();
  let p = 0;
  const timer = setInterval(() => {
    p += 2;
    app.emit("dl://tasks", { tasks: [task({ progress: p })], active: 1 });
  }, 100); // yt-dlp --newline emette righe anche piu' spesso
  await tick(1500);
  const shown = app.$("taskList").children.length;
  clearInterval(timer);
  assert.ok(
    shown > 0,
    "debounce(150ms) con eventi ogni 100ms: renderTasks() non parte mai, la coda resta vuota/ferma"
  );
  app.close();
});

test("U08 [MEDIO] i pulsanti della riga non vengono ricreati a ogni aggiornamento", async () => {
  const app = await boot();
  app.emit("dl://tasks", { tasks: [task({ progress: 10 })], active: 1 });
  await tick(200);
  const before = app.$("taskList").querySelector(".t-actions button");
  app.emit("dl://tasks", { tasks: [task({ progress: 11 })], active: 1 });
  await tick(200);
  const after = app.$("taskList").querySelector(".t-actions button");
  assert.ok(before && after);
  assert.equal(
    before,
    after,
    "innerHTML='' ricrea tutto: un click iniziato su 'Pausa' durante un aggiornamento va perso"
  );
  app.close();
});

test("U09 [MEDIO] nessun falso 'aggiornamento disponibile' verso una versione piu' vecchia", async () => {
  const app = await boot({ latest: "v0.3.3", version: "0.3.4" });
  await tick(30);
  const shown = app.statusLog.find((t) => /Aggiornamento disponibile/.test(t));
  assert.equal(shown, undefined, "confronto con !== invece che semver: mostrato \"" + shown + "\"");
  app.close();
});

test("U15 [MEDIO] un messaggio di stato resta visibile per qualche secondo", async () => {
  const app = await boot();
  app.$("btnCookiesExtract").click();
  await tick(40);
  assert.match(app.$("statusText").textContent, /Cookie estratti/);
  // arriva un normale aggiornamento della coda (nessun download attivo)
  app.emit("dl://tasks", { tasks: [task({ status: "fatto", progress: 100 })], active: 0 });
  await tick(300);
  assert.match(
    app.$("statusText").textContent,
    /Cookie estratti/,
    "renderTasks() chiama setStatus('') e cancella subito ogni conferma o errore"
  );
  app.close();
});

test("U10 [BASSO] in inglese i pulsanti delle sottoscrizioni sono tradotti", async () => {
  const app = await boot({ settings: { language: "en", subscriptions: ["https://www.youtube.com/@canale"] } });
  const b = app.$("subList").querySelector("button");
  assert.equal(b.textContent, "Remove");
  app.close();
});

test("U11 [MEDIO] ESC chiude la finestra Impostazioni", async () => {
  const app = await boot();
  app.$("gearBtn").click();
  assert.equal(app.$("settingsModal").hidden, false);
  app.doc.dispatchEvent(new app.window.KeyboardEvent("keydown", { key: "Escape" }));
  assert.equal(app.$("settingsModal").hidden, true, "nessuna scorciatoia da tastiera per chiudere");
  app.close();
});

test("U12 [OK atteso] titoli malevoli vengono mostrati come testo (niente XSS)", async () => {
  const app = await boot();
  app.emit("dl://tasks", {
    tasks: [task({ title: '<img src=x onerror="window.__pwn=1">', status: "errore", message: "<b>x</b>" })],
    active: 0,
  });
  await tick(300);
  assert.equal(app.$("taskList").querySelector("img"), null);
  assert.equal(app.window.__pwn, undefined);
  app.close();
});

test("U13 [MEDIO] 'Riprova' non duplica la riga in errore", async () => {
  const app = await boot();
  app.emit("dl://tasks", { tasks: [task({ status: "errore", message: "ERROR: HTTP 429" })], active: 0 });
  await tick(300);
  const retry = [...app.$("taskList").querySelectorAll("button")].find((b) => /Riprova/.test(b.textContent));
  retry.click();
  await tick(10);
  const call = app.backend.calls.filter((c) => c.cmd === "add_urls" || c.cmd === "task_control").pop();
  assert.ok(
    call && call.cmd === "task_control" && call.args.action === "riprova",
    "Riprova chiama add_urls: nasce un task nuovo e quello vecchio resta in lista"
  );
  app.close();
});

test("U14 [BASSO] la coda vuota mostra uno stato vuoto che spiega cosa fare", async () => {
  const app = await boot();
  assert.ok(
    app.$("taskList").textContent.trim().length > 0,
    "nessun empty state: all'avvio l'area centrale e' vuota"
  );
  app.close();
});
