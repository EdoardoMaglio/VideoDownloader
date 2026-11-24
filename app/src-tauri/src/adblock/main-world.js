// AegisBlock — MAIN world, document_start su youtube.com.
// JSON-prune: rimuove i campi pubblicitari da ytInitialPlayerResponse e dalle API
// /youtubei/v1/player PRIMA che il player li elabori (stato dell'arte 2024-2025).
// Diagnostica: dalla console della pagina, `window.__AEGIS_DEBUG` mostra se gli hook girano.
(function () {
  'use strict';

  // idempotente: lo script può essere iniettato due volte (manifest + chrome.scripting)
  if (window.__AEGIS_INCLUDED) return;
  window.__AEGIS_INCLUDED = true;
  try { document.documentElement.setAttribute('data-aegis-main', '1'); } catch (_) {}

  const DEBUG = (window.__AEGIS_DEBUG = window.__AEGIS_DEBUG || {
    initialHook: 0,    // quante volte è stato intercettato ytInitialPlayerResponse
    playerApi: 0,      // quante risposte /youtubei/v1/player intercettate
    stripped: 0,       // campi pubblicitari rimossi
    fetchHook: false,
    xhrHook: false,
  });

  function safeParse(s) { try { return JSON.parse(s); } catch (_) { return s; } }

  function stripAds(obj) {
    if (!obj || typeof obj !== 'object' || Array.isArray(obj)) return obj;
    for (const k of ['adPlacements', 'adSlots', 'playerAds']) {
      if (k in obj) { try { delete obj[k]; DEBUG.stripped++; } catch (_) {} }
    }
    try {
      if (obj.playerConfig && 'ssapConfig' in obj.playerConfig) {
        delete obj.playerConfig.ssapConfig;
        DEBUG.stripped++;
      }
    } catch (_) {}
    // anti-flashback (trucco uBlock): senza maxBitrate il player non riusa lo stream
    // già bufferizzato con l'annuncio, forza un nuovo fetch "pulito"
    try {
      if (obj.streamSelectionConfig && 'maxBitrate' in obj.streamSelectionConfig) {
        delete obj.streamSelectionConfig.maxBitrate;
        DEBUG.stripped++;
      }
    } catch (_) {}
    return obj;
  }

  // 1) ytInitialPlayerResponse / ytInitialPlayingPlayerResponse assegnate in script inline
  function hookGlobal(name) {
    try {
      let v = undefined;
      Object.defineProperty(window, name, {
        configurable: true,
        get() { return v; },
        set(x) { v = stripAds(typeof x === 'string' ? safeParse(x) : x); DEBUG.initialHook++; },
      });
      return true;
    } catch (_) { return false; }
  }
  hookGlobal('ytInitialPlayerResponse');
  hookGlobal('ytInitialPlayingPlayerResponse');

  // 2) fetch: intercetta le risposte JSON del player. Restituisce un Proxy sulla Response
  //    originale (non una Response nuova) per non perdere url/headers/status usati dal player.
  //    Patch anche del getter `body`: se il player legge lo stream invece di .json()/.text(),
  //    gli serviamo lo stream della versione ripulita (caso tipico: ads lunghe skippabili).
  function proxiedResponse(res, data) {
    const strippedText = JSON.stringify(data);
    let strippedBody; // lazily: ReadableStream singolo, riusato
    const origBodyDesc = Object.getOwnPropertyDescriptor(Response.prototype, 'body');
    let bodyResolved = false;
    return new Proxy(res, {
      get(target, prop, recv) {
        if (prop === 'json') return () => Promise.resolve(data);
        if (prop === 'text') return () => Promise.resolve(strippedText);
        if (prop === 'body') {
          try {
            const orig = origBodyDesc ? origBodyDesc.get.call(target) : null;
            if (!orig) return orig;
            if (!bodyResolved) {
              strippedBody = new Response(strippedText).body;
              bodyResolved = true;
            }
            return strippedBody;
          } catch (_) { return Reflect.get(target, 'body', recv); }
        }
        if (prop === 'arrayBuffer') return () => Promise.resolve(new TextEncoder().encode(strippedText).buffer);
        if (prop === 'blob') return () => Promise.resolve(new Blob([strippedText], { type: 'application/json' }));
        const v = Reflect.get(target, prop, recv);
        return typeof v === 'function' ? v.bind(target) : v;
      },
    });
  }

  if (typeof window.fetch === 'function') {
    const origFetch = window.fetch;
    window.fetch = function () {
      const input = arguments[0];
      const url = typeof input === 'string' ? input : (input && input.url) || '';
      const p = origFetch.apply(this, arguments);
      if (url.indexOf('/get_midroll_info') !== -1) {
        p.catch(() => {});
        return p.then((res) => proxiedResponse(res, {}));
      }
      if (url.indexOf('/youtubei/v1/player') !== -1) {
        DEBUG.playerApi++;
        return p.then((res) => {
          if (!res || !res.ok) return res;
          const ct = (res.headers && res.headers.get('content-type')) || '';
          if (ct.indexOf('json') === -1) return res;
          return res.clone().json().then((data) => {
            stripAds(data);
            return proxiedResponse(res, data);
          }).catch(() => res);
        });
      }
      return p;
    };
    DEBUG.fetchHook = true;
  }

  // 3) XHR: stessa pulizia se il player passa da XMLHttpRequest
  if (typeof window.XMLHttpRequest === 'function') {
    const proto = window.XMLHttpRequest.prototype;
    const descText = Object.getOwnPropertyDescriptor(proto, 'responseText');
    const descResp = Object.getOwnPropertyDescriptor(proto, 'response');
    const origOpen = proto.open;
    const origSend = proto.send;

    proto.open = function (method, url) {
      try { this.__aegisIsPlayer = typeof url === 'string' && url.indexOf('/youtubei/v1/player') !== -1; } catch (_) {}
      return origOpen.apply(this, arguments);
    };

    proto.send = function () {
      const xhr = this;
      if (xhr.__aegisIsPlayer) {
        DEBUG.playerApi++;
        const patchProp = (name, desc) => {
          if (!desc || !desc.get) return;
          let patched;
          try {
            Object.defineProperty(xhr, name, {
              configurable: true,
              get() {
                if (xhr.readyState !== 4) return desc.get.call(xhr);
                if (patched === undefined) {
                  try {
                    const raw = desc.get.call(xhr);
                    patched = (typeof raw === 'string') ? JSON.stringify(stripAds(safeParse(raw))) : raw;
                  } catch (_) { patched = desc.get.call(xhr); }
                }
                return patched;
              },
            });
          } catch (_) {}
        };
        patchProp('responseText', descText);
        patchProp('response', descResp);
      }
      return origSend.apply(this, arguments);
    };
    DEBUG.xhrHook = true;
  }
})();
