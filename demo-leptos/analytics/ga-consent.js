/*
 * GA4 + Consent Mode v2 for the rangular demo (https://rangular.interchouette.net).
 * Direct gtag.js (no Google Tag Manager), same shared consent as the other
 * *.interchouette.net sites: cookie `itc_consent` (Domain=.interchouette.net)
 * wins over the localStorage mirror `ic.consent.v1` ('accepted' / 'rejected').
 * Loads only on *.interchouette.net hosts, never on localhost / Tauri / *.onrender.com.
 */
(function () {
  'use strict';

  var GA_MEASUREMENT_ID = 'G-TGZKWJK2D3';
  var GA_SITE_SECTION = 'rangular';
  var GA_COOKIE_DOMAIN = 'interchouette.net';
  var CONSENT_STORAGE_KEY = 'ic.consent.v1';
  var CONSENT_COOKIE_NAME = 'itc_consent';
  var CONSENT_COOKIE_DOMAIN = '.interchouette.net';
  var GTAG_SRC = 'https://www.googletagmanager.com/gtag/js?id=' + GA_MEASUREMENT_ID;

  var DENIED = {
    ad_storage: 'denied',
    analytics_storage: 'denied',
    ad_user_data: 'denied',
    ad_personalization: 'denied',
  };
  var GRANTED = {
    ad_storage: 'granted',
    analytics_storage: 'granted',
    ad_user_data: 'granted',
    ad_personalization: 'granted',
  };

  function isGaAllowedHost(hostname) {
    var host = String(hostname || '').toLowerCase();
    if (
      host === 'localhost' ||
      host === '127.0.0.1' ||
      host === '[::1]' ||
      host.slice(-13) === '.onrender.com'
    ) {
      return false;
    }
    return (
      host.endsWith('.interchouette.net')
    );
  }

  if (window.__rangularGaBooted || !isGaAllowedHost(window.location.hostname)) {
    return;
  }
  window.__rangularGaBooted = true;

  function readCookie() {
    var parts = String(document.cookie || '').split(';');
    var value = null;
    for (var i = 0; i < parts.length; i++) {
      var trimmed = parts[i].replace(/^\s+|\s+$/g, '');
      if (trimmed.indexOf(CONSENT_COOKIE_NAME + '=') !== 0) {
        continue;
      }
      var candidate = trimmed.slice(CONSENT_COOKIE_NAME.length + 1);
      if (candidate === 'granted' || candidate === 'denied') {
        value = candidate;
      }
    }
    return value;
  }

  function writeCookie(value) {
    // Drop a stale host-only cookie so the shared one is unambiguous.
    document.cookie = CONSENT_COOKIE_NAME + '=; Path=/; Max-Age=0';
    document.cookie =
      CONSENT_COOKIE_NAME +
      '=' +
      value +
      '; Domain=' +
      CONSENT_COOKIE_DOMAIN +
      '; Path=/; Max-Age=31536000; SameSite=Lax; Secure';
  }

  function readLocal() {
    try {
      var raw = window.localStorage.getItem(CONSENT_STORAGE_KEY);
      if (raw === 'accepted' || raw === 'granted') {
        return 'granted';
      }
      if (raw === 'rejected' || raw === 'denied') {
        return 'denied';
      }
    } catch (e) {
      /* storage unavailable */
    }
    return null;
  }

  function storeLocal(value) {
    try {
      window.localStorage.setItem(
        CONSENT_STORAGE_KEY,
        value === 'granted' ? 'accepted' : 'rejected'
      );
    } catch (e) {
      /* storage unavailable */
    }
  }

  /** Cookie wins over the localStorage mirror. null = not decided yet. */
  function readChoice() {
    var cookie = readCookie();
    if (cookie) {
      storeLocal(cookie);
      return cookie;
    }
    return readLocal();
  }

  // --- gtag.js with Consent Mode v2 defaults denied, before config ---
  var hadTag = typeof window.gtag === 'function';
  window.dataLayer = window.dataLayer || [];
  if (!hadTag) {
    window.gtag = function gtag() {
      // gtag.js requires the Arguments object, not an array.
      window.dataLayer.push(arguments);
    };
    window.gtag('consent', 'default', DENIED);
  }
  if (!document.querySelector('script[src="' + GTAG_SRC + '"]')) {
    var tag = document.createElement('script');
    tag.async = true;
    tag.src = GTAG_SRC;
    (document.head || document.documentElement).appendChild(tag);
  }
  if (!hadTag) {
    window.gtag('js', new Date());
    window.gtag('config', GA_MEASUREMENT_ID, {
      cookie_domain: GA_COOKIE_DOMAIN,
      send_page_view: false,
      site_section: GA_SITE_SECTION,
    });
  }

  var choice = readChoice();
  if (choice === 'granted' || choice === 'denied') {
    window.gtag('consent', 'update', choice === 'granted' ? GRANTED : DENIED);
  }

  // --- one page_view per route ---
  // The demo is a single page; in-page "#panel" anchors are not routes.
  // Path changes (History API / back-forward) send one more page_view each.
  var lastPath = null;
  function currentPath() {
    return window.location.pathname + window.location.search;
  }
  function sendPageView() {
    var path = currentPath();
    if (path === lastPath) {
      return;
    }
    lastPath = path;
    // Capture the route now: a later history change in the same task must not
    // rewrite the page_view that was scheduled for this route.
    var pagePath = path;
    var pageLocation = window.location.href;
    window.setTimeout(function () {
      window.gtag('event', 'page_view', {
        page_path: pagePath,
        page_location: pageLocation,
        page_title: document.title,
        site_section: GA_SITE_SECTION,
      });
    }, 0);
  }
  function wrapHistory(name) {
    var original = window.history && window.history[name];
    if (typeof original !== 'function') {
      return;
    }
    window.history[name] = function () {
      var result = original.apply(this, arguments);
      sendPageView();
      return result;
    };
  }
  wrapHistory('pushState');
  wrapHistory('replaceState');
  window.addEventListener('popstate', sendPageView);
  sendPageView();

  // --- Ferris consent banner (same look/text as the other ITC sites) ---
  function removeBanner() {
    var existing = document.querySelector('aside.consent[data-itc-consent]');
    if (existing && existing.parentNode) {
      existing.parentNode.removeChild(existing);
    }
  }

  function decide(value) {
    storeLocal(value);
    writeCookie(value);
    window.gtag('consent', 'update', value === 'granted' ? GRANTED : DENIED);
    removeBanner();
  }

  function showBanner() {
    if (!document.body || document.querySelector('aside.consent[data-itc-consent]')) {
      return;
    }
    var aside = document.createElement('aside');
    aside.className = 'consent';
    aside.setAttribute('data-itc-consent', '');
    aside.setAttribute('role', 'dialog');
    aside.setAttribute('aria-label', 'Cookie consent');

    var joke = document.createElement('p');
    joke.className = 'consent__joke';
    var ferris = document.createElement('img');
    ferris.className = 'consent__ferris';
    ferris.src = '/img/ferris.png';
    ferris.width = 24;
    ferris.height = 23;
    ferris.alt = '';
    ferris.decoding = 'async';
    ferris.setAttribute('aria-hidden', 'true');
    joke.appendChild(ferris);
    joke.appendChild(
      document.createTextNode('We baked non-essential cookies. Want a bite for analytics?')
    );

    var body = document.createElement('p');
    body.className = 'consent__body';
    body.appendChild(document.createTextNode('We use '));
    var strong = document.createElement('strong');
    strong.textContent = 'non-essential cookies';
    body.appendChild(strong);
    body.appendChild(document.createTextNode(' (analytics) only if you accept.'));

    var actions = document.createElement('div');
    actions.className = 'consent__actions';
    var decline = document.createElement('button');
    decline.type = 'button';
    decline.className = 'consent__btn consent__btn--ghost';
    decline.title = 'Decline non-essential cookies';
    decline.textContent = 'Decline';
    decline.addEventListener('click', function () {
      decide('denied');
    });
    var accept = document.createElement('button');
    accept.type = 'button';
    accept.className = 'consent__btn consent__btn--primary';
    accept.title = 'Accept non-essential cookies';
    accept.textContent = 'Accept';
    accept.addEventListener('click', function () {
      decide('granted');
    });
    actions.appendChild(decline);
    actions.appendChild(accept);

    aside.appendChild(joke);
    aside.appendChild(body);
    aside.appendChild(actions);
    document.body.appendChild(aside);
  }

  function maybeBanner() {
    // Re-read: another *.interchouette.net tab may have decided meanwhile.
    if (readChoice() === null) {
      showBanner();
    }
  }

  if (document.body) {
    maybeBanner();
  } else {
    document.addEventListener('DOMContentLoaded', maybeBanner);
  }
})();
