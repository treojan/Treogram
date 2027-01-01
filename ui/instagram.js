// Injected into every instagram.com page Treogram hosts.
// window.__TREO_ROLE is "main" (the page you see) or "watcher" (a hidden tab parked on
// the inbox that watches for new messages while you browse Reels etc).
// Monitoring reads the page. Explicit sidebar commands use Instagram's own web controls.
(() => {
  if (window.top !== window) return;
  if (location.protocol !== "file:" && !/(^|\.)instagram\.com$/i.test(location.hostname)
      && location.hostname !== "localhost" && location.hostname !== "127.0.0.1") return;
  if (window.__treoInit) return;
  window.__treoInit = true;

  const ROLE = window.__TREO_ROLE || "main";

  // ---------------------------------------------------------------- 0. Theme
  // Treogram themes (ui/themes.js) recolour Instagram by overriding its own CSS variables
  // (the ones it switches between for light and dark mode). Many of those hold bare
  // "r, g, b" triplets rather than colours, so hex values are converted to that form.
  // The palette itself (not just its id) is remembered in this page's storage, so a full
  // reload keeps it before paint, custom themes included. The "look" (ui/enhance.js) carries
  // the theme too: localStorage["treogram-look"] wins, then window.__TREO_LOOK.
  const THEME_KEY = "treogram-theme";
  const LOOK_KEY = "treogram-look";
  const THEMES = typeof TREO_THEMES !== "undefined" ? TREO_THEMES : [];
  const MODE_SEL = ".__ig-dark-mode, .__ig-light-mode, .__fb-dark-mode, .__fb-light-mode";
  const THEMED = "data-treo-th";
  const themeStyle = document.createElement("style");
  themeStyle.id = "treo-theme";
  let themeId = "instagram";

  const rgb = (hex) => {
    let h = String(hex).replace("#", "");
    if (h.length === 3 || h.length === 4) h = h.slice(0, 3).replace(/./g, "$&$&");
    const n = parseInt(h.slice(0, 6), 16);
    return `${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}`;
  };

  // A palette from anywhere (built-in, custom theme, stored look) → a clean palette or null.
  // Every colour must be a hex value (they end up in a style sheet); missing ones are filled
  // from a built-in theme of the same mode. Accepts the config shape `{…, colors:{…}}` too.
  const PALETTE_KEYS = ["bg", "surface", "hi", "btn", "press", "sep", "text", "sub", "dim", "accent", "accent2", "bubble"];
  const HEX_RE = /^#([0-9a-f]{3}|[0-9a-f]{4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
  function cleanPalette(p) {
    if (!p || typeof p !== "object") return null;
    const src = Object.assign({}, p, p.colors && typeof p.colors === "object" ? p.colors : {});
    if (src.id === "blood" && !window.TREO_BLOOD?.active()) return null;
    if (src.id === "instagram" || !HEX_RE.test(String(src.bg || ""))) return null;
    const mode = src.mode === "light" ? "light" : "dark";
    const base = THEMES.find((x) => x.mode === mode) || {};
    const out = { id: String(src.id || "custom"), name: String(src.name || "Custom"), mode };
    for (const k of PALETTE_KEYS) {
      const v = String(src[k] || "");
      out[k] = HEX_RE.test(v) ? v : (base[k] || (mode === "dark" ? "#888888" : "#777777"));
    }
    if (HEX_RE.test(src.link || "")) out.link = src.link;
    if (typeof src.ring === "string" && !/[;{}<>]/.test(src.ring)) out.ring = src.ring;
    return out;
  }
  const readJson = (k) => { try { const v = localStorage.getItem(k); return v && v[0] === "{" ? JSON.parse(v) : null; } catch (_) { return null; } };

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
      "--ig-colors-link-text": R(t.link ? "link" : dark ? "accent2" : "accent"),
      "--ig-colors-button-primary-link-text": R(t.link ? "link" : dark ? "accent2" : "accent"),
      "--ig-colors-button-borderless-text": R(t.link ? "link" : dark ? "accent2" : "accent"),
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
      "--accent": t.accent, "--primary-button-background": t.accent, "--focus-ring-blue": t.link || t.accent,
      "--switch-active": t.accent, "--toggle-active-background": t.accent, "--blue-link": t.link || t.accent,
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

  // idOrPalette: a built-in id (or a custom id known from the stored look), a palette object,
  // or null / "instagram" (no override: follow Instagram's own look).
  function resolveTheme(x) {
    if (x && typeof x === "object") return cleanPalette(x);
    if (typeof x !== "string" || !x || x === "instagram") return null;
    const t = THEMES.find((y) => y.id === x && y.mode);
    if (t) return cleanPalette(t);
    const stored = readJson(THEME_KEY), look = readJson(LOOK_KEY);
    for (const p of [stored, look && look.theme]) if (p && p.id === x) return cleanPalette(p);
    return null;
  }

  // fromLook: called while applying a whole look (enhance.js stores that look itself).
  function setTheme(idOrPalette, fromLook) {
    const t = resolveTheme(idOrPalette);
    themeId = t ? t.id : "instagram";
    themeStyle.textContent = t ? themeCss(t) : "";
    try { localStorage.setItem(THEME_KEY, t ? JSON.stringify(t) : "instagram"); } catch (_) {}
    if (!fromLook) {
      // Keep a stored look in step, or the next reload would bring the old theme back.
      const look = readJson(LOOK_KEY);
      if (look) {
        look.theme = t; look.themeId = themeId;
        try { localStorage.setItem(LOOK_KEY, JSON.stringify(look)); } catch (_) {}
      }
    }
    keepTheme();
    return themeId;
  }
  window.__treoSetTheme = setTheme;

  // Start-up theme: stored look → injected look → stored theme (palette JSON, or an id from
  // Treogram 0.1) → the old injected id.
  (() => {
    const cached = readJson(LOOK_KEY);
    const look = cached?.themeId === "blood" && !window.TREO_BLOOD?.active() ? window.__TREO_LOOK : cached || window.__TREO_LOOK;
    if (look && "theme" in look) return setTheme(look.theme || null, true);
    let saved = null;
    try { saved = localStorage.getItem(THEME_KEY); } catch (_) {}
    const parsed = saved && saved[0] === "{" ? readJson(THEME_KEY) : null;
    setTheme(parsed || saved || window.__TREO_THEME || "instagram", true);
  })();
  // This runs before the page exists: attach the style as soon as there is a root.
  if (!keepTheme()) new MutationObserver((_, o) => { if (keepTheme()) o.disconnect(); }).observe(document, { childList: true });
  const post = (o) => { try { window.ipc.postMessage(JSON.stringify(Object.assign({ role: ROLE }, o))); } catch (_) {} };
  const clean = (s, n = 160) => String(s || "").replace(/\s+/g, " ").trim().slice(0, n);
  const MISSED_RE = /^(?:you )?missed (?:a )?(?:video |audio |voice )?call[.!]?$/i;
  const CALL_RE = /^(?:incoming (?:video |audio |voice )?call|(?:[^:\n]{1,80} is )?(?:video |audio |voice )?calling(?: you)?)[.!…]*$/im;
  let lastNotifyAt = 0;

  function emit(name, body, via, extra) {
    lastNotifyAt = Date.now();
    // Ordinary conversation previews are never evidence of a live incoming call.
    name = clean(name, 80);
    body = clean(body);
    const web = via === "web" || via === "sw";
    const kind = MISSED_RE.test(body) || web && MISSED_RE.test(name) ? "missed"
      : web && (CALL_RE.test(name) || CALL_RE.test(body)) ? "call" : "message";
    const text = name + " " + body;
    const video = /\bvideo\b/i.test(text) ? true : /\b(audio|voice)\b/i.test(text) ? false : undefined;
    post(Object.assign({ type: "notify", kind, name, body, via, video }, extra || {}));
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
    // The hidden watcher tab never makes sound (autoplay is allowed app-wide for Notes songs).
    if (ROLE === "watcher") { try { this.muted = true; } catch (_) {} }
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
      // Rows in a dialog (e.g. the Notes song picker) aren't chats.
      if (el.closest('[role="dialog"], dialog')) continue;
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

  // Instagram Notes row (the avatars with little note bubbles above the inbox). We read it only
  // on the inbox and mirror it into Treogram's sidebar. Instagram builds it as a <ul> whose <li>
  // items each hold one [role=button]: bubble lines, then the person's name ("Your note" for you).
  // A note with a song shows a sound-wave icon and its lines are: song, artist, [text], name.
  const NOTE_SELF = /^your note$/i;
  const NOTE_PLACEHOLDER = /^(what['’]?s new|share a thought|drop a song|add a note|leave a note|new note|note|your note)\s*[.…?]*$/i;
  const NOTE_MUSIC_RE = /sound ?waves?|\b(music|song|equali[sz]er)\b/i;

  // Instagram keeps an off-screen copy of the inbox. Prefer the visible row and
  // avoid walking every div and span in long conversations on each mutation.
  function notesTray() {
    let fallback = null;
    for (const n of document.querySelectorAll('ul [role="button"], ul button, [role="list"] [role="button"], [role="list"] button')) {
      const item = n.closest('li,[role="listitem"]') || n;
      if (!NOTE_SELF.test((n.getAttribute("aria-label") || "").trim()) &&
          (!/your note\s*$/i.test(item.textContent || "") || !/(^|\n)\s*your note\s*$/i.test(item.innerText || ""))) continue;
      const ul = n.closest('ul, [role="list"]');
      if (ul.closest('[role="dialog"]') || !ul.getClientRects().length) continue;
      const r = n.getBoundingClientRect();
      if (r.width > 0 && r.right > 0 && r.left < innerWidth && r.bottom > 0 && r.top < innerHeight) return ul;
      fallback = fallback || ul;
    }
    return fallback;
  }
  window.__treoNotesTray = notesTray;
  function isMusicNote(item) {
    for (const n of item.querySelectorAll("svg")) {
      if (NOTE_MUSIC_RE.test((n.getAttribute("aria-label") || "") + " " + (n.querySelector("title")?.textContent || ""))) return true;
    }
    return !!item.querySelector("audio");
  }
  function readNote(item) {
    const button = item.matches('button,[role="button"]') ? item : item.querySelector('button,[role="button"]');
    if (!button) return null;
    const lines = (item.innerText || "").split("\n").map((s) => s.trim())
      .filter((s) => s && s !== "·" && s !== "•");
    if (NOTE_SELF.test(button.getAttribute("aria-label") || "") && !NOTE_SELF.test(lines.at(-1))) lines.push("Your note");
    if (!lines.length) return null;
    const name = clean(lines[lines.length - 1], 40);
    const you = NOTE_SELF.test(name);
    const music = isMusicNote(item);
    let body = lines.slice(0, -1);
    if (you && body.length === 1 && NOTE_PLACEHOLDER.test(body[0])) body = [];
    let text;
    if (music && body.length >= 2) {
      const song = `${body[0]} · ${body[1]}`;
      text = body.length > 2 ? `${body.slice(2).join(" ")} — ${song}` : song;
    } else text = body.join(" ");
    const img = item.querySelector("img");
    const src = img && /^https:\/\//.test(img.currentSrc || img.src) ? (img.currentSrc || img.src) : "";
    return { name: you ? "Your note" : name, text: clean(text, 120), you, img: src, music, button };
  }
  const noteItems = () => Array.from(notesTray()?.children || [], readNote).filter(Boolean);
  window.__treoNoteItems = noteItems;
  // While a note is open, Instagram moves its text into the viewer, leaving only the name in
  // the row: keep the last text we read so the note doesn't drop out of the sidebar.
  const lastNoteText = new Map(); // name -> { text, music }
  function openNoteDialog(name, dialogs = document.querySelectorAll('dialog[open],[role="dialog"]')) {
    for (const d of dialogs) {
      if (!d.getClientRects().length) continue;
      if ((d.innerText || "").split("\n").some((l) => l.trim() === name)) return d;
    }
    return null;
  }
  function scanNotes() {
    if (!/^\/direct\/inbox\/?$/.test(location.pathname)) return; // the row lives only on the inbox
    const tray = notesTray();
    if (!tray) return; // not loaded yet — leave the last snapshot in place
    const items = [], seen = new Set(), previous = new Map(lastNoteText);
    const dialogs = document.querySelectorAll('dialog[open],[role="dialog"]');
    lastNoteText.clear();
    for (const li of tray.children) {
      const info = readNote(li);
      if (!info || !info.name) continue;
      if (!info.you) {
        const d = openNoteDialog(info.name, dialogs);
        if (!info.text) {
          const prev = previous.get(info.name);
          if (!prev || !d) continue;
          Object.assign(info, prev);
        }
        lastNoteText.set(info.name, { text: info.text, music: info.music });
        info.playing = !!(d && Array.from(d.querySelectorAll("audio")).some((m) => !m.paused));
      }
      const key = info.you ? "\u0001you" : info.name + "\u0000" + info.text;
      if (seen.has(key)) continue;
      seen.add(key);
      items.push(info);
    }
    items.sort((a, b) => (b.you ? 1 : 0) - (a.you ? 1 : 0)); // stable: Instagram's order otherwise
    shareNotes(items.slice(0, 14));
  }
  // Media playing/stopping doesn't change the page, so rescan on those events too.
  ["play", "pause", "ended", "emptied"].forEach((t) => document.addEventListener(t, () => { try { scanNotes(); } catch (_) {} }, true));

  // Stop a note's song: close Instagram's note viewer (Escape is how Instagram closes it).
  window.__treoCloseNote = () => {
    try {
      for (const [name, note] of lastNoteText) {
        const dialog = note.music && openNoteDialog(name);
        const playing = dialog && Array.from(dialog.querySelectorAll("audio")).find((m) => !m.paused);
        if (!playing) continue;
        playing.pause();
        escapeKey(dialog);
        setTimeout(() => { try { scanNotes(); } catch (_) {} }, 400);
        break;
      }
    } catch (_) {}
  };

  const noteAvatars = new Map(); // img src -> data: URL (or "" once attempted)
  let lastNotesJson = "", noteAvatarBusy = false;
  function shareNotes(items) {
    const list = items.map((it) => ({
      name: it.name, text: it.text, you: !!it.you, music: !!it.music, playing: !!it.playing,
      avatar: it.img ? noteAvatars.get(it.img) || "" : "",
    }));
    const json = JSON.stringify(list);
    if (json !== lastNotesJson) { lastNotesJson = json; post({ type: "notes", items: list }); }
    if (noteAvatarBusy) return;
    const missing = items.filter((it) => it.img && !noteAvatars.has(it.img));
    if (!missing.length) return;
    noteAvatarBusy = true;
    (async () => {
      for (const it of missing) {
        if (noteAvatars.size >= 64) noteAvatars.delete(noteAvatars.keys().next().value);
        noteAvatars.set(it.img, await toDataUrl(it.img));
      }
      noteAvatarBusy = false;
      scanNotes(); // Don't replay stale note text when an avatar arrives late.
    })();
  }

  // ---------------------------------------------------------------- 3b. Note editor (driven by the sidebar)
  // The sidebar edits your note without showing Instagram's full-page editor: this tab (normally
  // the hidden one) drives Instagram's own editor — text box, "Add song" picker, Share — and
  // reports what it sees with { type: "noteEdit" } messages. Instagram does the posting.
  const NE_PROMPT = /^(share (a thought|a note)|what['’]?s (new|on your mind)|leave a note|add a note|write a note|your note)[.?!\s…]*$/i;
  const NE_NEW = /^(leave a new note|new note|change note|edit note|update note|replace note)$/i;
  const NE = { queue: Promise.resolve(), rows: [], seq: 0, editor: null, picker: null };
  const sleep = (t) => new Promise((r) => setTimeout(r, t));
  const shown = (n) => !!n && n.isConnected && n.getClientRects().length > 0;
  async function until(fn, ms = 5000) {
    const end = Date.now() + ms;
    for (;;) {
      let v = null;
      try { v = fn(); } catch (_) {}
      if (v) return v;
      if (Date.now() > end) return null;
      await sleep(120);
    }
  }
  function neEditor() {
    if (!/^\/direct\/inbox\/?$/.test(location.pathname)) return null;
    for (const e of document.querySelectorAll('[contenteditable][role="textbox"], textarea, input[type="text"]')) {
      if (e.readOnly || e.disabled || (!e.isContentEditable && e.hasAttribute("contenteditable")) || !shown(e)) continue;
      if (["aria-label", "placeholder", "aria-placeholder"].some((a) => NE_PROMPT.test((e.getAttribute(a) || "").trim()))) return e;
    }
    return null;
  }
  const neText = (ed) => String((ed.value ?? ed.innerText) || "").trim();
  const neLabels = (n) => [n.innerText, n.getAttribute("aria-label"), n.getAttribute("title"),
    n.querySelector("svg")?.getAttribute("aria-label"), n.querySelector("svg title")?.textContent]
    .filter(Boolean).map((s) => clean(s, 100));
  const neButton = (panel, re) => panel && Array.from(panel.querySelectorAll('button, [role="button"]')).find((b) =>
    shown(b) && [b.innerText, b.getAttribute("aria-label"), b.querySelector("svg")?.getAttribute("aria-label")].some((s) => s && re.test(s.trim())));
  const neShare = (panel) => neButton(panel, /^share$/i);
  const neRemove = (panel) => neButton(panel, /^remove (song|music)$/i);
  function nePanel(ed) {
    let box = ed;
    for (let i = 0; i < 16 && box && box.parentElement && box.parentElement !== document.body; i++) {
      box = box.parentElement;
      if (neShare(box) && (neButton(box, /^close$/i) || box.matches('dialog,[role="dialog"]'))) return box;
    }
    return null;
  }
  const MUSIC_ACTION = /^(?:(?:add|choose|pick|select|find|search for) (?:a )?)?(?:music|song|track)(?: to (?:your |this )?note)?[.…]*$/i;
  function neMusicButton(ed) {
    const stop = ed.closest('dialog,[role="dialog"]') || nePanel(ed) || ed.closest('main,[role="main"]');
    for (let box = ed.parentElement; box; box = box.parentElement) {
      if (box !== stop && box.querySelector('a[href^="/direct/t/"]')) break;
      for (const b of box.querySelectorAll('button,[role="button"],[tabindex="0"]')) {
        if (b === ed || b.contains(ed) || b.closest('nav, [role="navigation"]') ||
            !shown(b) || getComputedStyle(b).visibility !== "visible" || b.matches(':disabled,[aria-disabled="true"]')) continue;
        if (neLabels(b).some((label) => MUSIC_ACTION.test(label))) return b;
      }
      if (box === stop || box === document.body) break;
    }
    return null;
  }
  function neSearchInput(previous) {
    const inputs = Array.from(document.querySelectorAll('input:not([type="password"]),[role="searchbox"][contenteditable]'))
      .filter((i) => shown(i) && !i.disabled && !i.readOnly && getComputedStyle(i).visibility === "visible");
    const labels = (i) => [i.getAttribute("aria-label"), i.getAttribute("placeholder"), i.getAttribute("aria-placeholder")].filter(Boolean);
    const music = inputs.find((i) => labels(i).some((s) => /\bsearch\b.*\b(music|songs?|artists?|audio|tracks?)\b|\bmusic search\b/i.test(s)));
    if (music) return music;
    // The inbox also has a Search field. Accept a generic field only when the
    // picker opened it, or when a dialog labels it as a music search.
    return inputs.find((i) => {
      const panel = i.closest('dialog,[role="dialog"]');
      if (!panel || !labels(i).some((s) => /^search[.\s…]*$/i.test(s))) return false;
      return i === NE.picker || (previous && !previous.has(i)) || /music|songs?/i.test(panel.getAttribute("aria-label") || panel.querySelector("h1,h2,h3,[role=heading]")?.textContent || "");
    }) || null;
  }
  // The visible view can use the same controls as the sidebar without needing
  // the background tab, a Share button, or a particular audience label.
  let nativeNotes = false;
  window.__treoNoteControls = {
    musicButton: neMusicButton, search: neSearchInput,
    reveal() {
      if (ROLE !== "main" || !/^\/direct\/inbox\/?$/.test(location.pathname)) return;
      nativeNotes = true;
      for (const el of document.querySelectorAll("[data-treo-off]")) el.removeAttribute("data-treo-off");
    },
  };
  // The song attached in the editor: the sound-wave icon's block (title, artist).
  function neSong(panel, ed) {
    if (!neRemove(panel)) return null;
    for (const t of panel.querySelectorAll("svg title")) {
      if (!/sound ?waves?/i.test(t.textContent || "")) continue;
      let box = t.parentElement;
      // The song block shares a container with the text box; song and artist come first.
      for (let i = 0; i < 6 && box && box !== panel; i++, box = box.parentElement) {
        const typed = ed ? clean(neText(ed), 200) : "";
        const lines = (box.innerText || "").split("\n").map((l) => l.trim())
          .filter((l) => l && l !== typed && !NE_PROMPT.test(l));
        if (lines.length >= 2) return { title: clean(lines[0], 80), artist: clean(lines[1], 80) };
      }
    }
    return { title: "Song", artist: "" };
  }
  // A real press: Instagram's song rows ignore a bare click().
  function press(el) {
    const b = el.getBoundingClientRect();
    const x = b.left + Math.min(60, b.width / 2), y = b.top + b.height / 2;
    const hit = document.elementFromPoint(x, y);
    const target = hit && el.contains(hit) ? hit : el;
    const o = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, pointerId: 1, pointerType: "mouse", isPrimary: true, view: window };
    target.dispatchEvent(new PointerEvent("pointerover", o));
    target.dispatchEvent(new PointerEvent("pointerdown", Object.assign({}, o, { buttons: 1 })));
    target.dispatchEvent(new MouseEvent("mousedown", Object.assign({}, o, { buttons: 1 })));
    target.dispatchEvent(new PointerEvent("pointerup", o));
    target.dispatchEvent(new MouseEvent("mouseup", o));
    target.dispatchEvent(new MouseEvent("click", o));
  }
  function escapeKey(target) {
    (target || document).dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", code: "Escape", keyCode: 27, which: 27, bubbles: true }));
  }
  function neState(extra) {
    const ed = neEditor(), panel = ed && nePanel(ed);
    const audience = panel && Array.from(panel.querySelectorAll('button,[role="button"]'))
      .filter(shown).flatMap((b) => [b.innerText, b.getAttribute("aria-label")])
      .map((s) => clean(s, 80)).find((t) => /^(?:shared? with[:\s]+)?(close friends|friends|followers you follow back|mutual followers)$/i.test(t));
    return Object.assign({
      open: !!panel,
      text: ed ? neText(ed).slice(0, 200) : "",
      song: panel ? neSong(panel, ed) : null,
      audience: audience ? clean(audience, 80) : "",
    }, extra || {});
  }
  const nePost = (cmd, o) => post(Object.assign({ type: "noteEdit", request: cmd.request }, o));

  async function neOpen(cmd) {
    let ed = neEditor();
    if (ed && NE.editor === ed && nePanel(ed)) return ed;
    if (ed) throw new Error("Finish the note already open in Instagram.");
    if (!/^\/direct\/inbox\/?$/.test(location.pathname)) throw new Error("Instagram is still loading Messages — try again in a moment");
    const btn = await until(() => noteItems().find((n) => n.you)?.button, 3000);
    if (cmd.seq !== NE.seq) return;
    if (!btn) throw new Error("Instagram hasn’t shown Notes in your inbox. Try the mobile app.");
    if (Array.from(document.querySelectorAll('dialog[open],[role="dialog"]')).some(shown)) throw new Error("Close the open dialog in Messages first.");
    btn.click();
    let triedAgain = false;
    ed = await until(() => {
      const e = neEditor();
      if (e && nePanel(e)) return e;
      // With a note already up, Instagram first shows it with a "Leave a new note" style button.
      const again = Array.from(document.querySelectorAll('[role="dialog"] [role="button"], [role="dialog"] button'))
        .find((b) => shown(b) && NE_NEW.test((b.innerText || b.getAttribute("aria-label") || "").trim()));
      if (again && !triedAgain && cmd.seq === NE.seq) { triedAgain = true; again.click(); }
      return null;
    }, 6000);
    if (!ed) throw new Error("Instagram didn't open its note editor — try again");
    NE.editor = ed;
    return ed;
  }
  async function neOpenPicker(ed) {
    let input = neSearchInput();
    if (input && input === NE.picker) return input;
    if (input || neEditor() !== ed) throw new Error("Reopen the note editor before choosing a song.");
    const add = neMusicButton(ed);
    if (!add) throw new Error("Instagram's Add song button isn't available");
    const previous = new Set(document.querySelectorAll("input,[role=searchbox]"));
    add.click();
    input = await until(() => neSearchInput(previous), 5000);
    if (!input) throw new Error("Instagram's song search didn't open");
    if (!(input instanceof HTMLInputElement)) throw new Error("Use Add a song to search directly in Instagram.");
    NE.picker = input;
    return input;
  }
  function neRows(input) {
    const dlg = input.closest('dialog,[role="dialog"]') || nePanel(NE.editor);
    if (!dlg) return [];
    return Array.from(dlg.querySelectorAll('button,[role="button"]')).filter((r) => {
      if (!shown(r) || !r.querySelector("img")) return false;
      const h = r.getBoundingClientRect().height;
      return h >= 40 && h <= 100 && /·/.test(r.innerText || "");
    });
  }
  function rowInfoSong(r) {
    const lines = (r.innerText || "").split("\n").map((l) => l.trim()).filter(Boolean);
    const meta = (lines[1] || "").split(" · ").map((x) => x.trim());
    const dur = meta.length > 1 && /^\d+:\d\d$/.test(meta[meta.length - 1]) ? meta[meta.length - 1] : "";
    const img = r.querySelector("img");
    return { title: clean(lines[0], 80), artist: clean(meta[0], 80), dur, img: img ? img.currentSrc || img.src : "" };
  }
  const coverCache = new Map();
  async function cover(src) {
    if (!src || !/^https:\/\//.test(src)) return "";
    if (!coverCache.has(src)) {
      const data = await toDataUrl(src);
      if (coverCache.size >= 64) coverCache.delete(coverCache.keys().next().value);
      coverCache.set(src, data);
    }
    return coverCache.get(src) || "";
  }
  async function neSearch(cmd) {
    const q = String(cmd.q || "");
    const input = await neOpenPicker(NE.editor);
    if (cmd.seq !== NE.seq) return;
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
    const before = neRows(input).map((r) => r.innerText).join("|");
    const changed = input.value !== q;
    if (input.value !== q) {
      input.focus();
      setter.call(input, q);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    }
    // Wait for the list to settle (results arrive in a burst after typing).
    let last = "", stable = 0;
    for (let i = 0; i < 30 && stable < 3; i++) {
      await sleep(150);
      if (cmd.seq !== NE.seq) return; // a newer search replaced this one
      const sig = neRows(input).map((r) => r.innerText).join("|");
      if (changed && sig === before && i < 8) continue;
      stable = sig && sig === last ? stable + 1 : 0;
      last = sig;
    }
    NE.rows = neRows(input).slice(0, 12).map((node) => ({ node, label: node.innerText }));
    const songs = NE.rows.map((r) => rowInfoSong(r.node));
    const result = (covers) => nePost(cmd, { q, songs: songs.map((s, i) => ({ title: s.title, artist: s.artist, dur: s.dur, cover: covers[i] || "" })) });
    result([]);
    // Loading thumbnails should never delay the next command or replace a newer result.
    Promise.all(songs.map((s) => cover(s.img))).then((covers) => {
      if (cmd.seq === NE.seq && covers.some(Boolean)) result(covers);
    }).catch(() => {});
  }
  async function nePick(i) {
    const item = NE.rows[i], row = item?.node;
    if (!row || !shown(row) || row.innerText !== item.label || !NE.picker || neSearchInput() !== NE.picker) throw new Error("That list changed — search again");
    // Instagram's picker: the first click selects (and previews) a song, pressing the selected
    // song again adds it to the note.
    const selected = () => Array.from(row.querySelectorAll("svg title")).some((t) => /sound ?waves?/i.test(t.textContent || ""));
    const added = () => { const e = neEditor(); return e && !neSearchInput() && neSong(nePanel(e), e) ? e : null; };
    if (!selected()) { row.click(); await until(() => selected() || added(), 2500); }
    if (!added() && shown(row) && neSearchInput()) press(row);
    const ed = await until(added, 3000);
    if (!ed) throw new Error("Instagram didn't add that song — try another");
    NE.picker = null;
    NE.editor = ed;
    NE.rows = [];
  }
  async function neClosePicker() {
    const input = neSearchInput();
    if (!input || input !== NE.picker) return;
    NE.picker = null;
    escapeKey(input);
    if (await until(() => !neSearchInput(), 1500)) return;
    // Fallback: click outside the picker.
    const dlg = input.closest('[role="dialog"]');
    const ed = neEditor();
    if (dlg && ed && ed === NE.editor) press(ed);
    if (!await until(() => !neSearchInput(), 1500)) throw new Error("Instagram’s song picker is still open.");
  }
  function setNoteText(ed, text) {
    ed.focus();
    if (!ed.isContentEditable) {
      const proto = ed.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
      Object.getOwnPropertyDescriptor(proto, "value").set.call(ed, text);
      ed.dispatchEvent(new Event("input", { bubbles: true }));
      return;
    }
    const sel = window.getSelection();
    sel.selectAllChildren(ed);
    if (text) document.execCommand("insertText", false, text);
    else document.execCommand("delete");
  }
  async function neShareNote(cmd) {
    const text = String(cmd.text || "").trim();
    if (Array.from(text).length > 60 || (!text && !cmd.song)) throw new Error("Use up to 60 characters or add a song.");
    const ed = neEditor();
    if (!ed || ed !== NE.editor || neSearchInput()) throw new Error("Reopen the editor before sharing.");
    if (neText(ed) !== text) setNoteText(ed, text);
    await sleep(300);
    if (cmd.seq !== NE.seq) return;
    if (neEditor() !== ed || neText(ed) !== text) throw new Error("Instagram didn’t accept that text. Try a shorter note.");
    const state = neState();
    if (!state.audience || state.audience !== cmd.audience) throw new Error("Check your audience in Instagram before sharing.");
    if ((state.song?.title || "") !== cmd.song) throw new Error("The selected song changed. Review it first.");
    const share = neShare(nePanel(ed));
    if (!share || share.matches(':disabled,[aria-disabled="true"]')) throw new Error("Instagram hasn’t enabled Share.");
    const mine = () => noteItems().find((n) => n.you);
    const before = mine()?.text;
    share.click();
    const confirmed = await until(() => {
      if (neEditor()) return false;
      const updated = mine();
      if (!updated || updated.text === before || updated.music !== !!cmd.song) return false;
      const expected = clean(text, 120);
      return cmd.song ? updated.text.includes(cmd.song) && updated.text.startsWith(expected) : updated.text === expected;
    }, 8000);
    if (!confirmed) throw new Error("Couldn’t confirm sharing. Check your note in Messages before trying again.");
    NE.editor = null;
    nePost(cmd, { shared: true, open: false });
    scanNotes();
  }
  async function neClose() {
    if (!NE.editor) return;
    await neClosePicker();
    const ed = neEditor();
    if (ed && ed === NE.editor) {
      const close = neButton(nePanel(ed), /^close$/i);
      if (close) close.click();
      else escapeKey(ed);
      await until(() => !neEditor(), 2000);
    }
    NE.editor = null;
    NE.rows = [];
  }

  async function neRun(cmd) {
    const op = cmd && cmd.op;
    try {
      if (op === "close") { await neClose(); return; }
      if (cmd.seq !== NE.seq) return;
      if (op === "open") { await neOpen(cmd); if (cmd.seq === NE.seq) nePost(cmd, neState({ ready: true })); }
      else if (!NE.editor) throw new Error("Reopen the note editor first.");
      else if (op === "search") await neSearch(cmd);
      else if (op === "pick") { await nePick(cmd.i | 0); nePost(cmd, neState({ picked: true })); }
      else if (op === "closePicker") { await neClosePicker(); NE.rows = []; nePost(cmd, neState()); }
      else if (op === "removeSong") {
        const rm = neRemove(nePanel(NE.editor));
        if (rm) rm.click();
        if (!await until(() => { const e = neEditor(); return e && !neSong(nePanel(e), e); }, 2000)) throw new Error("Instagram didn’t remove the song.");
        nePost(cmd, neState());
      }
      else if (op === "share") await neShareNote(cmd);
    } catch (e) {
      nePost(cmd, neState({ error: clean(e && e.message, 160) || "Something went wrong" }));
    }
  }
  window.__treoNoteEdit = (cmd) => {
    if (!cmd || typeof cmd !== "object") return;
    const next = { ...cmd, seq: ++NE.seq };
    NE.queue = NE.queue.then(() => neRun(next)).catch(() => {});
  };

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
  const cachedHideNav = readJson(LOOK_KEY)?.hideNav;
  let hideNav = typeof cachedHideNav === "boolean" ? cachedHideNav : window.__TREO_HIDE_NAV !== false;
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
    // A note viewer or its music picker can be rendered inside this column.
    // Leave the native inbox usable until the next navigation.
    if (!/^\/direct\/inbox\/?$/.test(location.pathname)) nativeNotes = false;
    if (!nativeNotes && /^\/direct\//.test(location.pathname) && !document.querySelector(`[${OFF}]`)) {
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

  let lastHref = "", lastChat = "", lastLogged = null, lastCount = null, lastTheme = "", lastProfile = "", lastTitle = "";
  function report() {
    const chat = ROLE === "main" ? chatGuess() : "";
    const li = loggedIn();
    const theme = ROLE === "main" ? pageTheme() : "";
    const title = ROLE === "main" ? clean(document.title, 120) : "";
    if (ROLE === "main" && !profilePath) profilePath = findProfile(document);
    if (ROLE === "main" && lastHref && location.href !== lastHref) setTimeout(() => { try { layoutReport(); } catch (_) {} }, 3000);
    if (location.href !== lastHref || chat !== lastChat || li !== lastLogged || theme !== lastTheme || profilePath !== lastProfile || title !== lastTitle) {
      lastHref = location.href; lastChat = chat; lastLogged = li; lastTheme = theme; lastProfile = profilePath; lastTitle = title;
      post({ type: "page", path: location.pathname, chat, loggedIn: li, theme, profile: profilePath, title });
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
  let chatRequest = 0;
  window.__treoOpenChat = async (name, preview) => {
    const request = ++chatRequest;
    if (!/^\/direct\//.test(location.pathname)) window.__treoGo("/direct/inbox/");
    for (let i = 0; i < 60; i++) {
      if (request !== chatRequest || !/^\/direct\//.test(location.pathname)) return false;
      const rows = collectRows();
      const matches = rows.filter(r => r.name === name);
      const row = matches.length === 1 ? matches[0] : preview && matches.find(r => r.preview === preview);
      if (row) { (row.el.querySelector("img") || row.el).click(); return true; }
      await new Promise((res) => setTimeout(res, 200));
    }
    if (request === chatRequest) window.__treoToast?.("Couldn’t find that conversation. Try searching Messages.");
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

  let queued = 0;
  function tick() {
    clearTimeout(queued);
    queued = 0;
    try { scanCall(); } catch (_) {}
    // Both tabs watch the chat list: the hidden one always, the visible one on Messages pages.
    try { scanInbox(); } catch (_) {}
    try { scanNotes(); } catch (_) {}
    try { if (ROLE === "main") applyLayout(); } catch (_) {}
    try { keepTheme(); } catch (_) {}
    try { report(); } catch (_) {}
  }
  const schedule = () => { if (!queued) queued = setTimeout(tick, 450); };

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
