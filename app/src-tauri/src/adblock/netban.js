// VideoDownloader — ban di rete adattato dalle regole DNR di AegisBlock:
// le 13 regole declarativeNetRequest diventano hook client-side su
// fetch / XHR / sendBeacon, validi su tutti i siti del browser integrato.
(function () {
  'use strict';

  if (window.__vdlNetBan) return;
  window.__vdlNetBan = true;

  var HOST = location.hostname;
  var onYT = /(^|\.)youtube(-nocookie)?\.com$/.test(HOST);

  // domini di servizi pubblicitari (regole 5-10, 12 di AegisBlock + extra noti)
  var AD_DOMAINS = [
    'doubleclick.net', 'googlesyndication.com', 'googleadservices.com',
    'ad.youtube.com', 'ads.youtube.com', '2mdn.net',
    'adservice.google.com', 'adservice.google.it', 'googletagservices.com',
    'an.facebook.com', // ads Atlas di facebook
  ];
  // percorsi youtube ads (regole 1-4, 11) solo con pagina youtube
  var YT_PATHS = [
    '/api/stats/ads', '/pagead/', '/get_midroll_info', '/ptracking',
    '/pcs/activeview',
  ];

  function isAdUrl(url) {
    if (!url) return false;
    var u = String(url);
    if (onYT) {
      for (var i = 0; i < YT_PATHS.length; i++) {
        if (u.indexOf(YT_PATHS[i]) !== -1) return true;
      }
      if (u.indexOf('ctier=A') !== -1) return true;
    }
    for (var j = 0; j < AD_DOMAINS.length; j++) {
      if (u.indexOf(AD_DOMAINS[j]) !== -1) return true;
    }
    return false;
  }

  // ---- fetch ----
  if (typeof window.fetch === 'function') {
    var origFetch = window.fetch;
    window.fetch = function (input) {
      try {
        var url = typeof input === 'string' ? input : (input && input.url) || '';
        if (isAdUrl(url)) return Promise.reject(new Error('aegis-netban'));
      } catch (_) {}
      return origFetch.apply(this, arguments);
    };
  }

  // ---- XMLHttpRequest ----
  if (typeof XMLHttpRequest === 'function') {
    var proto = XMLHttpRequest.prototype;
    var origOpen = proto.open;
    var origSend = proto.send;
    proto.open = function (method, url) {
      try {
        this.__vdlAd = isAdUrl(url);
        if (this.__vdlAd) arguments[1] = 'data:text/plain,';
      } catch (_) {}
      return origOpen.apply(this, arguments);
    };
    proto.send = function () {
      if (this.__vdlAd) {
        try { this.abort(); return undefined; } catch (_) { return undefined; }
      }
      return origSend.apply(this, arguments);
    };
  }

  // ---- sendBeacon ----
  if (navigator && typeof navigator.sendBeacon === 'function') {
    var origBeacon = navigator.sendBeacon;
    navigator.sendBeacon = function (url) {
      try {
        if (isAdUrl(url)) return true; // finto successo, niente invio
      } catch (_) {}
      return origBeacon.apply(navigator, arguments);
    };
  }
})();
