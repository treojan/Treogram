// Injected into every instagram.com page Treogram hosts.
// window.__TREO_ROLE is "main" (the page you see) or "watcher" (a hidden tab parked on
// the inbox that watches for new messages while you browse Reels etc).
// Everything here only *reads* the page and reports to Treogram; it never sends anything to Instagram.
(() => {
  if (window.top !== window) return;
  if (window.__treoInit) return;
  window.__treoInit = true;

  const ROLE = window.__TREO_ROLE || "main";

  // ---------------------------------------------------------------- 0. Theme
  // Treogram themes (ui/themes.js) recolour Instagram by overriding its own CSS variables
  // (the ones it switches between for light and dark mode). Many of those hold bare
  // "r, g, b" triplets rather than colours, so hex values are converted to that form.
  // The choice is remembered in this page's storage too, so a full reload keeps it.
  const THEME_KEY = "treogram-theme";
  const THEMES = typeof TREO_THEMES !== "undefined" ? TREO_THEMES : [];
  const MODE_SEL = ".__ig-dark-mode, .__ig-light-mode, .__fb-dark-mode, .__fb-light-mode";
  const THEMED = "data-treo-th";
  const themeStyle = document.createElement("style");
  themeStyle.id = "treo-theme";
  let themeId = "instagram";

  const rgb = (hex) => {
    let h = String(hex).replace("#", "");
    if (h.length === 3) h = h.replace(/./g, "$&$&");
    const n = parseInt(h, 16);
    return `${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}`;
  };

  function themeCss(t) {
    const R = (k) => rgb(t[k]);
    const dark = t.mode === "dark";
    const triplets = {
      "--ig-primary-background": R("bg"), "--ig-secondary-background": R("surface"),
      "--ig-elevated-background": R("surface"), "--ig-banner-background": R("surface"),
      "--ig-dropdown-background": R("surface"), "--ig-menu-background-color": R("surface"),
      "--ig-highlight-background": R("hi"), "--ig-elevated-highlight-background": R("hi"),
      "--ig-separator": R("sep"), "--ig-elevated-separator": R("sep"), "--ig-tablist-border": R("sep"),
      "--ig-stroke": R("press"), "--ig-focus-stroke": R("press"), "--ig-stroke-prism": R("bg"),
      "--ig-primary-text": R("text"), "--ig-primary-icon": R("text"), "--ig-menu-text-color": R("text"),
      "--ig-tab-underline-active": R("text"), "--ig-input-text-and-icon-primary": R("text"),
      "--ig-secondary-text": R("sub"), "--ig-secondary-icon": R("sub"), "--ig-input-text-and-icon-secondary": R("sub"),
      "--ig-tertiary-text": R("dim"), "--ig-tertiary-icon": R("dim"),
      "--ig-input-border-secondary": R("press"), "--ig-input-disabled-background-color": R("btn"),
      "--ig-primary-button": R("accent"), "--ig-primary-button-hover": R("accent2"),
      "--ig-colors-button-primary-background": R("accent"),
      "--ig-colors-button-primary-background--hover": R("accent2"),
      "--ig-colors-button-primary-background--pressed": R("accent2"),
      "--ig-colors-button-secondary-background": R("btn"),
      "--ig-colors-button-secondary-background--hover": R("press"),
      "--ig-colors-button-secondary-background--pressed": R("press"),
      "--ig-colors-button-secondary-elevated-background": R("btn"),
      "--ig-colors-button-secondary-text": R("text"), "--ig-colors-button-secondary-link-text": R("text"),
      "--ig-secondary-button-hover": R("press"),
      "--ig-link": R(dark ? "text" : "accent"),
      "--ig-colors-link-text": R(dark ? "accent2" : "accent"),
      "--ig-colors-button-primary-link-text": R(dark ? "accent2" : "accent"),
      "--ig-colors-button-borderless-text": R(dark ? "accent2" : "accent"),
      "--ig-temporary-highlight": R("accent"),
      "--ig-incoming-message-bubble": R("bubble"), "--ig-outgoing-message-bubble": R("accent"),
    };
    const colours = {
      "--web-wash": t.bg, "--wash": t.hi, "--surface-background": t.surface, "--card-background": t.surface,
      "--card-background-flat": t.hi, "--messenger-card-background": t.surface, "--messenger-reply-background": t.bg,
      "--nav-bar-background": t.surface, "--popover-background": t.hi, "--comment-background": t.hi,
      "--divider": t.sep, "--media-outer-border": t.sep,
      "--primary-text": t.text, "--primary-icon": t.text, "--secondary-text": t.sub, "--secondary-icon": t.sub,
      "--placeholder-text": t.dim, "--placeholder-icon": t.dim,
      "--accent": t.accent, "--primary-button-background": t.accent, "--focus-ring-blue": t.accent,
      "--switch-active": t.accent, "--toggle-active-background": t.accent, "--blue-link": t.accent,
      "--secondary-button-background": t.btn, "--secondary-button-text": t.text,
      "--chat-incoming-message-bubble-background-color": t.bubble,
      "--chat-outgoing-message-bubble-background-color": t.accent,
    };
    const decl = Object.entries(Object.assign({}, triplets, colours)).map(([k, v]) => `${k}:${v}!important;`).join("");
    return `:root,body,[${THEMED}]{${decl}color-scheme:${t.mode}!important}`
      + `html,body{background-color:${t.bg}!important}`
      + `::selection{background:rgba(${R("accent")},.35)}`;
  }

  // Instagram puts its light/dark class on the page root and a few top-level wrappers; those
  // get the theme. (Deeper ones, like the always-dark story viewer, are left alone.)
  function markThemeRoots() {
    for (const el of document.querySelectorAll(MODE_SEL)) {
      if (el.hasAttribute(THEMED)) continue;
      let depth = 0;
      for (let p = el; p && p !== document.documentElement; p = p.parentElement) depth++;
      if (depth <= 4) el.setAttribute(THEMED, "");
    }
    // Newer parts of Instagram switch colours with their own theme classes on wrappers.
    // Theme those as well when they fill most of the window (small always-dark panels,
    // like a promo card or the story viewer's controls, keep their own look).
    const root = getComputedStyle(document.documentElement);
    const KEYS = ["--ig-primary-background", "--surface-background"];
    const want = KEYS.map((k) => root.getPropertyValue(k).trim());
    const minW = innerWidth * 0.7, minH = innerHeight * 0.7;
    let level = document.body ? [document.body] : [];
    for (let d = 0; d < 14 && level.length; d++) {
      const next = [];
      for (const el of level) {
        for (const c of el.children) {
          const r = c.getBoundingClientRect();
          if (r.width < minW || r.height < minH) continue;
          if (!c.hasAttribute(THEMED)) {
            const cs = getComputedStyle(c);
            if (KEYS.some((k, i) => cs.getPropertyValue(k).trim() !== want[i])) c.setAttribute(THEMED, "");
          }
          next.push(c);
        }
      }
      level = next;
    }
  }

  function keepTheme() {
    const root = document.documentElement;
    if (!root) return false;
    if (!themeStyle.isConnected) root.appendChild(themeStyle);
    if (themeStyle.textContent) markThemeRoots();
    return true;
  }

  function setTheme(id) {
    const t = THEMES.find((x) => x.id === id && x.mode);
    themeId = t ? t.id : "instagram";
    themeStyle.textContent = t ? themeCss(t) : "";
    try { localStorage.setItem(THEME_KEY, themeId); } catch (_) {}
    keepTheme();
  }
  window.__treoSetTheme = setTheme;

  let savedTheme = null;
  try { savedTheme = localStorage.getItem(THEME_KEY); } catch (_) {}
  setTheme(savedTheme || window.__TREO_THEME || "instagram");
  // This runs before the page exists: attach the style as soon as there is a root.
  if (!keepTheme()) new MutationObserver((_, o) => { if (keepTheme()) o.disconnect(); }).observe(document, { childList: true });
  const post = (o) => { try { window.ipc.postMessage(JSON.stringify(Object.assign({ role: ROLE }, o))); } catch (_) {} };
  const clean = (s, n = 160) => String(s || "").replace(/\s+/g, " ").trim().slice(0, n);
  const MISSED_RE = /\bmissed (a )?(video |audio )?call\b/i;
  const CALL_RE = /(\bis\s+(video\s+|audio\s+)?calling\b|\bincoming\s+(video\s+|audio\s+)?call\b|\bcalling you\b)/i;
  let lastNotifyAt = 0;

  const kindOf = (text) => (MISSED_RE.test(text) ? "missed" : CALL_RE.test(text) ? "call" : "message");

  function emit(name, body, via, extra) {
    lastNotifyAt = Date.now();
    post(Object.assign({ type: "notify", kind: kindOf(name + " " + body), name: clean(name, 80), body: clean(body), via }, extra || {}));
  }

  // ---------------------------------------------------------------- 1. Web Notification bridge
  // Instagram asks for notification permission and then creates Notification objects.
  // We say "granted" and forward each one to Treogram's native Windows toasts.
  class TreoNotification extends EventTarget {
    constructor(title, opts) {
      super();
      opts = opts || {};
      this.title = String(title || "");
      this.body = String(opts.body || "");
      this.tag = opts.tag || "";
      this.data = opts.data;
      this.icon = opts.icon || "";
      this.onclick = this.onshow = this.onclose = this.onerror = null;
      emit(this.title, this.body, "web");
      setTimeout(() => { const e = new Event("show"); this.dispatchEvent(e); if (this.onshow) this.onshow(e); }, 0);
    }
    close() {}
    static get permission() { return "granted"; }
    static requestPermission(cb) { if (typeof cb === "function") cb("granted"); return Promise.resolve("granted"); }
    static get maxActions() { return 2; }
  }
  try { Object.defineProperty(window, "Notification", { value: TreoNotification, configurable: true, writable: true }); }
  catch (_) { window.Notification = TreoNotification; }
  if (window.ServiceWorkerRegistration) {
    ServiceWorkerRegistration.prototype.showNotification = function (title, opts) {
      emit(String(title || ""), String((opts && opts.body) || ""), "sw");
      return Promise.resolve();
    };
  }
  if (navigator.permissions && navigator.permissions.query) {
    const q = navigator.permissions.query.bind(navigator.permissions);
    navigator.permissions.query = (d) =>
      d && (d.name === "notifications" || d.name === "push")
        ? Promise.resolve({ state: "granted", status: "granted", onchange: null, addEventListener() {}, removeEventListener() {} })
        : q(d);
  }

  // ---------------------------------------------------------------- 2. Incoming call detection
  let callOpen = false, callMissing = 0, ringTimer = null, ringEl = null;

  function findCall() {
    const nodes = document.querySelectorAll('[role="dialog"],[role="alertdialog"],[aria-modal="true"]');
    for (const d of nodes) {
      const txt = d.innerText || "";
      if (!txt || txt.length > 600) continue;
      const decline = /\b(decline|ignore)\b/i.test(txt);
      const accept = /\b(accept|answer|join)\b/i.test(txt);
      if (CALL_RE.test(txt) || (decline && accept)) {
        const m = txt.match(/^\s*(.+?)\s+(is\s+)?(video\s+|audio\s+)?calling/im);
        const name = m ? m[1] : (txt.split("\n").map((s) => s.trim())
          .find((s) => s && !CALL_RE.test(s) && !/^(decline|accept|answer|join|ignore|incoming.*)$/i.test(s)) || "Someone");
        return { name: clean(name, 60), video: /video/i.test(txt) };
      }
    }
    return null;
  }

  function endCall() {
    if (!callOpen) return;
    callOpen = false; callMissing = 0; ringEl = null;
    clearTimeout(ringTimer);
    post({ type: "callEnded" });
  }

  function scanCall() {
    const c = findCall();
    if (c) {
      callMissing = 0;
      if (!callOpen) { callOpen = true; post({ type: "call", name: c.name, video: c.video }); }
    } else if (callOpen && !ringEl && ++callMissing >= 3) {
      endCall();
    }
  }

  // Backup signal: Instagram plays a looping ringtone when a call comes in.
  const origPlay = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function () {
    try {
      const src = this.currentSrc || this.src || "";
      if (/ring/i.test(src) && !callOpen) {
        const el = this;
        setTimeout(() => {
          if (callOpen || el.paused) return;
          const c = findCall();
          callOpen = true; ringEl = el;
          post({ type: "call", name: c ? c.name : "Someone", video: c ? c.video : false });
          ringTimer = setTimeout(endCall, 60000);
        }, 500);
      }
    } catch (_) {}
    return origPlay.apply(this, arguments);
  };
  const origPause = HTMLMediaElement.prototype.pause;
  HTMLMediaElement.prototype.pause = function () {
    try { if (ringEl && this === ringEl) endCall(); } catch (_) {}
    return origPause.apply(this, arguments);
  };

  // ---------------------------------------------------------------- 3. Inbox watcher (who texted?)
  // Instagram re-renders the chat list when a message arrives: the sender's row jumps to the
  // top with a new preview line. We diff the visible rows to find out who it was.
  const TIME_RE = /^(\d+\s*[smhdwy]|now|just now|\d+\s*(sec|min|hr|hour|day|wk|week|mo|yr)s?)$/i;
  const STATUS_RE = /^(active( now| \d+\s*\w+ ago| today| yesterday)?|seen( by .*)?|sent( \d+\w* ago)?|delivered|opened)$/i;
  // "Typing...", "Typing…", "Sami is typing...", "typing" (but not a real text that mentions typing).
  const TYPING_RE = /^((.{1,40}) (is|are) )?typing\s*(\.{1,3}|…)?$/i;
  const isStatus = (p) => STATUS_RE.test(p) || TYPING_RE.test(p);
  const OUTGOING_RE = /^you( sent|:| replied| reacted| liked| unsent| shared| started| changed| named| created| added| left| removed| called| mentioned)/i;
  // Call notes Instagram puts in the chat list ("Video chat started", "Call ended"…).
  // The call itself is announced by the call screen, so these aren't new texts.
  // (Missed calls are not matched here: they still alert.)
  const CALLNOTE_RE = /\b((video|audio|voice) (chat|call)|call)( (has )?(started|ended|in progress))\b|\bstarted an? (video chat|audio call|video call|call)\b|\bjoined (the )?(video chat|call)\b|\b(calling|ringing)…?$|^(video|audio|voice) (chat|call)$/i;
  const SKIP_NAMES = /^(messages|primary|general|requests|notes|your note|hidden requests|channels)$/i;

  function rowInfo(el) {
    const lines = (el.innerText || "").split("\n").map((s) => s.trim()).filter((s) => s && s !== "·" && s !== "•");
    if (lines.length < 2) return null;
    // The name is the first line that isn't a status. Instagram puts a hidden "Active" label on
    // the picture of anyone online, which comes *before* the name; taking line 0 turned the
    // sender into "Active" and pushed the real name into the preview ("Sami Typing…").
    const ni = lines.findIndex((s) => !isStatus(s) && !TIME_RE.test(s));
    if (ni < 0 || ni === lines.length - 1) return null;
    const name = lines[ni];
    let parts = lines.slice(ni + 1)
      .filter((s) => !TIME_RE.test(s))
      .map((s) => s.replace(/\s*[·•]\s*(\d+\s*[smhdwy]|now)$/i, "").trim())
      .filter(Boolean);
    // "Typing…" anywhere means typing (never a new text); otherwise a stray status label
    // ("Active") next to a real preview isn't part of the text.
    const typing = parts.find((s) => TYPING_RE.test(s));
    if (typing) parts = [typing];
    else if (parts.some((s) => !isStatus(s))) parts = parts.filter((s) => !isStatus(s));
    const preview = parts.join(" ");
    let time = "";
    for (const s of lines.slice(1)) {
      if (TIME_RE.test(s)) { time = s; break; }
      const m = s.match(/[·•]\s*(\d+\s*[smhdwy]|now)$/i);
      if (m) { time = m[1]; break; }
    }
    return { name: clean(name, 80), preview: clean(preview, 200), time: clean(time, 12) };
  }

  function collectRows() {
    const seen = new Set(), rows = [];
    const cands = document.querySelectorAll('a[href^="/direct/t/"], [role="listitem"], div[role="button"], div[role="link"]');
    for (const el of cands) {
      const r = el.getBoundingClientRect();
      if (r.width < 160 || r.height < 44 || r.height > 110) continue;
      if (!el.querySelector("img")) continue;
      const info = rowInfo(el);
      const key = info && info.name + "\u0000" + info.preview;
      if (!info || !info.name || info.name.length > 60 || SKIP_NAMES.test(info.name) || seen.has(key)) continue;
      seen.add(key);
      info.top = r.top;
      info.el = el;
      const img = el.querySelector("img");
      info.img = img && /^https:\/\//.test(img.currentSrc || img.src) ? (img.currentSrc || img.src) : "";
      rows.push(info);
    }
    rows.sort((a, b) => a.top - b.top);
    return rows;
  }

  let baseline = false, warmUntil = Date.now() + 8000;
  let pending = new Map();
  // Last *real* preview per chat (ignoring "Typing…", "Active now", "Seen"…), so a chat
  // going "message → Typing… → same message" is never mistaken for a new text.
  const real = new Map();

  function scanInbox() {
    if (!/^\/direct\//.test(location.pathname)) { baseline = false; shareTyping([]); return; }
    const rows = collectRows();
    if (!rows.length) return;
    const now = new Map(rows.map((r) => [r.name, r.preview]));
    shareTyping(rows.filter((r) => TYPING_RE.test(r.preview)).map((r) => r.name));

    // Confirm changes seen on the previous scan (avoids firing on half-rendered rows).
    for (const [, r] of pending) {
      if (now.get(r.name) === r.preview) emit(r.name, r.preview, "inbox");
    }
    const next = new Map();
    if (baseline && Date.now() > warmUntil) {
      rows.slice(0, 5).forEach((r, i) => {
        if (!r.preview || isStatus(r.preview)) return;
        const before = real.get(r.name);
        const changed = before !== undefined ? before !== r.preview : i === 0;
        if (!changed || OUTGOING_RE.test(r.preview)) return;
        if (CALLNOTE_RE.test(r.preview) && !MISSED_RE.test(r.preview)) return;
        next.set(r.name + "\u0000" + r.preview, r);
      });
    }
    pending = next;
    for (const r of rows) if (r.preview && !isStatus(r.preview)) real.set(r.name, r.preview);
    baseline = true;
    syncAvatars(rows);
    shareInbox(rows);
  }

  // Who is typing right now (for Treogram's little typing bubble). Re-sent every few
  // seconds while someone is typing so Treogram knows it's still current.
  let lastTyping = "[]", lastTypingAt = 0;
  function shareTyping(names) {
    const json = JSON.stringify(names);
    if (json === lastTyping && (names.length === 0 || Date.now() - lastTypingAt < 4000)) return;
    lastTyping = json;
    lastTypingAt = Date.now();
    post({ type: "typing", names });
  }

  // The chat list for Treogram's sidebar (name, preview line, time, unread).
  let lastInbox = "";
  function isUnread(row) {
    for (const el of row.el.querySelectorAll("span")) {
      if ((el.innerText || "").trim() === row.name) return parseInt(getComputedStyle(el).fontWeight, 10) >= 600;
    }
    return false;
  }
  function shareInbox(rows) {
    const list = rows.slice(0, 40).map((r) => ({ name: r.name, preview: r.preview, time: r.time, unread: isUnread(r) }));
    const json = JSON.stringify(list);
    if (json === lastInbox) return;
    lastInbox = json;
    post({ type: "inbox", rows: list });
  }

  // Profile pictures for Treogram's sidebar: shrink each to a tiny JPEG (data: URL)
  // so the sidebar can show real faces without loading anything itself.
  const avatarSent = new Map();
  let avatarBusy = false;
  async function toDataUrl(src) {
    try {
      const res = await fetch(src, { mode: "cors", credentials: "omit" });
      if (!res.ok) return "";
      const bmp = await createImageBitmap(await res.blob());
      const c = document.createElement("canvas");
      c.width = c.height = 96;
      const s = Math.min(bmp.width, bmp.height);
      c.getContext("2d").drawImage(bmp, (bmp.width - s) / 2, (bmp.height - s) / 2, s, s, 0, 0, 96, 96);
      return c.toDataURL("image/jpeg", 0.82);
    } catch (_) { return ""; }
  }
  async function syncAvatars(rows) {
    if (avatarBusy) return;
    avatarBusy = true;
    try {
      for (const r of rows.slice(0, 40)) {
        if (!r.img || avatarSent.get(r.name) === r.img) continue;
        avatarSent.set(r.name, r.img);
        const url = await toDataUrl(r.img);
        if (url) post({ type: "avatar", name: r.name, url });
      }
    } finally { avatarBusy = false; }
  }

  // ---------------------------------------------------------------- 4. Page state reporting
  function chatGuess() {
    if (!/^\/direct\/t\//.test(location.pathname)) return "";
    const main = document.querySelector('[role="main"]') || document.body;
    const mr = main.getBoundingClientRect();
    const listMoved = !!document.querySelector("[data-treo-off]");
    const minLeft = !listMoved && mr.width > 700 ? mr.left + mr.width * 0.3 : 0;
    const cands = main.querySelectorAll('h1, h2, [role="heading"], a[role="link"] span, span[dir="auto"]');
    for (const el of cands) {
      const r = el.getBoundingClientRect();
      if (r.top < 0 || r.top > 130 || r.width === 0 || r.left < minLeft || el.closest("[data-treo-off]")) continue;
      const t = clean(el.innerText, 60);
      if (t.length >= 2 && !SKIP_NAMES.test(t) && !STATUS_RE.test(t) && !/^instagram$/i.test(t)) return t;
    }
    return "";
  }

  const loggedIn = () => !/^\/(accounts\/(login|emailsignup|signup)|challenge|two_factor)/.test(location.pathname)
    && !document.querySelector('input[name="password"]');

  // ---------------------------------------------------------------- 5. Clean layout (main tab)
  // Treogram's sidebar replaces Instagram's own left menu, so hide that menu and the floating
  // "Messages" bubble, and close the gap Instagram leaves for the menu.
  // Nothing is removed: elements get a marker attribute, and the toggle puts them back.
  const HIDE = "data-treo-hide", NOGAP = "data-treo-nogap", OFF = "data-treo-off";
  let hideNav = window.__TREO_HIDE_NAV !== false;
  let navWidth = 0, profilePath = "";
  const RESERVED = /^\/(explore|reels|direct|accounts|stories|p|reel|notifications|emails|about|legal|developer)\//;

  function ensureLayoutStyle() {
    if (document.getElementById("treo-layout")) return;
    const s = document.createElement("style");
    s.id = "treo-layout";
    s.textContent = `[${HIDE}]{display:none!important}[${NOGAP}]{margin-left:0!important;padding-left:0!important}`
      + `[${OFF}]{position:fixed!important;left:-30000px!important;top:0!important;width:420px!important;height:100vh!important;max-width:none!important}`;
    document.documentElement.appendChild(s);
  }

  // The left menu = the narrow left-edge column holding Instagram's Home / Reels / Messages
  // (and, on some versions, Explore) links.
  const NAV_LINKS = ['a[href="/"]', 'a[href="/reels/"]', 'a[href^="/direct/"]', 'a[href="/explore/"]'];
  const navScore = (el) => NAV_LINKS.reduce((n, s) => n + (el.querySelector(s) ? 1 : 0), 0);
  function findNav() {
    for (const seed of document.querySelectorAll('a[href="/reels/"], a[href^="/direct/inbox"], a[href="/explore/"]')) {
      if (seed.closest(`[${HIDE}]`)) return null; // already hidden
      const sr = seed.getBoundingClientRect();
      if (sr.width === 0 || sr.left > 120) continue; // must sit on the left edge
      let el = seed;
      while (el && el !== document.body && navScore(el) < 3) el = el.parentElement;
      if (!el || el === document.body) continue;
      const r = el.getBoundingClientRect();
      if (r.width === 0 || r.width > 420 || r.left > 24) continue;
      // Grow to the outermost wrapper that is still just the left column (it includes the
      // logo and the bottom "More" buttons, and may be a zero-width fixed box around them).
      let col = el, width = r.width, tallest = r.height;
      while (col.parentElement && col.parentElement !== document.body) {
        const pr = col.parentElement.getBoundingClientRect();
        if (pr.width > 420 || pr.left > 24) break;
        col = col.parentElement;
        width = Math.max(width, pr.width);
        tallest = Math.max(tallest, pr.height);
      }
      if (tallest < innerHeight * 0.6) continue;
      return { col, width: Math.round(width) };
    }
    return null;
  }

  function findProfile(scope) {
    for (const a of scope.querySelectorAll('a[href^="/"]')) {
      const h = a.getAttribute("href") || "";
      if (/^\/[A-Za-z0-9._]{1,30}\/$/.test(h) && !RESERVED.test(h) && h !== "/" && a.querySelector("img")) return h;
    }
    return "";
  }

  function applyLayout() {
    if (!hideNav) return;
    ensureLayoutStyle();
    const nav = findNav();
    if (nav) {
      profilePath = findProfile(nav.col) || profilePath;
      navWidth = nav.width;
      nav.col.setAttribute(HIDE, "");
    }
    // Close the space Instagram reserved for the menu (on main, its wrappers, or just inside it).
    const main = document.querySelector('main, [role="main"]');
    if (navWidth && main) {
      const near = (v) => Math.abs(parseFloat(v) - navWidth) < 3;
      const fix = (el) => { const cs = getComputedStyle(el); if (near(cs.marginLeft) || near(cs.paddingLeft)) el.setAttribute(NOGAP, ""); };
      for (let el = main, i = 0; el && el !== document.body && i < 10; el = el.parentElement, i++) fix(el);
      let level = [main];
      for (let depth = 0; depth < 5; depth++) {
        const next = [];
        for (const el of level) for (const c of el.children) { if (next.length < 300) { fix(c); next.push(c); } }
        level = next;
      }
    }
    // Messages pages: Treogram's sidebar shows the chat list, so move Instagram's list
    // off-screen (it stays alive there so Treogram can open chats through it).
    if (/^\/direct\//.test(location.pathname) && !document.querySelector(`[${OFF}]`)) {
      const first = collectRows().find((r) => r.el.getBoundingClientRect().left >= 0);
      if (first) {
        let col = first.el;
        while (col.parentElement && col.parentElement !== document.body) {
          const pr = col.parentElement.getBoundingClientRect();
          if (pr.width > 560) break;
          col = col.parentElement;
        }
        const cr = col.getBoundingClientRect();
        if (cr.height >= innerHeight * 0.6 && cr.width <= 560) col.setAttribute(OFF, "");
      }
    }
    // Floating "Messages" bubble in the bottom-right corner.
    for (const el of document.querySelectorAll('div[role="button"], a[role="link"], a[href^="/direct/"]')) {
      if ((el.innerText || "").trim() !== "Messages" || el.closest(`[${HIDE}]`)) continue;
      const r = el.getBoundingClientRect();
      if (r.bottom < innerHeight - 180 || r.left < innerWidth * 0.5) continue;
      let f = el;
      while (f && f !== document.body && getComputedStyle(f).position !== "fixed") f = f.parentElement;
      (f && f !== document.body ? f : el).setAttribute(HIDE, "");
    }
  }

  // Layout report saved by Treogram to %LOCALAPPDATA%\Treogram\layout-report.json,
  // so menu detection can be fixed when Instagram changes its page. Structure only, no messages.
  function describe(el) {
    const r = el.getBoundingClientRect(), cs = getComputedStyle(el);
    const role = el.getAttribute("role");
    return `${el.tagName.toLowerCase()}${role ? `[role=${role}]` : ""} x=${Math.round(r.left)} y=${Math.round(r.top)} w=${Math.round(r.width)} h=${Math.round(r.height)} pos=${cs.position} display=${cs.display} ml=${cs.marginLeft} pl=${cs.paddingLeft}${el.hasAttribute(HIDE) ? " HIDDEN" : ""}`;
  }
  function layoutReport() {
    if (ROLE !== "main" || !loggedIn()) return;
    const safeHref = (h) => (/^\/[A-Za-z0-9._]{1,30}\/$/.test(h) && !RESERVED.test(h) && h !== "/" ? "/<profile>/" : h);
    const leftLinks = [...document.querySelectorAll("a[href]")]
      .filter((a) => { const r = a.getBoundingClientRect(); return r.width > 0 && r.left < 150; })
      .slice(0, 30).map((a) => `${safeHref(a.getAttribute("href"))} @x=${Math.round(a.getBoundingClientRect().left)},y=${Math.round(a.getBoundingClientRect().top)}`);
    const chain = (start, n) => { const out = []; for (let e = start, i = 0; e && e !== document.documentElement && i < n; e = e.parentElement, i++) out.push(describe(e) + ` navScore=${navScore(e)}`); return out; };
    post({ type: "diag", report: {
      path: location.pathname, viewport: [innerWidth, innerHeight], hideNav, navWidth,
      hiddenCount: document.querySelectorAll(`[${HIDE}]`).length,
      seeds: document.querySelectorAll('a[href="/reels/"], a[href^="/direct/inbox"], a[href="/explore/"]').length,
      leftLinks,
      reelsLinkAncestors: chain(document.querySelector('a[href="/reels/"]'), 16),
      inboxLinkAncestors: chain(document.querySelector('a[href^="/direct/inbox"]'), 6),
      mainAncestors: chain(document.querySelector('main, [role="main"]'), 10),
      listMoved: document.querySelectorAll(`[${OFF}]`).length,
      nogap: document.querySelectorAll(`[${NOGAP}]`).length,
      atPoints: [[8, innerHeight / 2], [40, 80], [100, innerHeight / 2], [300, innerHeight / 2]].map(([x, y]) => {
        const e = document.elementFromPoint(x, y);
        return `(${x},${Math.round(y)}) ` + (e ? chain(e, 4).join("  <  ") : "nothing");
      }),
    } });
  }
  if (ROLE === "main") [5000, 15000].forEach((t) => setTimeout(() => { try { layoutReport(); } catch (_) {} }, t));

  window.__treoSetHideNav = (on) => {
    hideNav = !!on;
    if (hideNav) applyLayout();
    else {
      document.querySelectorAll(`[${HIDE}]`).forEach((e) => e.removeAttribute(HIDE));
      document.querySelectorAll(`[${NOGAP}]`).forEach((e) => e.removeAttribute(NOGAP));
      document.querySelectorAll(`[${OFF}]`).forEach((e) => e.removeAttribute(OFF));
      navWidth = 0;
    }
  };

  // Instagram's own theme (it has its own dark/light setting), so Treogram can match it.
  function pageTheme() {
    for (const el of [document.body, document.documentElement]) {
      if (!el) continue;
      const m = getComputedStyle(el).backgroundColor.match(/\d+(\.\d+)?/g);
      if (m && (m.length < 4 || +m[3] > 0)) return (+m[0] * 0.299 + +m[1] * 0.587 + +m[2] * 0.114) < 128 ? "dark" : "light";
    }
    return "";
  }

  let lastHref = "", lastChat = "", lastLogged = null, lastCount = null, lastTheme = "", lastProfile = "";
  function report() {
    const chat = ROLE === "main" ? chatGuess() : "";
    const li = loggedIn();
    const theme = ROLE === "main" ? pageTheme() : "";
    if (ROLE === "main" && !profilePath) profilePath = findProfile(document);
    if (ROLE === "main" && lastHref && location.href !== lastHref) setTimeout(() => { try { layoutReport(); } catch (_) {} }, 3000);
    if (location.href !== lastHref || chat !== lastChat || li !== lastLogged || theme !== lastTheme || profilePath !== lastProfile) {
      lastHref = location.href; lastChat = chat; lastLogged = li; lastTheme = theme; lastProfile = profilePath;
      post({ type: "page", path: location.pathname, chat, loggedIn: li, theme, profile: profilePath });
    }
    if (ROLE === "watcher") {
      // Fallback when we can't tell who it was: the tab title's unread count went up.
      const m = document.title.match(/^\((\d+)\)/);
      const n = m ? +m[1] : 0;
      if (lastCount !== null && n > lastCount) {
        const at = Date.now();
        setTimeout(() => {
          if (lastNotifyAt < at) emit("Instagram", n === 1 ? "You have a new message" : `You have ${n} unread chats`, "title", { generic: true });
        }, 4000);
      }
      lastCount = n;
      // Stay parked on the inbox.
      if (li && !/^\/direct\/inbox/.test(location.pathname)) {
        clearTimeout(window.__treoPark);
        window.__treoPark = setTimeout(() => { if (!/^\/direct\/inbox/.test(location.pathname)) location.assign("/direct/inbox/"); }, 5000);
      }
    }
  }

  // Open a chat picked in Treogram's sidebar by clicking its row in Instagram's (moved) list.
  window.__treoOpenChat = async (name, preview) => {
    if (!/^\/direct\//.test(location.pathname)) window.__treoGo("/direct/inbox/");
    for (let i = 0; i < 60; i++) {
      const rows = collectRows();
      const row = rows.find((r) => r.name === name && r.preview === preview) || rows.find((r) => r.name === name);
      if (row) { (row.el.querySelector("img") || row.el).click(); return true; }
      await new Promise((res) => setTimeout(res, 200));
    }
    return false;
  };

  // Treogram sidebar navigation: prefer clicking Instagram's own link (instant SPA nav).
  window.__treoGo = (p) => {
    try {
      const a = document.querySelector(`a[href="${CSS.escape(p)}"]`);
      if (a) { a.click(); return; }
    } catch (_) {}
    location.assign(p);
  };

  // Keep the hidden watcher tab from being frozen by the browser's background throttling.
  if (ROLE === "watcher" && navigator.locks) {
    navigator.locks.request("treogram-keepalive", () => new Promise(() => {})).catch(() => {});
  }

  let queued = false;
  function tick() {
    queued = false;
    try { scanCall(); } catch (_) {}
    // Both tabs watch the chat list: the hidden one always, the visible one on Messages pages.
    try { scanInbox(); } catch (_) {}
    try { if (ROLE === "main") applyLayout(); } catch (_) {}
    try { keepTheme(); } catch (_) {}
    try { report(); } catch (_) {}
  }
  const schedule = () => { if (!queued) { queued = true; setTimeout(tick, 450); } };

  function start() {
    const style = document.createElement("style");
    style.textContent = `
      ::-webkit-scrollbar{width:10px;height:10px}
      ::-webkit-scrollbar-thumb{background:rgba(128,128,128,.35);border-radius:10px;border:3px solid transparent;background-clip:content-box}
      ::-webkit-scrollbar-thumb:hover{background-color:rgba(128,128,128,.55)}
      ::-webkit-scrollbar-track{background:transparent}`;
    document.documentElement.appendChild(style);
    new MutationObserver(schedule).observe(document.documentElement, { childList: true, subtree: true, characterData: true });
    setInterval(tick, 2000);
    tick();
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start);
  else start();
})();
