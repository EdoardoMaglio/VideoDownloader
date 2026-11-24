// AegisBlock — porting per il browser integrato di VideoDownloader.
// Dalla versione estensione di youtube-adblock (E. Maglio): autopilota skip,
// pulizia overlay. Qui senza chrome.*: i cosmetici sono sempre attivi su YouTube.
(function () {
  'use strict';

  if (window.__VDL_YT_COSM) return;
  window.__VDL_YT_COSM = true;

  const SKIP_SELECTORS = [
    '.ytp-ad-skip-button-modern',
    '.ytp-ad-skip-button',
    '.ytp-skip-ad-button',
    '.ytp-ad-skip-button-slot button',
    'button[class*="ytp-ad-skip"]',
    '.videoAdUiSkipButton',
    '.ytp-ad-preview-container button[class*="skip"]',
  ].join(',');

  const STATIC_HIDE_CSS = `
    #masthead-ad, ytd-display-ad-renderer, ytd-promoted-sparkles-web-renderer,
    ytd-compact-promoted-video-renderer, ytd-in-feed-ad-layout-renderer,
    ytd-ad-slot-renderer, #player-ads, ytd-banner-promo-renderer,
    .ytp-ad-player-overlay, .ytp-ad-overlay-container, .iv-promo,
    ytd-merch-shelf-renderer, ytd-engagement-panel-title-header-renderer[target="ads"],
    .ytd-mealbar-promo-renderer, ytm-promoted-video-renderer,
    ytd-video-masthead-ad-v3-renderer, ytd-carousel-ad-renderer,
    ytd-action-companion-ad-renderer, ytd-primetime-promo-renderer,
    ytm-companion-slot, ytd-statement-banner-renderer,
    ytd-inline-survey-renderer, ytd-ads-engagement-panel-renderer,
    ytd-brand-video-shelf-renderer, yt-mealbar-promo-renderer,
    ytd-player-legacy-desktop-watch-ads-renderer,
    ytd-rich-shelf-renderer[is-brand], ytd-inline-survey-interstitial-renderer
    { display: none !important; }
  `;

  function injectStyle(css) {
    if (document.getElementById('vdl-aegis-style')) return;
    const el = document.createElement('style');
    el.id = 'vdl-aegis-style';
    el.textContent = css;
    (document.head || document.documentElement).appendChild(el);
  }

  let adSessionCounted = false;

  function tryClickSkip() {
    const btns = document.querySelectorAll(SKIP_SELECTORS);
    let clicked = false;
    for (const b of btns) {
      if (b.offsetParent !== null || b.getClientRects().length) {
        b.click();
        clicked = true;
      }
    }
    return clicked;
  }

  function videoInPlayer() {
    return document.querySelector('video.html5-main-video') || document.querySelector('.html5-video-player video');
  }

  let adHeadroom = null;

  // ad non skippabile: muto + 16x, passa in ~2s
  function accelerateWhileAd() {
    const vid = videoInPlayer();
    if (!vid || adHeadroom !== null) return;
    adHeadroom = { muted: vid.muted, rate: vid.playbackRate || 1 };
    vid.muted = true;
    try { vid.playbackRate = 16; } catch (_) {}
  }

  function restoreAfterAd() {
    if (adHeadroom === null) return;
    const vid = videoInPlayer();
    if (vid) {
      try { vid.playbackRate = adHeadroom.rate; vid.muted = adHeadroom.muted; } catch (_) {}
    }
    adHeadroom = null;
  }

  const playerWatcher = new MutationObserver(() => {
    tryClickSkip();
    const player = document.querySelector('.html5-video-player');
    if (player && (player.classList.contains('ad-showing') || player.classList.contains('ad-interrupting'))) {
      tryClickSkip();
      accelerateWhileAd();
    } else {
      restoreAfterAd();
    }
  });

  // retry periodico agg: piu' frequente, il pulsante skip diventa cliccabile
  // solo dopo N secondi e non sempre genera una mutation osservata
  setInterval(() => {
    const player = document.querySelector('.html5-video-player');
    if (!player) return;
    tryClickSkip();
    if (player.classList.contains('ad-showing') || player.classList.contains('ad-interrupting')) {
      accelerateWhileAd();
    } else {
      restoreAfterAd();
    }
  }, 250);

  // primo tentativo immediato appena il DOM e' pronto
  setTimeout(tryClickSkip, 300);
  setTimeout(tryClickSkip, 1200);

  injectStyle(STATIC_HIDE_CSS);
  playerWatcher.observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ['class'] });
})();
