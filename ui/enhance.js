// Treogram page enhancements for the main Instagram view (docs/v2-spec.md, "Main Instagram page").
// Injected after ui/themes.js and ui/instagram.js, at document creation. Only the visible
// ("main") view gets them. Everything Treogram draws lives in one closed shadow root on
// <treo-ui>, so Instagram's CSS can't reach it and it can't break Instagram.
//
// Hub → page:  __treoApply(look), __treoPalette.open(items) / .close(), __treoToast(text),
//              __treoMedia("toggle" | "pause"), __treoRun("pip" | "emoji" | "media" | "bookmark" | "notes")
// Page → hub:  action{id}, bookmark{path,title}, openExternal{url}, palette{pick:{kind,value}},
//              paletteQuery{q}
(() => {
  "use strict";
  if (window.top !== window) return;
  if (location.protocol !== "file:" && !/(^|\.)instagram\.com$/i.test(location.hostname)
      && location.hostname !== "localhost" && location.hostname !== "127.0.0.1") return;
  if (window.__TREO_ROLE !== "main") return;
  if (window.__treoEnhanced) return;
  window.__treoEnhanced = true;

  // ================================================================ basics
  const LOOK_KEY = "treogram-look";
  const DRAFT_PREFIX = "treogram-draft:";
  const PICKS_KEY = "treogram-palette-recent";
  const EMOJI_KEY = "treogram-emoji-recent";
  const SPEED_KEY = "treogram-video-speed";
  const VOLUME_KEY = "treogram-video-volume";
  const NOTES_REQUEST_KEY = "treogram-open-notes";

  let errors = 0;
  const oops = (e) => { if (errors++ < 10) { try { console.warn("[treogram]", e); } catch (_) {} } };
  // Every handler we hand to the page goes through this: nothing may throw into Instagram.
  const safe = (fn) => function () { try { return fn.apply(this, arguments); } catch (e) { oops(e); } };
  const post = (o) => { try { window.ipc.postMessage(JSON.stringify(Object.assign({ role: "main" }, o))); } catch (_) {} };
  const mkStore = (get) => ({
    get(k) { try { return get().getItem(k); } catch (_) { return null; } },
    set(k, v) { try { get().setItem(k, v); return true; } catch (_) { return false; } },
    del(k) { try { get().removeItem(k); } catch (_) {} },
    json(k, d) { try { const v = get().getItem(k); return v ? JSON.parse(v) : d; } catch (_) { return d; } },
  });
  const ls = mkStore(() => window.localStorage);
  const ss = mkStore(() => window.sessionStorage);
  const clamp = (n, a, b) => Math.min(b, Math.max(a, n));
  const now = () => Date.now();
  const on = (t, ev, fn, opt) => t.addEventListener(ev, safe(fn), opt);
  const HEX_RE = /^#([0-9a-f]{3}|[0-9a-f]{4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
  const DIRECT_T = /^\/direct\/t\//;

  // ================================================================ the look
  const ACTION_LABELS = {
    palette: "Command palette", settings: "Open settings", search: "Search Instagram",
    feed: "Tune feed and manage blocks", agents: "Open AI tools and Meta", alerts: "Open notification center",
    focus: "Toggle Focus mode", messagesOnly: "Toggle Messages-only mode", bookmark: "Bookmark this page",
    pip: "Picture in picture", emoji: "Emoji picker", sidebar: "Compact / expanded sidebar",
    dnd: "Cycle who can reach you", media: "Play / pause video", home: "Go to Home", reels: "Go to Reels",
    explore: "Go to Explore", inbox: "Go to Messages", profile: "Go to your profile", theme: "Next theme",
  };
  const ACTION_IDS = Object.keys(ACTION_LABELS);
  const IN_PAGE = new Set(["palette", "pip", "emoji", "media", "bookmark", "notes", "noteMusic", "noteEmoji", "copyNote", "copyChatForPhone"]);
  const DEFAULT_KEYS = {
    "Ctrl+K": "palette", "Ctrl+,": "settings", "Ctrl+Shift+K": "search", "Ctrl+Shift+F": "focus",
    "Ctrl+Shift+M": "messagesOnly", "Ctrl+D": "bookmark", "Ctrl+Shift+P": "pip", "Ctrl+E": "emoji",
    "Ctrl+B": "sidebar", "Ctrl+Shift+D": "dnd", "Ctrl+Shift+Space": "media", "Alt+1": "home",
    "Alt+2": "reels", "Alt+3": "explore", "Alt+4": "inbox", "Alt+5": "profile", "Ctrl+Shift+T": "theme",
  };
  const MENU_IDS = ["copy", "paste", "save", "copyLink", "openBrowser", "bookmark", "pip", "speed", "emoji", "copyImage", "reload"];
  const DEFAULT_MENU = ["copy", "paste", "save", "copyLink", "openBrowser", "bookmark", "pip", "emoji"];
  const DEFAULT_FONT = "\"Segoe UI Variable Text\",\"Segoe UI\",system-ui,sans-serif";
  const IMG_RE = /^data:image\/(png|jpe?g|webp|gif);base64,[A-Za-z0-9+/=]+$/;

  const bool = (v, d) => (typeof v === "boolean" ? v : d);
  const num = (v, d, a, b) => (typeof v === "number" && isFinite(v) ? clamp(v, a, b) : d);
  const cssSafe = (s) => String(s || "").replace(/[;{}<>\\]/g, "").slice(0, 400);

  // Keys come as { combo: actionId } (the look). The config's { actionId: combo } is accepted too.
  function normKeys(k) {
    const out = {};
    for (const [a, b] of Object.entries(k || {})) {
      if (typeof a !== "string" || typeof b !== "string" || !a || !b) continue;
      if (ACTION_IDS.includes(a) && !ACTION_IDS.includes(b)) out[b] = a;
      else out[a] = b;
    }
    return out;
  }

  function normLook(l) {
    l = l && typeof l === "object" ? l : {};
    if ((l.themeId === "blood" || l.theme?.id === "blood") && !window.TREO_BLOOD?.active()) {
      l = { ...l, themeId: "instagram", theme: null };
    }
    const cb = l.chatBg && typeof l.chatBg === "object" ? l.chatBg : {};
    const img = typeof cb.image === "string" ? cb.image.replace(/\s+/g, "") : "";
    return {
      themeId: typeof l.themeId === "string" ? l.themeId : "instagram",
      theme: l.theme && typeof l.theme === "object" ? l.theme : null,
      font: typeof l.font === "string" ? l.font : "system",
      fontStack: cssSafe(l.fontStack) || DEFAULT_FONT,
      fontEverywhere: bool(l.fontEverywhere, false),
      density: ["compact", "comfortable", "spacious"].includes(l.density) ? l.density : "comfortable",
      radius: num(l.radius, 6, 0, 14),
      uiScale: num(l.uiScale, 100, 80, 150),
      reducedMotion: bool(l.reducedMotion, false),
      colorblind: ["deuteranopia", "protanopia", "tritanopia"].includes(l.colorblind) ? l.colorblind : "none",
      highContrast: bool(l.highContrast, false),
      underlineLinks: bool(l.underlineLinks, false),
      chatBg: {
        kind: ["none", "color", "pattern", "image"].includes(cb.kind) ? cb.kind : "none",
        value: typeof cb.value === "string" ? cb.value : "",
        dim: num(cb.dim, 30, 0, 80),
        image: IMG_RE.test(img) ? img : null,
      },
      focusMode: bool(l.focusMode, false),
      messagesOnly: bool(l.messagesOnly, false),
      hideNav: bool(l.hideNav, true),
      drafts: bool(l.drafts, true),
      customMenu: bool(l.customMenu, true),
      menuItems: Array.isArray(l.menuItems) ? l.menuItems.filter((m) => MENU_IDS.includes(m)) : DEFAULT_MENU.slice(),
      videoControls: bool(l.videoControls, true),
      videoSpeed: num(l.videoSpeed, 100, 50, 200),
      keys: normKeys(l.keys && typeof l.keys === "object" ? l.keys : DEFAULT_KEYS),
    };
  }

  const savedLook = ls.json(LOOK_KEY, null);
  let look = normLook(savedLook?.themeId === "blood" && !window.TREO_BLOOD?.active() ? window.__TREO_LOOK : savedLook || window.__TREO_LOOK);
  let keyMap = new Map(), comboFor = new Map();
  function rebuildKeys() {
    keyMap = new Map(); comboFor = new Map();
    for (const [combo, id] of Object.entries(look.keys)) {
      keyMap.set(combo.toLowerCase(), id);
      if (!comboFor.has(id)) comboFor.set(id, combo);
    }
  }

  // ================================================================ colours
  const PKEYS = ["bg", "surface", "hi", "btn", "press", "sep", "text", "sub", "dim", "accent", "accent2", "bubble"];
  // Instagram-like neutrals for when the theme is "follow Instagram".
  const NEUTRAL = {
    dark: { mode: "dark", bg: "#000000", surface: "#262626", hi: "#363636", btn: "#363636", press: "#4a4a4a", sep: "#363636",
      text: "#f5f5f5", sub: "#a8a8a8", dim: "#737373", accent: "#0095f6", accent2: "#1877f2", bubble: "#262626" },
    light: { mode: "light", bg: "#ffffff", surface: "#ffffff", hi: "#efefef", btn: "#efefef", press: "#dbdbdb", sep: "#dbdbdb",
      text: "#000000", sub: "#737373", dim: "#a8a8a8", accent: "#0095f6", accent2: "#1877f2", bubble: "#efefef" },
  };
  function hexRgb(h) {
    h = String(h).replace("#", "");
    if (h.length <= 4) h = h.slice(0, 3).replace(/./g, "$&$&");
    const n = parseInt(h.slice(0, 6), 16) || 0;
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  }
  const toHex = (a) => "#" + a.map((v) => clamp(Math.round(v), 0, 255).toString(16).padStart(2, "0")).join("");
  const mix = (a, b, t) => { const x = hexRgb(a), y = hexRgb(b); return toHex(x.map((v, i) => v + (y[i] - v) * t)); };
  const trip = (h) => hexRgb(h).join(", ");

  // Instagram's own light/dark: its class on the root (or a top wrapper), else the OS setting.
  function igDark() {
    for (const el of [document.documentElement, document.body]) {
      if (!el) continue;
      const c = el.classList;
      if (c.contains("__ig-dark-mode") || c.contains("__fb-dark-mode")) return true;
      if (c.contains("__ig-light-mode") || c.contains("__fb-light-mode")) return false;
    }
    const w = document.querySelector(".__ig-dark-mode, .__ig-light-mode, .__fb-dark-mode, .__fb-light-mode");
    if (w) return /dark-mode/.test(w.getAttribute("class") || "");
    try { return matchMedia("(prefers-color-scheme: dark)").matches; } catch (_) { return false; }
  }

  // The palette Treogram's own UI uses right now.
  function pal() {
    const t = look.theme;
    if (t) {
      const src = Object.assign({}, t, t.colors && typeof t.colors === "object" ? t.colors : {});
      if (HEX_RE.test(String(src.bg || ""))) {
        const base = NEUTRAL[src.mode === "light" ? "light" : "dark"];
        const o = { mode: base.mode, themed: true };
        if (HEX_RE.test(src.link || "")) o.link = src.link;
        for (const k of PKEYS) o[k] = HEX_RE.test(String(src[k] || "")) ? src[k] : base[k];
        return o;
      }
    }
    return Object.assign({ themed: false }, NEUTRAL[igDark() ? "dark" : "light"]);
  }

  const CB = {
    none: ["#ed4956", "#2fa36b", "#f0a400"],
    deuteranopia: ["#d55e00", "#0072b2", "#e69f00"],
    protanopia: ["#d55e00", "#0072b2", "#e69f00"],
    tritanopia: ["#d81b60", "#009e73", "#ffb000"],
  };
  function uiVarsCss() {
    const p = pal(), hc = look.highContrast;
    const [danger, ok, warn] = CB[look.colorblind] || CB.none;
    const pad = { compact: 6, comfortable: 10, spacious: 14 }[look.density];
    const row = { compact: 34, comfortable: 42, spacious: 50 }[look.density];
    return `:host{--bg:${p.bg};--elev:${p.surface};--hi:${p.hi};--btn:${p.btn};--press:${p.press};`
      + `--sep:${hc ? mix(p.sep, p.text, 0.5) : p.sep};--text:${p.text};--sub:${hc ? mix(p.sub, p.text, 0.5) : p.sub};`
      + `--dim:${hc ? mix(p.dim, p.text, 0.4) : p.dim};--accent:${p.accent};--accent2:${p.accent2};--link:${p.link || p.accent};--bubble:${p.bubble};`
      + `--danger:${danger};--ok:${ok};--warn:${warn};--radius:${look.radius}px;--font:${look.fontStack};`
      + `--pad:${pad}px;--row:${Math.round(row * 0.86)}px;--fs:${(13 * look.uiScale / 100).toFixed(2)}px;`
      + `--hcw:${hc ? 2 : 1}px;--shadow:${p.mode === "dark" ? "rgba(0,0,0,.55)" : "rgba(0,0,0,.14)"};color-scheme:${p.mode}}`;
  }

  // ================================================================ styles in the page itself
  const docStyle = document.createElement("style");
  docStyle.id = "treo-enhance";
  const CHATBG = "data-treo-chatbg";
  const PATTERNS = {
    dots: (s) => [`radial-gradient(${s} 1.2px,transparent 1.8px) 0 0/18px 18px`],
    grid: (s) => [`linear-gradient(${s} 1px,transparent 1px) 0 0/22px 22px`, `linear-gradient(90deg,${s} 1px,transparent 1px) 0 0/22px 22px`],
    diagonal: (s) => [`repeating-linear-gradient(45deg,${s} 0 1px,transparent 1px 12px)`],
    waves: (s) => [`radial-gradient(circle at 100% 50%,transparent 9px,${s} 10px,${s} 11px,transparent 12px) 0 0/24px 24px`,
      `radial-gradient(circle at 0 50%,transparent 9px,${s} 10px,${s} 11px,transparent 12px) 12px 12px/24px 24px`],
    paper: (s) => [`linear-gradient(${s} 1px,transparent 1px) 0 0/100% 28px`],
  };

  function chatBgCss() {
    const c = look.chatBg;
    if (c.kind === "none") return "";
    const p = pal();
    let layers = [], colour = p.bg;
    if (c.kind === "color") { if (!HEX_RE.test(c.value)) return ""; colour = c.value; }
    else if (c.kind === "pattern") layers = (PATTERNS[c.value] || PATTERNS.dots)(look.highContrast ? mix(p.sep, p.text, 0.3) : p.sep);
    else if (c.kind === "image") { if (!c.image) return ""; layers = [`url("${c.image}") center/cover no-repeat`]; }
    const [r, g, b] = hexRgb(p.bg), d = (c.dim / 100).toFixed(2);
    const all = (+d > 0 ? [`linear-gradient(rgba(${r},${g},${b},${d}),rgba(${r},${g},${b},${d}))`] : []).concat(layers, [colour]);
    return `[${CHATBG}]{background:${all.join(",")}!important}`;
  }

  function docCss() {
    // Instagram's endless lists in pop-ups (e.g. the Notes song picker) end in a loading row.
    // Chromium's scroll anchoring locks onto it, so every loaded batch scrolls the list down
    // again and loads the next one, forever. Lists inside pop-ups don't need anchoring.
    let css = "[role=\"dialog\"] *{overflow-anchor:none!important}";
    if (look.fontEverywhere) css += `html body,html body :not(code):not(pre):not(kbd):not(samp){font-family:${look.fontStack}!important}`;
    if (look.reducedMotion) css += "*,*::before,*::after{animation:none!important;transition:none!important;scroll-behavior:auto!important}";
    if (look.underlineLinks) css += "main a,[role=\"main\"] a,[role=\"dialog\"] a,article a{text-decoration:underline!important;text-underline-offset:2px}";
    const p = pal();
    if (look.highContrast && p.themed) {
      const sep = mix(p.sep, p.text, 0.45), sub = mix(p.sub, p.text, 0.5), dim = mix(p.dim, p.text, 0.4);
      css += `html:root,body:not(#treo),[data-treo-th]:not(#treo){--ig-separator:${trip(sep)}!important;--ig-elevated-separator:${trip(sep)}!important;`
        + `--ig-tablist-border:${trip(sep)}!important;--ig-secondary-text:${trip(sub)}!important;--ig-secondary-icon:${trip(sub)}!important;`
        + `--ig-tertiary-text:${trip(dim)}!important;--ig-tertiary-icon:${trip(dim)}!important;--divider:${sep}!important;`
        + `--media-outer-border:${sep}!important;--secondary-text:${sub}!important;--secondary-icon:${sub}!important;--placeholder-text:${dim}!important}`;
    }
    if (look.focusMode || look.messagesOnly) {
      css += "a[href=\"/reels\"],a[href^=\"/reels/\"],a[href^=\"/reel/\"],a[href$=\"/reels/\"],a[href=\"/explore\"],"
        + "a[href^=\"/explore/\"]:not([href^=\"/explore/search/keyword\"]),a[href^=\"https://www.instagram.com/reels/\"],"
        + "a[href^=\"https://www.instagram.com/reel/\"],a[href^=\"https://www.instagram.com/explore/\"]:not([href^=\"https://www.instagram.com/explore/search/keyword\"]){display:none!important}";
    }
    return css + chatBgCss();
  }
  function attachDocStyle() {
    const root = document.documentElement;
    if (root && !docStyle.isConnected) root.appendChild(docStyle);
  }
  let lastDocCss = null;
  function refreshDocStyle() {
    const css = docCss();
    if (css !== lastDocCss) { docStyle.textContent = css; lastDocCss = css; }
    attachDocStyle();
  }

  // ================================================================ icons (line, 1.75px)
  const ICONS = {
    save: '<path d="M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4"/>',
    full: '<path d="M4 9V4h5m6 0h5v5M4 15v5h5m6 0h5v-5"/>',
    play: "<path d=\"M7 4.5v15l12.5-7.5z\"/>",
    pause: "<path d=\"M8 5v14M16 5v14\"/>",
    loop: "<path d=\"M17 2.5l3 3-3 3\"/><path d=\"M4 11.5v-2a4 4 0 0 1 4-4h12\"/><path d=\"M7 21.5l-3-3 3-3\"/><path d=\"M20 12.5v2a4 4 0 0 1-4 4H4\"/>",
    vol: "<path d=\"M11 5L6 9H3v6h3l5 4z\"/><path d=\"M15.5 8.5a5 5 0 0 1 0 7\"/><path d=\"M18.5 5.5a9 9 0 0 1 0 13\"/>",
    mute: "<path d=\"M11 5L6 9H3v6h3l5 4z\"/><path d=\"M22 9l-6 6M16 9l6 6\"/>",
    pip: "<rect x=\"3\" y=\"5\" width=\"18\" height=\"14\" rx=\"2\"/><rect x=\"12\" y=\"12\" width=\"6.5\" height=\"4.5\" rx=\"1\"/>",
    search: "<circle cx=\"11\" cy=\"11\" r=\"7\"/><path d=\"M20 20l-3.5-3.5\"/>",
    copy: "<rect x=\"9\" y=\"9\" width=\"11\" height=\"11\" rx=\"2\"/><path d=\"M5 15V6a2 2 0 0 1 2-2h8\"/>",
    paste: "<rect x=\"5\" y=\"4.5\" width=\"14\" height=\"16\" rx=\"2\"/><path d=\"M9 4.5V3h6v1.5\"/><path d=\"M9 11h6M9 15h4\"/>",
    link: "<path d=\"M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1\"/><path d=\"M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1\"/>",
    external: "<path d=\"M14 4h6v6\"/><path d=\"M20 4l-9 9\"/><path d=\"M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5\"/>",
    bookmark: "<path d=\"M6.5 3.5h11v17l-5.5-4-5.5 4z\"/>",
    speed: "<path d=\"M12 14l4-4\"/><path d=\"M3.5 18a9 9 0 1 1 17 0\"/>",
    emoji: "<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M8.5 14.5a4 4 0 0 0 7 0\"/><path d=\"M9 9.5h.01M15 9.5h.01\"/>",
    image: "<rect x=\"3\" y=\"4\" width=\"18\" height=\"16\" rx=\"2\"/><circle cx=\"9\" cy=\"10\" r=\"2\"/><path d=\"M21 16l-5-5-9 9\"/>",
    reload: "<path d=\"M20 12a8 8 0 1 1-2.3-5.6\"/><path d=\"M20 4v5h-5\"/>",
    chevron: "<path d=\"M9 6l6 6-6 6\"/>",
    check: "<path d=\"M5 12.5l4.5 4.5L19 7.5\"/>",
    go: "<path d=\"M5 12h14M13 6l6 6-6 6\"/>",
    chat: "<path d=\"M4 5h16v11H9l-5 4z\"/>",
    command: "<path d=\"M4.5 17l6-5-6-5\"/><path d=\"M12.5 18.5h7\"/>",
    theme: "<path d=\"M12 3.5s6 6.3 6 10.5a6 6 0 0 1-12 0c0-4.2 6-10.5 6-10.5z\"/>",
    account: "<circle cx=\"12\" cy=\"8\" r=\"4\"/><path d=\"M4 21a8 8 0 0 1 16 0\"/>",
    recent: "<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M12 7v5l3 2\"/>",
  };
  const icon = (n) => `<svg class="i" viewBox="0 0 24 24" aria-hidden="true">${ICONS[n] || ""}</svg>`;

  // ================================================================ the shadow UI
  const BASE_CSS = `
:host{all:initial!important;position:fixed!important;inset:0!important;z-index:2147483647!important;pointer-events:none!important;display:block!important}
*{box-sizing:border-box}
[hidden]{display:none!important}
.layer{position:fixed;inset:0;pointer-events:none;font:400 var(--fs)/1.4 var(--font);color:var(--text);-webkit-font-smoothing:antialiased;font-variant-numeric:tabular-nums;text-align:left}
.panel{pointer-events:auto;position:fixed;background:var(--elev);color:var(--text);border:var(--hcw) solid var(--sep);border-radius:var(--radius);box-shadow:0 10px 30px var(--shadow)}
button{font:inherit;color:inherit;background:none;border:0;margin:0;padding:0;cursor:pointer}
input{font:inherit;color:var(--text)}
svg.i{width:16px;height:16px;fill:none;stroke:currentColor;stroke-width:1.75;stroke-linecap:round;stroke-linejoin:round;flex:none;display:block}
.lbl{font-size:11px;line-height:1;letter-spacing:.08em;text-transform:uppercase;color:var(--sub);font-weight:600}
kbd{font:500 11px/1 var(--font);color:var(--sub);border:var(--hcw) solid var(--sep);border-radius:max(2px,calc(var(--radius) - 2px));padding:3px 5px;background:var(--bg);white-space:nowrap}
@keyframes tin{from{opacity:0;transform:translateY(6px)}}
@keyframes pin{from{opacity:0;transform:translateY(-4px)}}
.rm,.rm *{animation:none!important;transition:none!important}
.toasts{position:fixed;left:0;right:0;bottom:28px;display:flex;flex-direction:column;align-items:center;gap:6px;pointer-events:none}
.toast{background:var(--text);color:var(--bg);padding:8px 14px;border-radius:var(--radius);font-weight:500;max-width:min(520px,90vw);box-shadow:0 6px 18px var(--shadow);animation:tin .16s ease-out;transition:opacity .16s ease-out,transform .16s ease-out}
.toast.out{opacity:0;transform:translateY(4px)}
.pback{position:fixed;inset:0;pointer-events:auto;background:rgba(0,0,0,.28)}
.pal{left:50%;top:12vh;transform:translateX(-50%);width:min(640px,calc(100vw - 32px));display:flex;flex-direction:column;overflow:hidden;animation:pin .14s ease-out}
.pin{display:flex;align-items:center;gap:10px;padding:0 14px;height:48px;border-bottom:var(--hcw) solid var(--sep);color:var(--sub)}
.pin input{flex:1;min-width:0;height:100%;border:0;outline:0;background:transparent;font-size:calc(var(--fs) + 2px)}
.pin input::placeholder{color:var(--dim)}
.plist{max-height:calc(var(--row) * 9 + 8px);overflow-y:auto;padding:4px 0;overscroll-behavior:contain;scrollbar-width:thin}
.ph{padding:12px 14px 6px}
.pi{display:flex;align-items:center;gap:10px;height:var(--row);padding:0 14px;cursor:pointer}
.pi.on{background:var(--hi);box-shadow:inset 2px 0 var(--accent)}
.pi .ic{color:var(--sub)}
.pi .tt{flex:1;min-width:0;overflow:hidden;white-space:nowrap;text-overflow:ellipsis}
.pi .sb{color:var(--sub);margin-left:8px;font-size:calc(var(--fs) - 1px)}
.pi mark{background:none;color:inherit;font-weight:700;text-decoration:underline;text-decoration-color:var(--link,var(--accent));text-decoration-thickness:2px;text-underline-offset:3px}
.pempty{padding:16px 14px;color:var(--sub)}
.pfoot{display:flex;gap:16px;padding:7px 14px;border-top:var(--hcw) solid var(--sep);color:var(--dim);font-size:11px}
.menu{min-width:210px;max-width:320px;padding:4px;animation:pin .12s ease-out}
.mi{display:flex;align-items:center;gap:10px;height:32px;padding:0 10px;border-radius:max(2px,calc(var(--radius) - 2px));cursor:default;white-space:nowrap}
.mi.on{background:var(--hi)}
.mi .ic{color:var(--sub)}
.mi .tt{flex:1;overflow:hidden;text-overflow:ellipsis}
.mi .hint{color:var(--dim);font-size:11px}
.mi .chk{visibility:hidden;color:var(--accent)}
.mi.cur .chk{visibility:visible}
.emo{width:344px;display:flex;flex-direction:column;overflow:hidden;animation:pin .14s ease-out}
.ehead{padding:8px;border-bottom:var(--hcw) solid var(--sep)}
.esearch{display:flex;align-items:center;gap:8px;height:32px;padding:0 10px;background:var(--btn);border-radius:max(2px,calc(var(--radius) - 2px));color:var(--sub)}
.esearch input{flex:1;min-width:0;border:0;outline:0;background:transparent}
.esearch input::placeholder{color:var(--dim)}
.etabs{display:flex;gap:2px;padding:4px 6px;border-bottom:var(--hcw) solid var(--sep)}
.etabs button{flex:1;height:28px;border-radius:max(2px,calc(var(--radius) - 2px));font:18px/28px "Segoe UI Emoji","Apple Color Emoji","Noto Color Emoji",sans-serif;filter:grayscale(.6);opacity:.75}
.etabs button:hover,.etabs button.on{background:var(--hi);filter:none;opacity:1}
.egrid{height:252px;overflow-y:auto;padding:0 8px 8px;overscroll-behavior:contain;scrollbar-width:thin}
.esec>.lbl{padding:12px 2px 6px}
.ecells{display:grid;grid-template-columns:repeat(8,1fr);gap:2px}
.ec{height:38px;font:23px/38px "Segoe UI Emoji","Apple Color Emoji","Noto Color Emoji",sans-serif;text-align:center;border-radius:max(2px,calc(var(--radius) - 2px))}
.ec.on{background:var(--hi);box-shadow:inset 0 0 0 var(--hcw) var(--accent)}
.ec:hover{background:var(--hi)}
.eempty{padding:24px 4px;color:var(--sub)}
.efoot{display:flex;align-items:center;gap:10px;height:42px;padding:0 12px;border-top:var(--hcw) solid var(--sep)}
.efoot .big{font:24px/1 "Segoe UI Emoji","Apple Color Emoji","Noto Color Emoji",sans-serif;width:28px;text-align:center}
.efoot .nm{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.efoot .hint{font-size:11px;color:var(--dim)}
.vbar{display:flex;align-items:center;gap:2px;padding:17px 7px 5px;opacity:0;transform:translateY(4px);transition:opacity .16s ease-out,transform .19s cubic-bezier(.2,.8,.2,1);pointer-events:none;container-type:inline-size;background:color-mix(in srgb,var(--elev) 96%,transparent);backdrop-filter:blur(16px);box-shadow:0 2px 12px #0003}
.vbar.on{opacity:1;transform:none;pointer-events:auto}
.vtools{position:absolute;bottom:calc(100% - 1px);left:calc(-1 * var(--hcw));right:calc(-1 * var(--hcw));padding:5px 6px 0;background:var(--elev);border:var(--hcw) solid var(--sep);border-bottom:0;border-radius:var(--radius) var(--radius) 0 0}
.vtools:empty,.vbar:has(.vtools:not(:empty)) [data-v=save]{display:none}
.vbar:has(.vtools:not(:empty)){border-top-left-radius:0;border-top-right-radius:0;border-top-color:transparent}
.vb{height:29px;min-width:26px;display:flex;align-items:center;justify-content:center;border-radius:max(2px,calc(var(--radius) - 2px));transition:background .14s,transform .14s}
.vb:active{transform:scale(.93)}
.vb:hover,.vb:focus-visible{background:var(--hi)}
.vbar :focus-visible{outline:2px solid var(--link,var(--accent));outline-offset:1px}
.vb[aria-pressed="true"]{color:var(--accent)}
.vb.txt{padding:0 6px;font-size:12px;font-weight:600;min-width:42px}
.vtime{margin-right:auto;font-size:11px;color:var(--text);padding:0 5px;white-space:nowrap}
.vbar input{height:18px;margin:0;background:transparent;cursor:pointer;-webkit-appearance:none;appearance:none}
.vbar .seek{position:absolute;left:11px;right:11px;width:calc(100% - 22px);top:2px}
.vbar .volume{width:clamp(40px,14cqi,84px);touch-action:none;margin-right:5px}
.vbar input::-webkit-slider-runnable-track{height:4px;border-radius:2px;background:linear-gradient(var(--accent),var(--accent)) 0 0/var(--p,0%) 100% no-repeat,linear-gradient(var(--dim),var(--dim)) 0 0/var(--buffered,0%) 100% no-repeat,var(--sep)}
.vbar input::-webkit-slider-thumb{-webkit-appearance:none;width:11px;height:11px;margin-top:-3.5px;border-radius:50%;background:var(--text);border:0}
.vbar input:disabled{opacity:.45;cursor:default}
@container (max-width:366px){.vbar [data-v=loop],.vbar [data-v=pip]{display:none}}
@container (max-width:284px){.vbar .vtime{visibility:hidden;width:0;padding:0}}
@container (max-width:219px){.vbar [data-v=full]{display:none}}
@container (max-width:179px){.vbar [data-v=speed]{display:none}}
@media (prefers-reduced-motion:reduce){*{transition:none!important;animation:none!important}}
`;

  let host = null, shadow = null, layer = null, varStyle = null, toastWrap = null;
  function ui() {
    if (!shadow) {
      host = document.createElement("treo-ui");
      host.setAttribute("style", "all:initial;position:fixed;inset:0;z-index:2147483647;pointer-events:none;display:block");
      shadow = host.attachShadow({ mode: "closed" });
      varStyle = document.createElement("style");
      const base = document.createElement("style");
      base.textContent = BASE_CSS;
      layer = document.createElement("div");
      layer.className = "layer";
      toastWrap = document.createElement("div");
      toastWrap.className = "toasts";
      toastWrap.setAttribute("role", "status");
      toastWrap.setAttribute("aria-live", "polite");
      layer.appendChild(toastWrap);
      shadow.append(varStyle, base, layer);
      if (window.__TREO_DEBUG === true) window.__treoShadow = shadow; // test pages only (ui/dev)
      // Keys typed into our panels are ours: don't let Instagram's own key handlers see them.
      for (const t of ["keydown", "keyup", "keypress"]) layer.addEventListener(t, (e) => e.stopPropagation());
      syncVars();
    }
    if (!host.isConnected && document.documentElement) document.documentElement.appendChild(host);
    return layer;
  }
  let lastVars = "";
  function syncVars() {
    if (!shadow) return;
    const css = uiVarsCss();
    if (css !== lastVars) { varStyle.textContent = css; lastVars = css; }
    layer.classList.toggle("rm", look.reducedMotion);
  }
  const inUi = (e) => !!host && typeof e.composedPath === "function" && e.composedPath().includes(host);
  function el(tag, cls, text) {
    const n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = text;
    return n;
  }

  // ================================================================ toast
  let lastToast = "", lastToastAt = 0;
  function toast(text) {
    text = String(text == null ? "" : text).replace(/\s+/g, " ").trim().slice(0, 200);
    if (!text) return;
    if (text === lastToast && now() - lastToastAt < 1500) return;
    lastToast = text; lastToastAt = now();
    ui(); syncVars();
    const t = el("div", "toast", text);
    toastWrap.appendChild(t);
    while (toastWrap.children.length > 3) toastWrap.firstChild.remove();
    setTimeout(() => { t.classList.add("out"); setTimeout(() => t.remove(), look.reducedMotion ? 0 : 180); }, 2500);
  }
  window.__treoToast = safe(toast);
  window.__treoUiVars = uiVarsCss;
  window.__treoReduceMotion = () => look.reducedMotion;

  // ================================================================ editing helpers
  const TEXT_INPUT = /^(text|search|email|url|tel|number|)$/i;
  function isEditable(n) {
    if (!n || n.nodeType !== 1) return false;
    if (n.isContentEditable) return true;
    if (n.tagName === "TEXTAREA") return !n.readOnly && !n.disabled;
    if (n.tagName === "INPUT") return TEXT_INPUT.test(n.type || "") && !n.readOnly && !n.disabled;
    return false;
  }
  const editRoot = (n) => (n && n.isContentEditable ? n.closest("[contenteditable=\"true\"],[contenteditable=\"\"],[contenteditable=\"plaintext-only\"]") || n : n);
  function saveRange(n) {
    if (!n) return null;
    try {
      if (n.isContentEditable) {
        const s = getSelection();
        if (s.rangeCount && n.contains(s.getRangeAt(0).startContainer)) return s.getRangeAt(0).cloneRange();
        return null;
      }
      if (typeof n.selectionStart === "number") return { start: n.selectionStart, end: n.selectionEnd };
    } catch (_) {}
    return null;
  }
  function caretToEnd(n) {
    try {
      const r = document.createRange();
      r.selectNodeContents(n);
      r.collapse(false);
      const s = getSelection();
      s.removeAllRanges(); s.addRange(r);
    } catch (_) {}
  }
  function restoreRange(n, range) {
    try {
      if (n.isContentEditable) {
        const s = getSelection();
        if (range && range.startContainer && n.contains(range.startContainer)) { s.removeAllRanges(); s.addRange(range); }
        else if (!s.rangeCount || !n.contains(s.anchorNode)) caretToEnd(n);
      } else if (range && typeof range.start === "number") n.setSelectionRange(range.start, range.end);
    } catch (_) {}
  }
  // Insert text where the user was typing, the way a keyboard would (so editors like
  // Instagram's Lexical composer see a normal edit).
  function insertInto(n, text, range) {
    if (!n || !n.isConnected || !text) return false;
    try { n.focus({ preventScroll: true }); } catch (_) {}
    restoreRange(n, range);
    let ok = false;
    try { ok = document.execCommand("insertText", false, text); } catch (_) {}
    return ok;
  }
  // Last editable the user was in (for the emoji picker and paste).
  let lastEditable = null, lastRange = null;
  on(document, "focusin", (e) => { if (!inUi(e) && isEditable(e.target)) lastEditable = editRoot(e.target); }, true);
  on(document, "focusout", (e) => {
    if (!inUi(e) && isEditable(e.target)) { lastEditable = editRoot(e.target); lastRange = saveRange(lastEditable); }
  }, true);

  async function copyText(text) {
    try { await navigator.clipboard.writeText(text); return true; } catch (_) {}
    try {
      ui();
      const ta = el("textarea");
      ta.value = text;
      ta.setAttribute("style", "position:fixed;left:-9999px;top:0;opacity:0");
      layer.appendChild(ta);
      const prev = document.activeElement, sel = getSelection();
      const ranges = Array.from({ length: sel.rangeCount }, (_, i) => sel.getRangeAt(i));
      ta.select();
      const ok = document.execCommand("copy");
      ta.remove();
      if (prev && prev.focus) prev.focus({ preventScroll: true });
      if (ranges.length) { sel.removeAllRanges(); for (const r of ranges) sel.addRange(r); }
      return ok;
    } catch (_) { return false; }
  }

  function go(path) {
    try { if (typeof window.__treoGo === "function") return window.__treoGo(path); } catch (_) {}
    location.assign(path);
  }

  // Instagram Notes: the short text/emoji note above your DM inbox. Treogram just opens
  // Instagram's own note editor reliably — the editor, audience picker and Share stay Instagram's.
  const NOTES_INBOX = /^\/direct\/inbox\/?$/;
  const NOTE_LABEL = /^(your note|new note|leave a (new )?note|share a note|add a note|write a note|create a note|edit note|note)$/i;
  const NOTE_PROMPT = /^(share (a thought|a note)|what['’]?s (new|on your mind)|leave a note|add a note|write a note|your note)[.?!\s…]*$/i;
  const NATIVE_DIALOG = 'dialog[open], [role="dialog"]';
  const visible = (n) => n.getClientRects().length > 0 && getComputedStyle(n).visibility === "visible";
  const labelText = (n) => (n.getAttribute("aria-label") || n.textContent || "").replace(/\s+/g, " ").trim();

  function noteEditor() {
    if (!NOTES_INBOX.test(location.pathname)) return null;
    for (const dialog of document.querySelectorAll(NATIVE_DIALOG)) {
      if (!visible(dialog)) continue;
      const labelledBy = (dialog.getAttribute("aria-labelledby") || "").split(/\s+/)
        .map((id) => document.getElementById(id)?.textContent || "").join(" ").trim();
      const noteHeading = NOTE_LABEL.test(dialog.getAttribute("aria-label") || labelledBy)
        || Array.from(dialog.querySelectorAll('h1, h2, h3, [role="heading"]')).some((n) => NOTE_LABEL.test(labelText(n)));
      for (const editor of dialog.querySelectorAll('textarea, input[type="text"], [contenteditable][role="textbox"]')) {
        if (["aria-label", "placeholder", "aria-placeholder"].some((a) => /search/i.test(editor.getAttribute(a) || ""))) continue;
        const notePrompt = ["aria-label", "placeholder", "aria-placeholder"].some((a) => NOTE_PROMPT.test(editor.getAttribute(a) || ""));
        if ((noteHeading || notePrompt) && isEditable(editor) && visible(editor)) return editor;
      }
    }
    // Instagram's current editor is a full-page "New note" panel, not a dialog: its text box is
    // labelled with the prompt ("What's new...").
    for (const editor of document.querySelectorAll('[contenteditable][role="textbox"], textarea, input[type="text"]')) {
      const notePrompt = ["aria-label", "placeholder", "aria-placeholder"].some((a) => NOTE_PROMPT.test(editor.getAttribute(a) || ""));
      if (notePrompt && isEditable(editor) && visible(editor)) return editor;
    }
    return null;
  }

  // The "Your note" control above the inbox. Prefer the top-most match near the top of the page
  // (that's where the notes row sits) instead of demanding exactly one — which was brittle.
  function findNoteButton() {
    const mine = trayItems().find((t) => t.you);
    if (mine) return mine.button;
    const out = [];
    for (const n of document.querySelectorAll('button, [role="button"]:not(a), div[role="button"]')) {
      if (!NOTE_LABEL.test(labelText(n)) || !visible(n)) continue;
      if (n.matches(':disabled, [aria-disabled="true"]') || n.closest(NATIVE_DIALOG)) continue;
      const r = n.getBoundingClientRect();
      if (r.top > innerHeight * 0.6 || r.width > 320) continue;
      out.push({ n, top: r.top, left: r.left });
    }
    out.sort((a, b) => a.top - b.top || a.left - b.left);
    return out.length ? out[0].n : null;
  }

  // Open Instagram's own note editor and focus it. Kept in sessionStorage so it resumes if
  // navigating to the inbox reloaded the page.
  let noteReq = ss.json(NOTES_REQUEST_KEY, null);
  if (noteReq && typeof noteReq !== "object") noteReq = null;
  let notesTimer = 0, musicTimer = 0;
  function clearNoteReq() { clearTimeout(notesTimer); clearTimeout(musicTimer); noteReq = null; ss.del(NOTES_REQUEST_KEY); }
  function activateNoteControl(button) {
    button.scrollIntoView({ block: "nearest", inline: "nearest" });
    button.focus({ preventScroll: true });
    button.click();
  }
  function pumpNote() {
    if (!noteReq) return;
    clearTimeout(notesTimer);
    if (document.querySelector('input[type="password"]') || now() >= (noteReq.until || 0)) {
      const stalled = NOTES_INBOX.test(location.pathname);
      clearNoteReq();
      if (stalled) toast("Open Your note above Messages. If Notes aren’t available here, try the Instagram app.");
      return;
    }
    if (NOTES_INBOX.test(location.pathname)) {
      window.__treoNoteControls?.reveal();
      if (noteReq.music && focusMusicSearch()) { clearNoteReq(); return; }
      const editor = noteEditor();
      if (editor) {
        const music = !!noteReq.music;
        clearNoteReq();
        editor.focus({ preventScroll: true });
        if (editor.isContentEditable) caretToEnd(editor);
        else editor.setSelectionRange(editor.value.length, editor.value.length);
        if (music) musicTimer = setTimeout(safe(() => pickNoteMusic(editor)), 150);
        return;
      }
      // A published note opens a short menu first. Don't repeatedly click a
      // slow-loading tray item (or accidentally close it again).
      const replace = Array.from(document.querySelectorAll('[role="dialog"] button,[role="dialog"] [role="button"]'))
        .find((b) => visible(b) && /^(leave a new note|new note|change note|edit note|update note|replace note)$/i.test(labelText(b)));
      if (replace && !noteReq.replaced) { noteReq.replaced = true; replace.click(); }
      else if (!noteReq.clicked && !Array.from(document.querySelectorAll(NATIVE_DIALOG)).some(visible)) {
        const btn = findNoteButton();
        if (btn && !btn.matches(':disabled,[aria-disabled="true"]')) { noteReq.clicked = true; activateNoteControl(btn); }
      }
    }
    notesTimer = setTimeout(safe(pumpNote), 200);
  }
  function openNotes(opts) {
    clearNoteReq();
    clearNoteOpen();
    noteReq = { until: now() + 7000, music: !!(opts && opts.music) };
    ss.set(NOTES_REQUEST_KEY, JSON.stringify(noteReq));
    if (!NOTES_INBOX.test(location.pathname)) go("/direct/inbox/");
    pumpNote();
  }
  window.__treoNotes = safe(openNotes);

  // The Notes row (instagram.js finds the tray): one entry per note, with its clickable part.
  function trayItems() {
    return window.__treoNoteItems?.() || [];
  }

  // Music for your note: Instagram's own song picker ("Add song" under the note's text box).
  // Treogram opens it and puts the cursor in "Search music"; choosing and Share stay Instagram's.
  function focusMusicSearch(previous) {
    const search = window.__treoNoteControls?.search(previous);
    if (!search || !visible(search)) return false;
    search.scrollIntoView({ block: "nearest", inline: "nearest" });
    search.focus({ preventScroll: true });
    return document.activeElement === search;
  }
  function pickNoteMusic(editor, tries = 0) {
    if (!NOTES_INBOX.test(location.pathname)) return;
    window.__treoNoteControls?.reveal();
    if (focusMusicSearch()) return;
    if (!editor.isConnected || !visible(editor)) editor = noteEditor();
    if (!editor) return;
    const btn = window.__treoNoteControls?.musicButton(editor);
    if (!btn) {
      if (tries < 20) musicTimer = setTimeout(safe(() => pickNoteMusic(editor, tries + 1)), 150);
      else toast("Instagram hasn’t shown a music option for this note. Try the Instagram mobile app.");
      return;
    }
    const previous = new Set(Array.from(document.querySelectorAll("input,[role=searchbox]")).filter(visible));
    activateNoteControl(btn);
    let waits = 0;
    const focusSearch = () => {
      if (!NOTES_INBOX.test(location.pathname) || focusMusicSearch(previous)) return;
      if (++waits < 25) musicTimer = setTimeout(safe(focusSearch), 150);
      else if (btn.isConnected && visible(btn)) toast("If the picker hasn’t opened, choose Add music in Instagram or use the mobile app.");
    };
    focusSearch();
  }

  // Open the native viewer for replies, reactions and song playback. Leave all
  // playback to Instagram so this never starts an unrelated voice message.
  const NOTE_OPEN_KEY = "treogram-open-note";
  let noteOpen = ss.json(NOTE_OPEN_KEY, null);
  if (noteOpen && (typeof noteOpen !== "object" || typeof noteOpen.name !== "string")) noteOpen = null;
  let noteOpenTimer = 0;
  function clearNoteOpen() { clearTimeout(noteOpenTimer); noteOpen = null; ss.del(NOTE_OPEN_KEY); }
  function clearNotesRequest() { clearNoteReq(); clearNoteOpen(); }
  function resumeNotes() {
    if (noteOpen) pumpNoteOpen();
    else if (noteReq) pumpNote();
  }
  function pumpNoteOpen() {
    if (!noteOpen) return;
    clearTimeout(noteOpenTimer);
    if (document.querySelector('input[type="password"]') || now() >= (noteOpen.until || 0)) {
      const stalled = NOTES_INBOX.test(location.pathname);
      clearNoteOpen();
      if (stalled) toast("Select the note above your messages. It may have expired.");
      return;
    }
    if (NOTES_INBOX.test(location.pathname)) {
      window.__treoNoteControls?.reveal();
      const want = noteOpen.name.replace(/\s+/g, " ").trim().toLowerCase();
      const matches = trayItems().filter((t) => !t.you && t.name.toLowerCase() === want);
      if (matches.length) {
        clearNoteOpen();
        if (matches.length > 1) toast("More than one person has this name. Select their note in Messages.");
        else activateNoteControl(matches[0].button);
        return;
      }
    }
    noteOpenTimer = setTimeout(safe(pumpNoteOpen), 200);
  }
  function openFriendNote(name) {
    name = String(name || "").slice(0, 40).trim();
    if (!name) return;
    clearNoteReq();
    noteOpen = { name, until: now() + 7000 };
    ss.set(NOTE_OPEN_KEY, JSON.stringify(noteOpen));
    if (!NOTES_INBOX.test(location.pathname)) go("/direct/inbox/");
    pumpNoteOpen();
  }
  window.__treoOpenNote = safe(openFriendNote);

  function chatLink() {
    const match = /^\/direct\/t\/([A-Za-z0-9_-]{1,128})\/?$/.exec(location.pathname);
    return match ? `https://www.instagram.com/direct/t/${match[1]}/` : "";
  }

  function copyChatForPhone() {
    const link = chatLink();
    if (link) copyText(link).then((ok) => toast(ok ? "Chat link copied. Open the chat in Instagram on your phone." : "Couldn't copy the chat link"));
  }

  function absUrl(href) {
    try {
      let u = new URL(href, location.href);
      if (/^l\.instagram\.com$/i.test(u.hostname) && u.searchParams.get("u")) u = new URL(u.searchParams.get("u"));
      return /^https?:$/.test(u.protocol) ? u : null;
    } catch (_) { return null; }
  }
  const isInternal = (u) => !!u && (u.origin === location.origin || /(^|\.)instagram\.com$/i.test(u.hostname));

  function cleanTitle() {
    if (DIRECT_T.test(location.pathname)) {
      const conv = document.querySelector("[aria-label^=\"Messages in conversation with \"]");
      if (conv) return conv.getAttribute("aria-label").replace(/^Messages in conversation with\s+/i, "").trim().slice(0, 120);
    }
    const t = (document.title || "").replace(/^\(\d+\+?\)\s*/, "").replace(/\s*[•·|]\s*Instagram\b.*$/i, "").trim();
    return (t || "Instagram").slice(0, 120);
  }
  function bookmark(path, title) {
    post({ type: "bookmark", path: path || location.pathname, title: title || cleanTitle() });
    toast("Bookmarked");
  }

  // ================================================================ videos
  const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2];
  // Instagram owns playback for temporary media and calls. A generic HTML video gives
  // us no reliable indication that a chat attachment can be replayed or copied.
  const protectedMediaPage = () => /^\/(direct|stories|call)(\/|$)/.test(location.pathname);
  function inMediaDialog(el) {
    if (el.closest?.('[aria-label^="Messages in conversation"],[data-treo-filtered]')) return true;
    const modal = el.closest?.('[aria-modal="true"],[role="dialog"]');
    // Permanent post permalinks can open over the feed. All other dialogs are off limits.
    return !!modal && !(modal.contains(el.closest('article,[role="article"]')) && /^\/(?:[\w.]+\/)?(p|reels?)\/[\w-]+\/?$/.test(location.pathname));
  }
  window.__treoCanExport = (el) => el instanceof Element && el.isConnected && !protectedMediaPage() && !inMediaDialog(el);
  const isPlaybackVideo = (v) => v?.tagName === "VIDEO" && !v.srcObject && !protectedMediaPage() && !inMediaDialog(v);
  const canPictureInPicture = (v) => isPlaybackVideo(v) && document.pictureInPictureEnabled && !v.disablePictureInPicture;
  const playbackChanges = new WeakMap();
  const videos = () => Array.from(document.getElementsByTagName("video")).filter(isPlaybackVideo);
  function playbackChange(v) {
    const old = playbackChanges.get(v) || {};
    playbackChanges.set(v, old);
    return old;
  }
  function restorePlayback(v) {
    rated.delete(v);
    const old = playbackChanges.get(v);
    if (!old) return;
    if (old.nextRate !== undefined) {
      if (v.defaultPlaybackRate === old.nextRate) v.defaultPlaybackRate = old.defaultRate;
      if (v.playbackRate === old.nextRate) v.playbackRate = old.rate;
    }
    if (old.nextLoop !== undefined && v.loop === old.nextLoop) v.loop = old.loop;
    playbackChanges.delete(v);
  }
  function visibleArea(v) {
    const r = v.getBoundingClientRect();
    const w = Math.min(r.right, innerWidth) - Math.max(r.left, 0), h = Math.min(r.bottom, innerHeight) - Math.max(r.top, 0);
    return w > 0 && h > 0 ? w * h : 0;
  }
  // The most visible playing video, else the most visible, else the largest.
  function bestVideo() {
    let best = null, area = 0;
    for (const v of videos()) {
      const visible = visibleArea(v);
      if (visible <= 0) continue;
      if (best && !best.paused && v.paused) continue;
      if (!best || (best.paused && !v.paused) || visible > area) { best = v; area = visible; }
    }
    return best;
  }
  function wantedSpeed() {
    const s = parseFloat(ss.get(SPEED_KEY));
    return isFinite(s) && s >= 0.25 && s <= 4 ? s : look.videoSpeed / 100;
  }
  function setRate(v, s) {
    const old = playbackChange(v);
    if (old.nextRate === undefined) { old.defaultRate = v.defaultPlaybackRate; old.rate = v.playbackRate; }
    try { v.defaultPlaybackRate = s; v.playbackRate = s; old.nextRate = s; } catch (_) {}
  }
  function changeSpeed(v, s, quiet) {
    if (!isPlaybackVideo(v)) return;
    s = clamp(Math.round(s * 100) / 100, 0.5, 2);
    setRate(v, s);
    ss.set(SPEED_KEY, String(s));
    if (!quiet) toast(`Speed ${fmtSpeed(s)}`);
    updateBar();
  }
  const fmtSpeed = (s) => `${+s.toFixed(2)}×`;
  function stepSpeed(v, dir) {
    const cur = v.playbackRate || 1;
    const list = dir > 0 ? SPEEDS.filter((s) => s > cur + 0.001) : SPEEDS.filter((s) => s < cur - 0.001).reverse();
    return list.length ? list[0] : cur;
  }
  // New videos start at the user's speed (the session's last choice, else the look's default).
  // defaultPlaybackRate survives Instagram swapping the source of a reused <video>.
  let rated = new WeakSet();
  function onMediaEvent(e) {
    const v = e.target;
    if (v?.tagName !== "VIDEO") return;
    if (!isPlaybackVideo(v)) { restorePlayback(v); return; }
    applyVolumeLimit(v);
    if (rated.has(v)) return;
    rated.add(v);
    const s = wantedSpeed();
    if (s !== 1) setRate(v, s);
  }
  on(document, "loadedmetadata", onMediaEvent, true);
  on(document, "play", onMediaEvent, true);

  async function pip(v) {
    try {
      const cur = document.pictureInPictureElement;
      if (cur && (!v || v === cur)) { await document.exitPictureInPicture(); return; }
      v = v || bestVideo();
      if (!v) { toast("No video on this page"); return; }
      if (!canPictureInPicture(v)) { toast("Picture in picture isn't available for this video"); return; }
      await v.requestPictureInPicture();
    } catch (_) { toast("Couldn't open picture in picture"); }
  }
  function media(cmd) {
    if (cmd === "pause") { for (const v of videos()) if (!v.paused) v.pause(); return; }
    const v = bestVideo();
    if (!v) return;
    if (v.paused) { const p = v.play(); if (p && p.catch) p.catch(() => {}); } else v.pause();
  }
  window.__treoMedia = safe(media);

  // ---------------------------------------------------------------- video controls bar
  // One bar, drawn over whichever video the pointer is on. Only the bar takes the pointer;
  // the rest of the video keeps Instagram's own tap-to-pause / unmute.
  const vb = { el: null, v: null, shown: false, hideT: 0, raf: 0, posRaf: 0, x: -1, y: -1, drag: false, parts: null };
  const VEVENTS = ["timeupdate", "play", "pause", "ratechange", "volumechange", "durationchange", "loadedmetadata", "emptied", "progress"];
  const onVideoEvent = safe(() => updateBar());

  // Instagram can mount a muted clip at full volume or recycle a video
  // element between Reels. A remembered level can only reduce autoplay sound.
  let volumeLimit = Number(ss.get(VOLUME_KEY));
  if (!(volumeLimit > 0 && volumeLimit <= 1)) volumeLimit = 0;
  const volumeLimits = new WeakMap();
  const volumeSource = v => v.src || v.currentSrc;
  function applyVolumeLimit(v) {
    if (!look.videoControls || !volumeLimit || !isPlaybackVideo(v)) return;
    const source = volumeSource(v), prior = volumeLimits.get(v);
    if (prior?.source === source && prior.limit === volumeLimit) return;
    volumeLimits.set(v, { source, limit: volumeLimit });
    if (v.volume > volumeLimit) v.volume = volumeLimit;
  }

  let volumeDrag = null, volumeRetry = 0;
  function cancelVolumeRetry() {
    clearTimeout(volumeRetry);
    volumeRetry = 0;
  }
  function volumeTarget(v) {
    return look.videoControls && !document.hidden && isPlaybackVideo(v) && v.isConnected && visibleArea(v) > 0 &&
      v.checkVisibility?.({ visibilityProperty: true, opacityProperty: true }) !== false;
  }
  function setVolume(v, level, muteOnly = false) {
    if (!volumeTarget(v)) return;
    cancelVolumeRetry();
    const source = volumeSource(v), path = location.pathname;
    if (level > 0 && !muteOnly && level !== volumeLimit) {
      volumeLimit = level;
      ss.set(VOLUME_KEY, String(level));
    }
    function apply() {
      // Set the gain before unmuting to avoid a burst at the old level.
      if (!level && !v.muted) v.muted = true;
      if (!muteOnly && v.volume !== level) v.volume = level;
      if (level && v.muted) v.muted = false;
    }
    apply();
    // One bounded reconciliation for a player that writes its old state back
    // on the first volumechange. Never chase a new clip or a later user action.
    const start = performance.now();
    volumeRetry = setTimeout(safe(() => {
      volumeRetry = 0;
      if (performance.now() - start > 200 || !volumeTarget(v) ||
          source !== volumeSource(v) || path !== location.pathname || vb.v !== v) return;
      if (v.muted !== (level === 0) || (!muteOnly && v.volume !== level)) apply();
      updateBar();
    }), 60);
    updateBar();
  }
  function toggleMute(v) {
    if (!v.muted && v.volume) setVolume(v, 0, true);
    else setVolume(v, Math.min(v.volume || volumeLimit || 0.5, volumeLimit || 1));
  }

  function bindVolume(input) {
    // Handle the initial press ourselves. Instagram can cancel the browser's
    // default range drag, so waiting for "input" alone loses the first click.
    function adjust(e) {
      const drag = volumeDrag;
      if (!drag || e.pointerId !== drag.id || vb.drag !== input || drag.v !== vb.v ||
          drag.source !== volumeSource(drag.v) || drag.path !== location.pathname) return;
      const rect = input.getBoundingClientRect();
      const thumb = 11; // Keep the slider's two end stops at the thumb centers.
      if (rect.width <= thumb) return;
      const value = clamp((e.clientX - rect.left - thumb / 2) / (rect.width - thumb), 0, 1);
      input.value = String(Math.round(value * 100));
      setVolume(drag.v, input.valueAsNumber / 100);
      keepBar();
    }
    on(input, "pointerdown", e => {
      if (!e.isPrimary || e.button !== 0 || !volumeTarget(vb.v)) return;
      e.preventDefault();
      input.setPointerCapture(e.pointerId);
      input.focus({ preventScroll: true });
      volumeDrag = { v: vb.v, id: e.pointerId, source: volumeSource(vb.v), path: location.pathname };
      vb.drag = input;
      adjust(e);
    });
    on(input, "pointermove", adjust);
    // Keyboard and assistive technology use the native range events.
    for (const event of ["input", "change"]) on(input, event, e => {
      e.stopPropagation();
      if (!volumeDrag && vb.v) { setVolume(vb.v, input.valueAsNumber / 100); keepBar(); }
    });
  }
  for (const event of ["pointerdown", "keydown", "wheel", "scroll", "blur", "pointercancel"]) {
    on(window, event, cancelVolumeRetry, { capture: true, passive: true });
  }

  async function fullScreen(v) {
    try {
      if (!document.fullscreenEnabled || !v.requestFullscreen) throw new Error();
      await v.requestFullscreen();
      hideBar();
    } catch (_) { toast("Full screen isn't available for this video"); }
  }

  function buildBar() {
    if (vb.el) return;
    ui();
    const b = el("div", "panel vbar");
    b.setAttribute("role", "group");
    b.setAttribute("aria-label", "Video controls");
    b.innerHTML = `<button class="vb" data-v="play" title="Play / pause (Space)">${icon("play")}</button>`
      + "<input class=\"seek\" type=\"range\" min=\"0\" max=\"1000\" step=\"1\" value=\"0\" aria-label=\"Seek\">"
      + "<span class=\"vtime\">0:00 / 0:00</span>"
      + `<button class="vb" data-v="mute" title="Mute (M)">${icon("vol")}</button>`
      + '<input class="volume" type="range" min="0" max="100" value="100" aria-label="Volume">'
      + "<button class=\"vb txt\" data-v=\"speed\" title=\"Speed (, and .) — Shift+click to slow down\">1×</button>"
      + `<button class="vb" data-v="loop" title="Loop" aria-pressed="false">${icon("loop")}</button>`
      + `<button class="vb" data-v="pip" title="Picture in picture">${icon("pip")}</button>`
      + `<button class="vb" data-v="save" title="Download video…">${icon("save")}</button>`
      + `<button class="vb" data-v="full" title="Full screen (F)">${icon("full")}</button>`;
    vb.tools = el("div", "vtools");
    b.prepend(vb.tools);
    vb.parts = {
      play: b.querySelector("[data-v=play]"), seek: b.querySelector(".seek"), time: b.querySelector(".vtime"),
      volume: b.querySelector(".volume"), save: b.querySelector("[data-v=save]"), full: b.querySelector("[data-v=full]"),
      speed: b.querySelector("[data-v=speed]"), loop: b.querySelector("[data-v=loop]"), mute: b.querySelector("[data-v=mute]"), pip: b.querySelector("[data-v=pip]"),
    };
    for (const t of ["pointerdown", "mousedown", "pointerup", "mouseup", "click", "dblclick", "contextmenu", "wheel"]) {
      b.addEventListener(t, (e) => e.stopPropagation());
    }
    b.addEventListener("click", safe((e) => {
      const btn = e.target.closest("[data-v]"), v = vb.v;
      if (!btn || !isPlaybackVideo(v)) return;
      const k = btn.getAttribute("data-v");
      if (k === "play") { if (v.paused) { const p = v.play(); if (p && p.catch) p.catch(() => {}); } else v.pause(); }
      else if (k === "speed") {
        // Click: faster (wraps to 0.5×). Shift+click or right-click: slower (wraps to 2×).
        const up = !e.shiftKey;
        let s = stepSpeed(v, up ? 1 : -1);
        if (s === v.playbackRate) s = up ? SPEEDS[0] : SPEEDS[SPEEDS.length - 1];
        changeSpeed(v, s, true);
      }
      else if (k === "loop") {
        const old = playbackChange(v);
        if (old.nextLoop === undefined) old.loop = v.loop;
        v.loop = old.nextLoop = !v.loop;
      }
      else if (k === "mute") toggleMute(v);
      else if (k === "pip") pip(v);
      else if (k === "full") fullScreen(v);
      else if (k === "save") window.__treoSavePost?.(v);
      updateBar(); keepBar();
    }));
    b.addEventListener("contextmenu", safe((e) => {
      if (e.target.closest("[data-v=speed]") && vb.v) { e.preventDefault(); changeSpeed(vb.v, stepSpeed(vb.v, -1), true); }
    }));
    const seek = vb.parts.seek;
    seek.addEventListener("pointerdown", () => { vb.drag = seek; });
    bindVolume(vb.parts.volume);
    // Once a slider or button is focused, page keyboard shortcuts stand down.
    on(b, "keydown", e => {
      if (e.key !== "m" || e.ctrlKey || e.metaKey || e.altKey || e.isComposing) return;
      e.preventDefault();
      if (!e.repeat && isPlaybackVideo(vb.v)) { toggleMute(vb.v); keepBar(); }
    });
    seek.addEventListener("input", safe(() => {
      const v = vb.v;
      if (isPlaybackVideo(v) && isFinite(v.duration) && v.duration > 0) v.currentTime = (seek.value / 1000) * v.duration;
      updateBar(); keepBar();
    }));
    layer.appendChild(b);
    vb.el = b;
  }
  const fmtTime = (t) => {
    if (!isFinite(t) || t < 0) return "0:00";
    t = Math.floor(t);
    const h = Math.floor(t / 3600), m = Math.floor((t % 3600) / 60), s = String(t % 60).padStart(2, "0");
    return h ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
  };
  function updateBar() {
    const v = vb.v, p = vb.parts;
    if (!v || !p || !vb.shown) return;
    const silent = v.muted || v.volume === 0;
    const setIcon = (button, name, title) => {
      if (button.dataset.icon === name) return;
      button.dataset.icon = name;
      button.title = title;
      button.innerHTML = icon(name);
    };
    setIcon(p.play, v.paused ? "play" : "pause", v.paused ? "Play (Space)" : "Pause (Space)");
    setIcon(p.mute, silent ? "mute" : "vol", silent ? "Unmute (M)" : "Mute (M)");
    const volume = Math.round((v.muted ? 0 : v.volume) * 100);
    if (vb.drag !== p.volume) p.volume.value = String(volume);
    p.volume.style.setProperty("--p", volume + "%");
    p.volume.title = "Volume " + volume + "%";
    p.save.hidden = !window.__treoSavePost;
    p.full.hidden = !document.fullscreenEnabled;
    p.pip.style.display = canPictureInPicture(v) ? "" : "none";
    p.loop.setAttribute("aria-pressed", v.loop ? "true" : "false");
    p.speed.textContent = fmtSpeed(v.playbackRate || 1);
    const d = v.duration, live = d === Infinity;
    const frac = isFinite(d) && d > 0 ? v.currentTime / d : 0;
    if (vb.drag !== p.seek) p.seek.value = String(Math.round(frac * 1000));
    p.seek.style.setProperty("--p", `${(frac * 100).toFixed(2)}%`);
    p.seek.disabled = !(isFinite(d) && d > 0);
    let buffered = 0;
    if (!p.seek.disabled) {
      for (let i = 0; i < v.buffered.length; i++) {
        if (v.buffered.start(i) <= v.currentTime && v.buffered.end(i) >= v.currentTime) buffered = v.buffered.end(i) / d;
      }
    }
    p.seek.style.setProperty("--buffered", clamp(buffered * 100, 0, 100) + "%");
    p.time.textContent = live ? "Live" : `${fmtTime(v.currentTime)} / ${fmtTime(d)}`;
    p.seek.setAttribute("aria-valuetext", p.time.textContent);
  }
  function placeBar() {
    vb.posRaf = 0;
    const v = vb.v;
    if (!v || !vb.el) return;
    if (!v.isConnected || !isPlaybackVideo(v)) { hideBar(); return; }
    const r = v.getBoundingClientRect();
    const bottom = Math.min(r.bottom, innerHeight), top = Math.max(r.top, 0);
    const width = Math.min(r.right, innerWidth) - Math.max(r.left, 0);
    if (width < 200 || bottom - top < 76) { hideBar(); return; }
    window.__treoFeed?.player(bottom - top >= 137 ? v : null, vb.tools);
    const s = vb.el.style;
    s.left = `${Math.round(Math.max(r.left, 0) + 8)}px`;
    s.width = `${Math.round(width - 16)}px`;
    s.top = `${Math.round(bottom - 8 - vb.el.offsetHeight)}px`;
  }
  function bindBar(v) {
    if (vb.v === v) return;
    unbindBar();
    vb.v = v;
    applyVolumeLimit(v);
    for (const t of VEVENTS) v.addEventListener(t, onVideoEvent);
  }
  function unbindBar() {
    if (!vb.v) return;
    volumeDrag = null;
    cancelVolumeRetry();
    for (const t of VEVENTS) vb.v.removeEventListener(t, onVideoEvent);
    vb.v = null;
  }
  function showBar(v) {
    buildBar(); syncVars();
    bindBar(v);
    vb.shown = true;
    placeBar();
    if (!vb.v) return;
    vb.el.inert = false;
    vb.el.classList.add("on");
    updateBar();
  }
  function hideBar() {
    clearTimeout(vb.hideT);
    vb.shown = false; vb.drag = false;
    if (vb.el) { vb.el.classList.remove("on"); vb.el.inert = true; }
    window.__treoFeed?.player(null, null);
    unbindBar();
  }
  function keepBar() {
    clearTimeout(vb.hideT);
    vb.hideT = setTimeout(() => { if (vb.drag || vb.el?.matches(":hover") || vb.el?.querySelector(":focus-visible")) keepBar(); else hideBar(); }, 2200);
  }
  function videoAt(x, y) {
    if (protectedMediaPage() || document.fullscreenElement) return null;
    const hitNode = document.elementFromPoint(x, y);
    if (!hitNode || inMediaDialog(hitNode)) return null;
    const post = hitNode.closest('article,[role="article"]');
    let hit = null;
    for (const v of document.getElementsByTagName("video")) {
      if (!isPlaybackVideo(v)) continue;
      if (v.closest('article,[role="article"]') !== post) continue;
      const r = v.getBoundingClientRect();
      if (r.width < 200 || r.height < 60 || x < r.left || x > r.right || y < r.top || y > r.bottom) continue;
      if (!hit || (hit.paused && !v.paused)) hit = v;
    }
    return hit;
  }
  function hoverCheck() {
    vb.raf = 0;
    if (document.hidden || !look.videoControls || vb.drag) return;
    const v = videoAt(vb.x, vb.y);
    if (v) { showBar(v); keepBar(); }
    else if (vb.shown) hideBar();
  }
  on(window, "pointermove", (e) => {
    if (!look.videoControls) return;
    // Shadow DOM retargets pointer events to the host, including in a closed
    // root where composedPath() cannot tell a slider from a palette.
    if (vb.shown && (vb.drag || inUi(e))) {
      if (vb.raf) cancelAnimationFrame(vb.raf);
      vb.raf = 0; keepBar(); return;
    }
    vb.x = e.clientX; vb.y = e.clientY;
    if (!vb.raf) vb.raf = requestAnimationFrame(safe(hoverCheck));
  }, { capture: true, passive: true });
  for (const evt of ["pointerup", "pointercancel", "blur"]) on(window, evt, () => {
    volumeDrag = null;
    if (vb.drag) { vb.drag = false; updateBar(); }
  }, true);
  const replace = () => { if (vb.shown && !vb.posRaf) vb.posRaf = requestAnimationFrame(safe(placeBar)); };
  on(window, "scroll", (e) => { replace(); if (menu.open && !inUi(e)) closeMenu(); }, { capture: true, passive: true });
  on(window, "resize", () => { replace(); closeMenu(); }, { passive: true });

  function videoKey(e) {
    if (!look.videoControls || e.ctrlKey || e.altKey || e.metaKey) return false;
    if (e.key === "MediaPlayPause" || e.key === "MediaPlay" || e.key === "MediaPause") {
      const video = bestVideo();
      if (!video) return false;
      if (e.key === "MediaPlayPause") media("toggle");
      else if (e.key === "MediaPause") video.pause();
      else if (video.paused) video.play().catch(() => {});
      return true;
    }
    const a = document.activeElement;
    const v = a && a.tagName === "VIDEO" ? a : vb.shown ? vb.v : null;
    if (!isPlaybackVideo(v) || isEditable(a) || a?.closest("button, a[href], [role=button], [role=slider]")) return false;
    const k = e.key;
    if (k === " " && !e.shiftKey) { if (v.paused) { const p = v.play(); if (p && p.catch) p.catch(() => {}); } else v.pause(); }
    else if (k === "ArrowLeft" || k === "ArrowRight") {
      if (!isFinite(v.duration)) return false;
      v.currentTime = clamp(v.currentTime + (k === "ArrowLeft" ? -5 : 5), 0, v.duration);
    } else if (k === "," || k === ".") changeSpeed(v, stepSpeed(v, k === "," ? -1 : 1));
    else if (k === "m") { if (!e.repeat) toggleMute(v); }
    else if (k === "f" && document.fullscreenEnabled) { if (!e.repeat) fullScreen(v); }
    else return false;
    if (vb.shown) { updateBar(); keepBar(); }
    return true;
  }

  // ================================================================ command palette
  const GROUPS = [["go", "Go to"], ["chat", "Chats"], ["bookmark", "Bookmarks"], ["action", "Commands"], ["theme", "Themes"], ["account", "Accounts"]];
  const GROUP_OF = Object.fromEntries(GROUPS);
  const KIND_ICON = { go: "go", chat: "chat", bookmark: "bookmark", action: "command", theme: "theme", account: "account", search: "search" };
  function defaultItems() {
    const out = [
      { kind: "go", value: "/", title: "Home" }, { kind: "go", value: "/direct/inbox/", title: "Messages" },
      { kind: "go", value: "/explore/", title: "Explore" }, { kind: "go", value: "/reels/", title: "Reels" },
    ];
    for (const id of ACTION_IDS) if (id !== "palette") out.push({ kind: "action", value: id, title: ACTION_LABELS[id] });
    return out;
  }
  function normItems(items) {
    return (Array.isArray(items) ? items : []).filter((i) => i && typeof i === "object" && i.kind && i.title != null).slice(0, 3000).map((i) => ({
      kind: String(i.kind), value: i.value == null ? "" : String(i.value),
      title: String(i.title).replace(/\s+/g, " ").trim().slice(0, 140), sub: i.sub ? String(i.sub).replace(/\s+/g, " ").trim().slice(0, 160) : "",
      group: i.group ? String(i.group) : GROUP_OF[i.kind] || "Other",
    }));
  }
  let palItems = normItems(defaultItems());
  let gotItems = false;

  const isWordStart = (s, i) => i === 0 || /[\s\-_./@:(]/.test(s[i - 1]);
  // Fuzzy match: exact prefix > word-start substring > substring > subsequence (scored for word
  // starts and runs). Returns { score, hl: [indices to highlight] } or null.
  function fuzzy(q, s) {
    const sl = s.toLowerCase();
    if (!q) return { score: 0, hl: [] };
    if (sl.startsWith(q)) return { score: 1000 - sl.length * 0.5, hl: range(0, q.length) };
    const idx = sl.indexOf(q);
    if (idx >= 0) return { score: (isWordStart(sl, idx) ? 800 : 600) - idx - sl.length * 0.2, hl: range(idx, idx + q.length) };
    const qq = q.replace(/\s+/g, "");
    if (!qq) return null;
    return subseq(qq, sl, true) || subseq(qq, sl, false);
  }
  function range(a, b) { const r = []; for (let i = a; i < b; i++) r.push(i); return r; }
  function subseq(q, s, smart) {
    let score = 0, si = 0, prev = -2;
    const hl = [];
    for (let qi = 0; qi < q.length; qi++) {
      const c = q[qi];
      let first = -1, ws = -1;
      for (let j = si; j < s.length; j++) {
        if (s[j] !== c) continue;
        if (first < 0) { first = j; if (!smart) break; }
        if (isWordStart(s, j)) { ws = j; break; }
      }
      if (first < 0) return null;
      const j = smart && ws >= 0 && first !== prev + 1 ? ws : first;
      score += 10;
      if (isWordStart(s, j)) score += 18;
      if (j === prev + 1) score += 12;
      score -= Math.min(j - si, 12) * 0.6;
      hl.push(j); prev = j; si = j + 1;
    }
    return { score: score - s.length * 0.2, hl };
  }

  const pickKey = (it) => it.kind + "\u0001" + it.value;
  const loadPicks = () => { const r = ls.json(PICKS_KEY, []); return Array.isArray(r) ? r.filter((x) => typeof x === "string") : []; };
  function rememberPick(it) {
    if (it.kind === "search") return;
    const k = pickKey(it);
    ls.set(PICKS_KEY, JSON.stringify([k].concat(loadPicks().filter((x) => x !== k)).slice(0, 30)));
  }

  const P = { open: false, back: null, box: null, input: null, list: null, rows: [], sel: 0, prevFocus: null, prevRange: null, qTimer: 0 };

  function blockedItem(it) {
    if (it.kind === "go" || it.kind === "bookmark") return !!blockedPath((it.value || "").split(/[?#]/)[0]);
    if (it.kind === "action" && (it.value === "reels" || it.value === "explore")) return look.focusMode || look.messagesOnly;
    if (it.kind === "action" && (it.value === "home" || it.value === "profile")) return look.messagesOnly;
    return false;
  }

  function paletteResults(qRaw) {
    const q = qRaw.toLowerCase().replace(/\s+/g, " ").trim();
    const picks = loadPicks(), pickIdx = new Map(picks.map((k, i) => [k, i]));
    const items = palItems.filter((it) => !blockedItem(it));
    const command = (value, title, sub) => ({ kind: "action", group: "Commands", value, title, sub });
    items.unshift(command("noteMusic", "Instagram note with music", "Pick a song for Your note"));
    items.unshift(command("notes", "Instagram note", "Open Your note above your inbox"));
    if (chatLink()) items.unshift(command("copyChatForPhone", "Copy chat link for phone", "Open this conversation in Instagram on your phone"));
    if (noteEditor()) {
      items.unshift(command("noteEmoji", "Add emoji to Instagram Note", "Insert into Instagram’s note editor"));
      items.unshift(command("copyNote", "Copy Note text for phone", "Paste it into Instagram on your phone"));
    }
    const order = GROUPS.map((g) => g[1]);
    const groups = new Map();
    const add = (name, row) => { if (!groups.has(name)) groups.set(name, []); groups.get(name).push(row); };
    if (!q) {
      const recent = items.filter((it) => (pickIdx.get(pickKey(it)) ?? 99) < 6).sort((a, b) => pickIdx.get(pickKey(a)) - pickIdx.get(pickKey(b)));
      const seen = new Set(recent);
      for (const it of recent) add("Recent", { it, hl: [] });
      for (const it of items) if (!seen.has(it)) add(it.group, { it, hl: [] });
      const names = ["Recent"].concat(order).filter((n) => groups.has(n)).concat([...groups.keys()].filter((n) => n !== "Recent" && !order.includes(n)));
      return names.map((n) => ({ name: n, rows: groups.get(n) }));
    }
    const scored = [];
    for (const it of items) {
      const a = fuzzy(q, it.title);
      const b = it.sub ? fuzzy(q, it.sub) : null;
      if (!a && !b) continue;
      let score = Math.max(a ? a.score : -1e9, b ? b.score * 0.6 : -1e9);
      const pi = pickIdx.get(pickKey(it));
      if (pi !== undefined) score += 40 - pi;
      scored.push({ it, score, hl: a ? a.hl : [] });
    }
    scored.sort((x, y) => y.score - x.score);
    const best = new Map();
    for (const r of scored.slice(0, 60)) { if (!best.has(r.it.group)) best.set(r.it.group, r.score); add(r.it.group, r); }
    const out = [...best.keys()].map((n) => ({ name: n, rows: groups.get(n) }));
    if (!look.messagesOnly) out.push({ name: "", rows: [{ it: { kind: "search", value: qRaw.trim(), title: `Search Instagram for “${qRaw.trim()}”`, sub: "", group: "" }, hl: [] }] });
    return out;
  }

  function hlText(parent, text, hl) {
    if (!hl || !hl.length) { parent.appendChild(document.createTextNode(text)); return; }
    const set = new Set(hl);
    let buf = "", mark = false;
    const flush = () => { if (!buf) return; parent.appendChild(mark ? el("mark", "", buf) : document.createTextNode(buf)); buf = ""; };
    for (let i = 0; i < text.length; i++) {
      const m = set.has(i);
      if (m !== mark) { flush(); mark = m; }
      buf += text[i];
    }
    flush();
  }

  function renderPalette() {
    const q = P.input.value;
    const groups = paletteResults(q);
    P.list.textContent = "";
    P.rows = [];
    const frag = document.createDocumentFragment();
    for (const g of groups) {
      if (g.name) frag.appendChild(el("div", "ph lbl", g.name));
      for (const r of g.rows) {
        const row = el("div", "pi");
        row.setAttribute("role", "option");
        row.dataset.i = String(P.rows.length);
        const ic = el("span", "ic");
        ic.innerHTML = icon(g.name === "Recent" ? "recent" : KIND_ICON[r.it.kind] || "go");
        const tt = el("span", "tt");
        hlText(tt, r.it.title, r.hl);
        if (r.it.sub) tt.appendChild(el("span", "sb", r.it.sub));
        row.append(ic, tt);
        const combo = r.it.kind === "action" && comboFor.get(r.it.value);
        if (combo) row.appendChild(el("kbd", "", combo));
        frag.appendChild(row);
        P.rows.push({ row, it: r.it });
      }
    }
    if (!P.rows.length) frag.appendChild(el("div", "pempty", "Type to search chats, pages and commands"));
    P.list.appendChild(frag);
    setSel(0, true);
  }

  function setSel(i, scroll) {
    if (!P.rows.length) { P.sel = 0; return; }
    i = clamp(i, 0, P.rows.length - 1);
    const old = P.rows[P.sel];
    if (old) old.row.classList.remove("on");
    P.sel = i;
    const cur = P.rows[i];
    cur.row.classList.add("on");
    if (scroll) {
      if (i === 0) P.list.scrollTop = 0;
      else cur.row.scrollIntoView({ block: "nearest" });
    }
  }

  function buildPalette() {
    if (P.box) return;
    ui();
    P.back = el("div", "pback");
    P.box = el("div", "panel pal");
    P.box.setAttribute("role", "dialog");
    P.box.setAttribute("aria-label", "Command palette");
    const row = el("div", "pin");
    row.innerHTML = icon("search");
    P.input = el("input");
    P.input.type = "text";
    P.input.placeholder = "Search chats, pages, commands…";
    P.input.setAttribute("aria-label", "Command palette");
    P.input.spellcheck = false;
    P.input.autocomplete = "off";
    row.appendChild(P.input);
    P.list = el("div", "plist");
    P.list.setAttribute("role", "listbox");
    const foot = el("div", "pfoot");
    foot.append(el("span", "", "↑ ↓ move"), el("span", "", "Enter open"), el("span", "", "Esc close"));
    P.box.append(row, P.list, foot);
    P.back.addEventListener("mousedown", safe((e) => { e.preventDefault(); closePalette(true); }));
    P.input.addEventListener("input", safe(() => {
      renderPalette();
      clearTimeout(P.qTimer);
      P.qTimer = setTimeout(() => post({ type: "paletteQuery", q: P.input.value.trim().slice(0, 200) }), 150);
    }));
    P.input.addEventListener("keydown", safe(paletteKey));
    P.list.addEventListener("mousemove", safe((e) => {
      const r = e.target.closest(".pi");
      if (r && +r.dataset.i !== P.sel) setSel(+r.dataset.i, false);
    }));
    P.list.addEventListener("mousedown", (e) => e.preventDefault()); // keep focus in the input
    P.list.addEventListener("click", safe((e) => {
      const r = e.target.closest(".pi");
      if (r) choose(P.rows[+r.dataset.i]);
    }));
  }

  function paletteKey(e) {
    const k = e.key;
    const page = 8;
    if (k === "ArrowDown" || (k === "Tab" && !e.shiftKey)) setSel(P.sel + 1 >= P.rows.length ? 0 : P.sel + 1, true);
    else if (k === "ArrowUp" || (k === "Tab" && e.shiftKey)) setSel(P.sel - 1 < 0 ? P.rows.length - 1 : P.sel - 1, true);
    else if (k === "PageDown") setSel(P.sel + page, true);
    else if (k === "PageUp") setSel(P.sel - page, true);
    else if (k === "Enter") { if (!e.isComposing) choose(P.rows[P.sel]); }
    else if (k === "Escape") closePalette(true);
    else return;
    e.preventDefault();
  }

  function openPalette(items) {
    if (Array.isArray(items)) { palItems = normItems(items); gotItems = true; }
    if (P.open) { renderPalette(); return; }
    closeMenu(); closeEmoji(false);
    buildPalette(); syncVars();
    const a = document.activeElement;
    P.prevFocus = a && a !== host && a !== document.body ? a : null;
    P.prevRange = saveRange(P.prevFocus);
    P.input.value = "";
    layer.append(P.back, P.box);
    P.open = true;
    renderPalette();
    P.input.focus({ preventScroll: true });
  }
  function closePalette(restore) {
    if (!P.open) return;
    P.open = false;
    clearTimeout(P.qTimer);
    P.back.remove(); P.box.remove();
    const f = P.prevFocus, r = P.prevRange;
    P.prevFocus = P.prevRange = null;
    if (restore && f && f.isConnected) {
      try { f.focus({ preventScroll: true }); restoreRange(f, r); } catch (_) {}
    } else if (document.activeElement === host) { try { host.blur(); } catch (_) {} }
  }
  function choose(r) {
    if (!r) return;
    const it = r.it;
    rememberPick(it);
    closePalette(true);
    if (it.kind === "action" && IN_PAGE.has(it.value) && it.value !== "palette") { runAction(it.value); return; }
    if (it.kind === "action" && it.value === "palette") return;
    post({ type: "palette", pick: { kind: it.kind, value: it.value } });
  }
  window.__treoPalette = {
    open: safe((items) => openPalette(items)),
    update: safe((items) => { if (P.open && Array.isArray(items)) openPalette(items); }),
    close: safe(() => closePalette(true)),
  };

  // ================================================================ emoji picker
  // ~500 common emojis with English names (for search). "emoji name words|…" per group.
  const EMOJI = [
    ["Smileys", "😀 grinning|😃 grinning big eyes|😄 grinning smiling eyes|😁 beaming|😆 laughing|😅 sweat smile|🤣 rolling on the floor laughing|😂 tears of joy lol|🙂 slightly smiling|🙃 upside down|😉 winking|😊 smiling blush|😇 halo innocent|🥰 smiling hearts love|😍 heart eyes|🤩 star struck|😘 blowing kiss|😗 kissing|☺️ smiling relaxed|😚 kissing closed eyes|😙 kissing smiling eyes|🥲 smiling tear|😋 yum delicious|😛 tongue|😜 winking tongue|🤪 zany crazy|😝 squinting tongue|🤑 money mouth|🤗 hugging hug|🤭 hand over mouth oops|🤫 shushing quiet|🤔 thinking hmm|🤐 zipper mouth|🤨 raised eyebrow|😐 neutral|😑 expressionless|😶 no mouth|😏 smirking|😒 unamused|🙄 rolling eyes|😬 grimacing|😮‍💨 exhaling sigh|🤥 lying|😌 relieved|😔 pensive|😪 sleepy|🤤 drooling|😴 sleeping|😷 medical mask|🤒 thermometer sick|🤕 bandage hurt|🤢 nauseated|🤮 vomiting|🤧 sneezing|🥵 hot|🥶 cold freezing|🥴 woozy|😵 dizzy|🤯 exploding head mind blown|🤠 cowboy|🥳 partying celebrate|😎 sunglasses cool|🤓 nerd|🧐 monocle|😕 confused|😟 worried|🙁 slightly frowning|☹️ frowning|😮 open mouth wow|😯 hushed|😲 astonished|😳 flushed|🥺 pleading puppy eyes|😦 frowning open mouth|😧 anguished|😨 fearful|😰 anxious sweat|😥 sad relieved|😢 crying tear|😭 loudly crying sob|😱 screaming fear|😖 confounded|😣 persevering|😞 disappointed|😓 downcast sweat|😩 weary|😫 tired|🥱 yawning|😤 steam nose triumph|😡 pouting angry|😠 angry mad|🤬 cursing swearing|😈 smiling devil|👿 angry devil|💀 skull dead|☠️ skull crossbones|💩 poop|🤡 clown|👻 ghost|👽 alien|🤖 robot|😺 grinning cat|😹 cat tears of joy|😻 cat heart eyes|🙈 see no evil monkey|🙉 hear no evil monkey|🙊 speak no evil monkey"],
    ["People", "👋 waving hand hello hi bye|🤚 raised back of hand|✋ raised hand stop|🖖 vulcan salute|👌 ok hand|🤌 pinched fingers|🤏 pinching hand small|✌️ victory peace|🤞 crossed fingers luck|🤟 love you gesture|🤘 rock on horns|🤙 call me|👈 pointing left|👉 pointing right|👆 pointing up|👇 pointing down|☝️ index up|👍 thumbs up like yes|👎 thumbs down no|✊ raised fist|👊 fist bump|🤛 left fist|🤜 right fist|👏 clapping applause|🙌 raising hands hooray|👐 open hands|🤲 palms up|🤝 handshake deal|🙏 folded hands please thanks pray|✍️ writing hand|💅 nail polish|🤳 selfie|💪 flexed biceps strong|🧠 brain|👀 eyes look|👁️ eye|👅 tongue|👄 mouth lips|💋 kiss mark|🫶 heart hands|👶 baby|🧒 child|👦 boy|👧 girl|🧑 person|👨 man|👩 woman|🧓 older person|👴 old man|👵 old woman|🙋 raising hand|🤷 shrugging idk|🤦 facepalm|🙇 bowing sorry|💁 tipping hand|🙅 gesturing no|🙆 gesturing ok|💃 dancing woman|🕺 dancing man|👯 bunny ears party|🧘 yoga lotus|🏃 running|🚶 walking|👫 couple holding hands|💏 kiss couple|💑 couple heart|👪 family|🗣️ speaking head|👤 silhouette"],
    ["Animals", "🐶 dog puppy|🐱 cat kitty|🐭 mouse|🐹 hamster|🐰 rabbit bunny|🦊 fox|🐻 bear|🐼 panda|🐨 koala|🐯 tiger|🦁 lion|🐮 cow|🐷 pig|🐸 frog|🐵 monkey|🐔 chicken|🐧 penguin|🐦 bird|🐤 chick|🦆 duck|🦅 eagle|🦉 owl|🦇 bat|🐺 wolf|🐴 horse|🦄 unicorn|🐝 bee|🐛 bug|🦋 butterfly|🐌 snail|🐞 ladybug|🐢 turtle|🐍 snake|🦖 dinosaur t-rex|🐙 octopus|🦀 crab|🐠 tropical fish|🐬 dolphin|🐳 whale|🦈 shark|🐘 elephant|🦒 giraffe|🦔 hedgehog|🐾 paw prints|🌵 cactus|🌲 evergreen tree|🌴 palm tree|🌱 seedling plant|🍀 four leaf clover luck|🍁 maple leaf|🍂 fallen leaves autumn|🌷 tulip|🌹 rose|🥀 wilted flower|🌺 hibiscus|🌸 cherry blossom|🌻 sunflower|🌞 sun with face|🌝 full moon face|🌚 new moon face|🌙 crescent moon night|⭐ star|🌟 glowing star|✨ sparkles|⚡ lightning zap|🔥 fire lit|🌈 rainbow|☀️ sun sunny|⛅ sun behind cloud|☁️ cloud|🌧️ rain|⛈️ storm thunder|❄️ snowflake|☃️ snowman|🌊 wave ocean sea|💧 droplet water|🌍 globe earth world"],
    ["Food", "🍏 green apple|🍎 red apple|🍐 pear|🍊 orange tangerine|🍋 lemon|🍌 banana|🍉 watermelon|🍇 grapes|🍓 strawberry|🫐 blueberries|🍒 cherries|🍑 peach|🥭 mango|🍍 pineapple|🥥 coconut|🥝 kiwi|🍅 tomato|🥑 avocado|🍆 eggplant|🥕 carrot|🌽 corn|🌶️ hot pepper chili|🥦 broccoli|🍄 mushroom|🥐 croissant|🍞 bread|🧀 cheese|🥚 egg|🍳 cooking fried egg|🥞 pancakes|🥓 bacon|🍗 chicken leg|🍔 hamburger burger|🍟 fries|🍕 pizza|🌭 hot dog|🥪 sandwich|🌮 taco|🌯 burrito|🥗 salad|🍝 spaghetti pasta|🍜 ramen noodles|🍣 sushi|🍱 bento|🍚 rice|🍦 ice cream|🍩 doughnut donut|🍪 cookie|🎂 birthday cake|🍰 cake slice|🧁 cupcake|🍫 chocolate|🍬 candy|🍭 lollipop|🍿 popcorn|☕ coffee|🍵 tea|🧋 bubble tea boba|🥤 cup with straw soda|🍺 beer|🍻 cheers beers|🥂 clinking glasses cheers|🍷 wine|🍸 cocktail|🍹 tropical drink|🍾 champagne bottle|🧃 juice box"],
    ["Activities", "⚽ soccer football|🏀 basketball|🏈 american football|⚾ baseball|🎾 tennis|🏐 volleyball|🏉 rugby|🎱 billiards 8 ball|🏓 ping pong|🏸 badminton|🥊 boxing glove|🥋 martial arts|⛳ golf|⛸️ ice skate|🎿 ski|🏂 snowboarder|🏋️ weight lifting gym|🚴 cycling bike|🏊 swimming|🏄 surfing|🏆 trophy win|🥇 gold medal first|🥈 silver medal second|🥉 bronze medal third|🏅 medal|🎫 ticket|🎪 circus tent|🎭 performing arts theatre|🎨 art palette paint|🎬 clapper movie film|🎤 microphone sing karaoke|🎧 headphones music|🎹 piano keyboard|🥁 drum|🎷 saxophone|🎺 trumpet|🎸 guitar|🎻 violin|🎲 dice game|♟️ chess pawn|🎯 bullseye target|🎳 bowling|🎮 video game controller|🧩 puzzle piece|🎉 party popper tada congrats|🎊 confetti ball|🎈 balloon|🎁 gift present|🎀 ribbon bow"],
    ["Travel", "🚗 car|🚕 taxi|🚙 suv|🚌 bus|🏎️ racing car|🚓 police car|🚑 ambulance|🚒 fire engine|🚚 delivery truck|🚜 tractor|🛵 scooter|🏍️ motorcycle|🚲 bicycle|🚨 siren police light|🚦 traffic light|⛽ fuel pump|🚧 construction|⚓ anchor|⛵ sailboat|🚤 speedboat|🛳️ cruise ship|✈️ airplane plane|🛫 departure|🛬 arrival|🚁 helicopter|🚀 rocket|🛸 flying saucer ufo|🚂 locomotive train|🚆 train|🚇 metro subway|🗺️ world map|🗽 statue of liberty|🗼 tower|🏰 castle|🎡 ferris wheel|🎢 roller coaster|🏖️ beach umbrella|🏝️ island|🏔️ snow mountain|⛺ tent camping|🏠 house home|🏡 house garden|🏢 office building|🏥 hospital|🏫 school|🌆 cityscape dusk|🌃 night city|🌉 bridge night|🌅 sunrise|🧳 luggage"],
    ["Objects", "⌚ watch|📱 mobile phone|💻 laptop|⌨️ keyboard|🖥️ desktop computer|🖱️ computer mouse|💾 floppy disk save|📷 camera|📸 camera flash photo|🎥 movie camera|📺 television tv|🎙️ studio microphone|⏰ alarm clock|⌛ hourglass|🔋 battery|🔌 plug|💡 light bulb idea|🕯️ candle|💸 money wings|💵 dollar banknote|💰 money bag|💳 credit card|💎 gem diamond|🔧 wrench|🔨 hammer|🛠️ tools|⚙️ gear settings|🧲 magnet|💣 bomb|🛡️ shield|🔮 crystal ball|💊 pill|💉 syringe|🧪 test tube|🌡️ thermometer|🧹 broom|🛒 shopping cart|🎒 backpack|👓 glasses|🕶️ sunglasses|👕 t-shirt|👗 dress|👟 sneaker shoe|👠 high heel|👑 crown king queen|💍 ring|💄 lipstick|📚 books|📖 open book|📝 memo note|✏️ pencil|🖊️ pen|📌 pushpin|📎 paperclip|✂️ scissors|📅 calendar|📈 chart increasing|📉 chart decreasing|📦 package box|✉️ envelope mail|📮 postbox|🔑 key|🔒 locked|🔓 unlocked|🔔 bell|🔕 bell muted|📣 megaphone|🏷️ label tag|🧸 teddy bear|🪴 potted plant|🛏️ bed|🚪 door|🛁 bathtub"],
    ["Symbols", "❤️ red heart love|🧡 orange heart|💛 yellow heart|💚 green heart|💙 blue heart|💜 purple heart|🖤 black heart|🤍 white heart|🤎 brown heart|💔 broken heart|❣️ heart exclamation|💕 two hearts|💞 revolving hearts|💓 beating heart|💗 growing heart|💖 sparkling heart|💘 heart arrow cupid|💝 heart ribbon|❤️‍🔥 heart on fire|💯 hundred points|💢 anger|💥 collision boom|💫 dizzy star|💦 sweat droplets|💨 dashing away|💬 speech balloon|💭 thought balloon|💤 zzz sleep|✅ check mark button done|✔️ check mark|❌ cross mark|➕ plus|➖ minus|❓ question mark|❗ exclamation|‼️ double exclamation|⁉️ exclamation question|⚠️ warning|🚫 prohibited|⛔ no entry|♻️ recycle|⭕ hollow circle|🆗 ok button|🆒 cool button|🆕 new button|🆘 sos|🔝 top arrow|🔜 soon arrow|➡️ right arrow|⬅️ left arrow|⬆️ up arrow|⬇️ down arrow|🔄 arrows refresh|🔁 repeat|▶️ play|⏸️ pause|🎵 musical note|🎶 musical notes|™️ trade mark|©️ copyright|®️ registered|🔴 red circle|🟠 orange circle|🟡 yellow circle|🟢 green circle|🔵 blue circle|🟣 purple circle|⚫ black circle|⚪ white circle|♀️ female sign|♂️ male sign|☮️ peace symbol|☯️ yin yang"],
    ["Flags", "🏳️ white flag|🏴 black flag|🏁 chequered flag finish|🚩 triangular flag red flag|🏳️‍🌈 rainbow flag pride|🏳️‍⚧️ transgender flag|🏴‍☠️ pirate flag|🇺🇸 united states usa|🇬🇧 united kingdom uk|🇨🇦 canada|🇫🇷 france|🇩🇪 germany|🇮🇹 italy|🇪🇸 spain|🇵🇹 portugal|🇧🇷 brazil|🇲🇽 mexico|🇯🇵 japan|🇰🇷 south korea|🇨🇳 china|🇮🇳 india|🇦🇺 australia|🇳🇱 netherlands|🇸🇪 sweden|🇳🇴 norway|🇵🇱 poland|🇺🇦 ukraine|🇹🇷 turkey|🇳🇬 nigeria|🇿🇦 south africa|🇪🇬 egypt|🇦🇷 argentina|🇪🇺 european union|🇮🇪 ireland"],
  ];
  let emojiData = null;
  function emojiList() {
    if (emojiData) return emojiData;
    emojiData = EMOJI.map(([group, s]) => ({
      group,
      items: s.split("|").map((x) => { const i = x.indexOf(" "); return { e: x.slice(0, i), n: x.slice(i + 1) }; }),
    }));
    return emojiData;
  }
  const emojiName = (e) => { for (const g of emojiList()) for (const it of g.items) if (it.e === e) return it.n; return ""; };
  const loadRecentEmoji = () => { const r = ls.json(EMOJI_KEY, []); return Array.isArray(r) ? r.filter((x) => typeof x === "string").slice(0, 24) : []; };
  const pushRecentEmoji = (e) => ls.set(EMOJI_KEY, JSON.stringify([e].concat(loadRecentEmoji().filter((x) => x !== e)).slice(0, 24)));

  const E = { open: false, box: null, input: null, grid: null, tabs: null, big: null, name: null, cells: [], sel: 0, target: null, range: null };
  function buildEmoji() {
    if (E.box) return;
    ui();
    E.box = el("div", "panel emo");
    E.box.setAttribute("role", "dialog");
    E.box.setAttribute("aria-label", "Emoji");
    const head = el("div", "ehead"), sr = el("div", "esearch");
    sr.innerHTML = icon("search");
    E.input = el("input");
    E.input.type = "text";
    E.input.placeholder = "Search emoji";
    E.input.setAttribute("aria-label", "Search emoji");
    E.input.spellcheck = false;
    sr.appendChild(E.input);
    head.appendChild(sr);
    E.tabs = el("div", "etabs");
    E.grid = el("div", "egrid");
    const foot = el("div", "efoot");
    E.big = el("span", "big");
    E.name = el("span", "nm");
    foot.append(E.big, E.name, el("span", "hint", "Shift+click adds several"));
    E.box.append(head, E.tabs, E.grid, foot);
    E.input.addEventListener("input", safe(() => renderEmoji()));
    E.input.addEventListener("keydown", safe(emojiKey));
    E.grid.addEventListener("mousedown", (e) => e.preventDefault());
    E.tabs.addEventListener("mousedown", (e) => e.preventDefault());
    E.grid.addEventListener("click", safe((e) => {
      const c = e.target.closest(".ec");
      if (c) insertEmoji(E.cells[+c.dataset.i], e.shiftKey);
    }));
    E.grid.addEventListener("mousemove", safe((e) => {
      const c = e.target.closest(".ec");
      if (c && +c.dataset.i !== E.sel) setEmojiSel(+c.dataset.i, false);
    }));
    E.tabs.addEventListener("click", safe((e) => {
      const b = e.target.closest("button");
      if (!b) return;
      const sec = E.grid.querySelector(`[data-g="${b.dataset.g}"]`);
      if (sec) E.grid.scrollTop = sec.offsetTop - E.grid.offsetTop;
    }));
  }
  function renderEmoji() {
    const q = E.input.value.toLowerCase().trim();
    const words = q.split(/\s+/).filter(Boolean);
    const secs = [];
    if (!words.length) {
      const rec = loadRecentEmoji();
      if (rec.length) secs.push({ g: "Recent", items: rec.map((e) => ({ e, n: emojiName(e) || "recent" })) });
      for (const g of emojiList()) secs.push({ g: g.group, items: g.items });
    } else {
      const hits = [];
      for (const g of emojiList()) for (const it of g.items) {
        const n = it.n;
        if (!words.every((w) => n.includes(w))) continue;
        hits.push({ it, s: (n.startsWith(words[0]) ? 0 : 1) + n.length / 100 });
      }
      hits.sort((a, b) => a.s - b.s);
      secs.push({ g: "Results", items: hits.slice(0, 160).map((h) => h.it) });
    }
    E.grid.textContent = "";
    E.cells = [];
    const frag = document.createDocumentFragment();
    for (const s of secs) {
      const sec = el("div", "esec");
      sec.dataset.g = s.g;
      sec.appendChild(el("div", "lbl", s.g));
      const cells = el("div", "ecells");
      for (const it of s.items) {
        const b = el("button", "ec", it.e);
        b.type = "button";
        b.title = it.n;
        b.tabIndex = -1;
        b.dataset.i = String(E.cells.length);
        E.cells.push({ e: it.e, n: it.n, b });
        cells.appendChild(b);
      }
      sec.appendChild(cells);
      frag.appendChild(sec);
    }
    if (!E.cells.length) frag.appendChild(el("div", "eempty", "No emoji found"));
    E.grid.appendChild(frag);
    E.tabs.hidden = words.length > 0;
    if (!words.length) {
      E.tabs.textContent = "";
      for (const s of secs) {
        const b = el("button", "", s.items[0] ? s.items[0].e : "");
        b.type = "button"; b.tabIndex = -1; b.title = s.g; b.dataset.g = s.g;
        E.tabs.appendChild(b);
      }
    }
    E.grid.scrollTop = 0;
    setEmojiSel(0, false);
  }
  function setEmojiSel(i, scroll) {
    const old = E.cells[E.sel];
    if (old) old.b.classList.remove("on");
    if (!E.cells.length) { E.big.textContent = ""; E.name.textContent = ""; return; }
    E.sel = clamp(i, 0, E.cells.length - 1);
    const c = E.cells[E.sel];
    c.b.classList.add("on");
    E.big.textContent = c.e;
    E.name.textContent = c.n;
    if (scroll) c.b.scrollIntoView({ block: "nearest" });
  }
  function emojiKey(e) {
    const k = e.key, cols = 8;
    if (k === "ArrowRight") { if (E.input.value && E.input.selectionStart < E.input.value.length) return; setEmojiSel(E.sel + 1, true); }
    else if (k === "ArrowLeft") { if (E.input.value && E.input.selectionStart > 0) return; setEmojiSel(E.sel - 1, true); }
    else if (k === "ArrowDown") setEmojiSel(E.sel + cols, true);
    else if (k === "ArrowUp") setEmojiSel(E.sel - cols, true);
    else if (k === "PageDown") setEmojiSel(E.sel + cols * 5, true);
    else if (k === "PageUp") setEmojiSel(E.sel - cols * 5, true);
    else if (k === "Enter") { if (!e.isComposing) insertEmoji(E.cells[E.sel], e.shiftKey); }
    else if (k === "Escape") closeEmoji(true);
    else return;
    e.preventDefault();
  }
  function insertEmoji(c, keepOpen) {
    if (!c) return;
    pushRecentEmoji(c.e);
    const t = E.target;
    if (!t || !t.isConnected) {
      copyText(c.e).then((ok) => toast(ok ? `Copied ${c.e}` : "Click in a message box first"));
      if (!keepOpen) closeEmoji(false);
      return;
    }
    insertInto(t, c.e, E.range);
    E.range = saveRange(t);
    if (keepOpen) { E.input.focus({ preventScroll: true }); return; }
    closeEmoji(false);
  }
  function placeNear(box, anchor, at) {
    const w = box.offsetWidth, h = box.offsetHeight, m = 8;
    let x, y;
    if (at) { x = at.x; y = at.y; if (y + h > innerHeight - m) y = at.y - h; }
    else if (anchor) {
      const r = anchor.getBoundingClientRect();
      // Above the anchor (where a chat composer has room), else below, whichever fits better.
      x = r.right - w;
      y = r.top - h - 8 >= m || r.top >= innerHeight - r.bottom ? r.top - h - 8 : r.bottom + 8;
    } else { x = innerWidth - w - 16; y = innerHeight - h - 72; }
    box.style.left = `${Math.round(clamp(x, m, Math.max(m, innerWidth - w - m)))}px`;
    box.style.top = `${Math.round(clamp(y, m, Math.max(m, innerHeight - h - m)))}px`;
  }
  // target/range: where to insert (defaults to the focused editable, else the last one, else
  // the chat composer). at: {x,y} to open at (from the right-click menu).
  function openEmoji(target, range, at) {
    if (E.open) { closeEmoji(true); return; }
    closeMenu(); closePalette(false);
    const a = document.activeElement;
    if (!target) {
      if (isEditable(a) && a !== host) { target = editRoot(a); range = saveRange(target); }
      else if (lastEditable && lastEditable.isConnected) { target = lastEditable; range = lastRange; }
      else if (DIRECT_T.test(location.pathname)) { target = findComposer(); range = null; }
    }
    E.target = target || null;
    E.range = range || null;
    buildEmoji(); syncVars();
    E.input.value = "";
    layer.appendChild(E.box);
    E.open = true;
    renderEmoji();
    const vis = E.target && E.target.getBoundingClientRect().width > 0 ? E.target : null;
    placeNear(E.box, vis, at);
    E.input.focus({ preventScroll: true });
  }
  function closeEmoji(restore) {
    if (!E.open) return;
    E.open = false;
    E.box.remove();
    const t = E.target, r = E.range;
    E.target = E.range = null;
    if (restore && t && t.isConnected) { try { t.focus({ preventScroll: true }); restoreRange(t, r); } catch (_) {} }
    else if (document.activeElement === host) { try { host.blur(); } catch (_) {} }
  }

  // ================================================================ right-click menu
  const menu = { open: false, box: null, sub: null, items: [], sel: -1, subSel: -1, ctx: null, subOpen: false };
  const MENU_ICON = { save: "save", copy: "copy", paste: "paste", copyLink: "link", openBrowser: "external", bookmark: "bookmark", pip: "pip", speed: "speed", emoji: "emoji", copyImage: "image", reload: "reload" };

  function contextOf(e) {
    let t = e.target;
    if (t && t.nodeType !== 1) t = t.parentElement;
    const ctx = { x: e.clientX, y: e.clientY, link: null, img: null, video: null, editable: null, range: null, text: "" };
    if (!t || !t.closest) return ctx;
    const a = t.closest("a[href]");
    if (a) ctx.link = absUrl(a.getAttribute("href"));
    if (ctx.link) ctx.linkText = (a.getAttribute("aria-label") || a.innerText || "").replace(/\s+/g, " ").trim().slice(0, 120);
    if (!protectedMediaPage() && !inMediaDialog(t)) {
      if (isPlaybackVideo(t)) ctx.video = t;
      else if (t.tagName === "IMG") ctx.img = t;
      if (!ctx.video) ctx.video = videoAt(e.clientX, e.clientY);
      if (!ctx.video && !ctx.img) {
        // Instagram places a transparent interaction layer over photos.
        const post = t.closest('article,[role="article"]') || t.closest('a[href*="/p/"]');
        if (post) ctx.img = Array.from(post.querySelectorAll("img")).find((img) => {
          const r = img.getBoundingClientRect();
          return !inMediaDialog(img) && r.width > 100 && e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom;
        });
      }
    } else if (ctx.link && /(^|\.)(cdninstagram\.com|fbcdn\.net)$/i.test(ctx.link.hostname)) ctx.link = null;
    const ed = isEditable(t) ? t : t.closest("[contenteditable=\"true\"],[contenteditable=\"\"],textarea,input");
    if (ed && isEditable(ed)) { ctx.editable = editRoot(ed); ctx.range = saveRange(ctx.editable); }
    try {
      if (ctx.editable && typeof ctx.editable.selectionStart === "number" && !ctx.editable.isContentEditable) {
        ctx.text = ctx.editable.value.slice(ctx.editable.selectionStart, ctx.editable.selectionEnd);
      } else ctx.text = String(getSelection() || "");
    } catch (_) {}
    ctx.text = ctx.text.trim() ? ctx.text : "";
    return ctx;
  }

  function menuItemsFor(ctx) {
    const out = [];
    const hint = (id) => comboFor.get(id) || "";
    for (const id of look.menuItems) {
      if (id === "copy" && ctx.text) out.push({ id, label: "Copy", hint: "Ctrl+C" });
      else if (id === "paste" && ctx.editable) out.push({ id, label: "Paste", hint: "Ctrl+V" });
      else if (id === "save" && window.__treoSavePost && (ctx.video || ctx.img) && !ctx.editable) out.push({ id, label: ctx.video ? "Download video…" : "Download photo…" });
      else if (id === "copyLink") out.push({ id, label: ctx.link ? "Copy link" : "Copy page link" });
      else if (id === "openBrowser") out.push({ id, label: ctx.link ? "Open link in browser" : "Open page in browser" });
      else if (id === "bookmark") out.push({ id, label: ctx.link && isInternal(ctx.link) ? "Bookmark link" : "Bookmark this page", hint: ctx.link && isInternal(ctx.link) ? "" : hint("bookmark") });
      else if (id === "pip" && canPictureInPicture(ctx.video)) out.push({ id, label: document.pictureInPictureElement === ctx.video ? "Exit picture in picture" : "Picture in picture", hint: hint("pip") });
      else if (id === "speed" && ctx.video) out.push({ id, label: "Playback speed", sub: true });
      else if (id === "emoji" && ctx.editable) out.push({ id, label: "Emoji…", hint: hint("emoji") });
      else if (id === "copyImage" && ctx.img && /^https?:|^data:|^blob:/.test(ctx.img.currentSrc || ctx.img.src || "")) out.push({ id, label: "Copy image address" });
      else if (id === "reload") out.push({ id, label: "Reload page", hint: "F5" });
    }
    return out;
  }

  function buildMenuBox(items, cls) {
    const box = el("div", "panel menu" + (cls ? " " + cls : ""));
    box.setAttribute("role", "menu");
    items.forEach((it, i) => {
      const r = el("div", "mi" + (it.cur ? " cur" : ""));
      r.setAttribute("role", "menuitem");
      r.dataset.i = String(i);
      const ic = el("span", "ic");
      ic.innerHTML = it.check ? `<span class="chk">${icon("check")}</span>` : icon(MENU_ICON[it.id] || "go");
      r.append(ic, el("span", "tt", it.label));
      if (it.sub) { const c = el("span", "hint"); c.innerHTML = icon("chevron"); r.appendChild(c); }
      else if (it.hint) r.appendChild(el("span", "hint", it.hint));
      it.row = r;
      box.appendChild(r);
    });
    for (const t of ["pointerdown", "mousedown", "click", "contextmenu"]) box.addEventListener(t, (e) => { e.stopPropagation(); if (t !== "click") e.preventDefault(); });
    return box;
  }

  function openMenu(ctx, items) {
    closeMenu(); closeEmoji(false);
    ui(); syncVars();
    menu.ctx = ctx; menu.items = items; menu.sel = -1; menu.subOpen = false;
    menu.box = buildMenuBox(items);
    menu.box.addEventListener("mousemove", safe((e) => {
      const r = e.target.closest(".mi");
      if (!r) return;
      const i = +r.dataset.i;
      if (i !== menu.sel) { setMenuSel(i); if (menu.items[i].sub) openSub(); else closeSub(); }
    }));
    menu.box.addEventListener("click", safe((e) => {
      const r = e.target.closest(".mi");
      if (!r) return;
      const it = menu.items[+r.dataset.i];
      if (it.sub) openSub(); else runMenu(it.id);
    }));
    layer.appendChild(menu.box);
    menu.open = true;
    placeNear(menu.box, null, { x: ctx.x + 2, y: ctx.y + 2 });
  }
  function setMenuSel(i) {
    if (menu.items[menu.sel]) menu.items[menu.sel].row.classList.remove("on");
    menu.sel = i;
    if (menu.items[i]) menu.items[i].row.classList.add("on");
  }
  function openSub() {
    const v = menu.ctx && menu.ctx.video;
    if (!v || menu.subOpen) return;
    const cur = v.playbackRate || 1;
    const items = SPEEDS.map((s) => ({ id: "speed", label: s === 1 ? "Normal" : fmtSpeed(s), value: s, check: true, cur: Math.abs(s - cur) < 0.01 }));
    menu.sub = buildMenuBox(items, "sub");
    menu.sub.subItems = items;
    menu.subSel = -1;
    menu.sub.addEventListener("mousemove", safe((e) => { const r = e.target.closest(".mi"); if (r) setSubSel(+r.dataset.i); }));
    menu.sub.addEventListener("click", safe((e) => {
      const r = e.target.closest(".mi");
      if (r) { const s = items[+r.dataset.i].value; const vv = menu.ctx.video; closeMenu(); changeSpeed(vv, s); }
    }));
    layer.appendChild(menu.sub);
    menu.subOpen = true;
    const row = menu.items[menu.sel] ? menu.items[menu.sel].row.getBoundingClientRect() : menu.box.getBoundingClientRect();
    const mb = menu.box.getBoundingClientRect(), w = menu.sub.offsetWidth;
    const x = mb.right + w + 4 > innerWidth ? mb.left - w - 2 : mb.right + 2;
    placeNear(menu.sub, null, { x, y: row.top - 5 });
  }
  function setSubSel(i) {
    const items = menu.sub && menu.sub.subItems;
    if (!items) return;
    if (items[menu.subSel]) items[menu.subSel].row.classList.remove("on");
    menu.subSel = clamp(i, 0, items.length - 1);
    items[menu.subSel].row.classList.add("on");
  }
  function closeSub() {
    if (menu.sub) menu.sub.remove();
    menu.sub = null; menu.subOpen = false; menu.subSel = -1;
  }
  function closeMenu() {
    if (!menu.open) return;
    closeSub();
    if (menu.box) menu.box.remove();
    menu.box = null; menu.open = false; menu.items = [];
  }
  // Keys while the menu is open (it never takes focus, so the caret/selection stay put).
  function menuKey(e) {
    const k = e.key, n = menu.items.length;
    if (MOD_KEYS.has(k)) return false;
    if (menu.subOpen) {
      const items = menu.sub.subItems;
      if (k === "ArrowDown") setSubSel(menu.subSel + 1 >= items.length ? 0 : menu.subSel + 1);
      else if (k === "ArrowUp") setSubSel(menu.subSel <= 0 ? items.length - 1 : menu.subSel - 1);
      else if (k === "ArrowLeft" || k === "Escape") closeSub();
      else if (k === "Enter" || k === " ") { if (menu.subSel >= 0) { const s = items[menu.subSel].value, v = menu.ctx.video; closeMenu(); changeSpeed(v, s); } }
      else { closeMenu(); return false; }
      return true;
    }
    if (k === "ArrowDown") setMenuSel(menu.sel + 1 >= n ? 0 : menu.sel + 1);
    else if (k === "ArrowUp") setMenuSel(menu.sel <= 0 ? n - 1 : menu.sel - 1);
    else if (k === "Home") setMenuSel(0);
    else if (k === "End") setMenuSel(n - 1);
    else if (k === "ArrowRight") { if (menu.items[menu.sel] && menu.items[menu.sel].sub) { openSub(); setSubSel(0); } }
    else if (k === "Enter" || k === " ") {
      const it = menu.items[menu.sel];
      if (it && it.sub) { openSub(); setSubSel(0); } else if (it) runMenu(it.id);
    } else if (k === "Escape") closeMenu();
    else { closeMenu(); return false; }
    return true;
  }

  function runMenu(id) {
    const c = menu.ctx;
    closeMenu();
    if (!c) return;
    const pageUrl = absUrl(location.href);
    switch (id) {
      case "copy": copyText(c.text).then((ok) => { if (!ok) toast("Couldn't copy"); }); break;
      case "paste":
        if (!navigator.clipboard || !navigator.clipboard.readText) { toast("Press Ctrl+V to paste"); break; }
        navigator.clipboard.readText().then((t) => { if (t) insertInto(c.editable, t, c.range); })
          .catch(() => toast("Press Ctrl+V to paste"));
        break;
      case "copyLink": {
        const u = c.link || pageUrl;
        if (u) copyText(u.href).then((ok) => toast(ok ? "Link copied" : "Couldn't copy"));
        break;
      }
      case "openBrowser": {
        const u = c.link || pageUrl;
        if (u) { post({ type: "openExternal", url: u.href }); toast("Opening in your browser"); }
        break;
      }
      case "bookmark":
        if (c.link && isInternal(c.link)) bookmark(c.link.pathname, c.linkText || c.link.pathname);
        else bookmark();
        break;
      case "save": window.__treoSavePost?.(c.video || c.img); break;
      case "pip": pip(c.video); break;
      case "emoji": openEmoji(c.editable, c.range, { x: c.x, y: c.y }); break;
      case "copyImage": {
        const src = c.img && (c.img.currentSrc || c.img.src);
        if (src) copyText(src).then((ok) => toast(ok ? "Image address copied" : "Couldn't copy"));
        break;
      }
      case "reload": location.reload(); break;
    }
  }

  on(window, "contextmenu", (e) => {
    if (!look.customMenu || e.shiftKey) { closeMenu(); return; }
    if (inUi(e)) return;
    const ctx = contextOf(e);
    const items = menuItemsFor(ctx);
    if (!items.length) { closeMenu(); return; }
    e.preventDefault();
    openMenu(ctx, items);
  }, true);
  on(window, "pointerdown", (e) => {
    if (inUi(e)) return;
    if (menu.open) closeMenu();
    if (E.open) closeEmoji(false);
  }, true);
  on(window, "blur", () => closeMenu());

  // ================================================================ drafts
  const threadId = (p) => { const m = /^\/direct\/t\/([^/?#]+)/.exec(p == null ? location.pathname : p); return m ? m[1] : ""; };
  const COMPOSER_SEL = "div[aria-label=\"Message\"][contenteditable=\"true\"], [contenteditable=\"true\"][role=\"textbox\"]";
  function findComposer() {
    const scopes = [document.querySelector("main, [role=\"main\"]"), document].filter(Boolean);
    for (const s of scopes) {
      for (const n of s.querySelectorAll(COMPOSER_SEL)) {
        if (n.closest("[data-treo-off]")) continue;
        const r = n.getBoundingClientRect();
        if (r.width > 0 && r.height > 0) return n;
      }
    }
    return null;
  }
  const isComposer = (n) => !!n && n.isContentEditable && !!n.matches && n.matches(COMPOSER_SEL) && !n.closest("[data-treo-off]");
  // The composer's text, one line per paragraph (Lexical keeps each line in its own <p>).
  function editorText(n) {
    const blocks = n.querySelectorAll(":scope > p, :scope > div");
    return blocks.length ? Array.from(blocks, (b) => b.textContent).join("\n") : n.textContent || "";
  }
  const D = { timer: 0, pending: null, revision: 0, restoring: false, restore: null };
  window.__treoClearDrafts = safe(() => {
    clearTimeout(D.timer); D.timer = 0;
    D.pending = null;
    D.restore = null;
    D.revision += 1;
    const storage = window.localStorage;
    for (const key of Object.keys(storage)) if (key.startsWith(DRAFT_PREFIX)) storage.removeItem(key);
  });
  function flushDraft() {
    clearTimeout(D.timer); D.timer = 0;
    const p = D.pending;
    D.pending = null;
    if (!p) return;
    if (p.text.trim()) ls.set(DRAFT_PREFIX + p.id, p.text);
    else ls.del(DRAFT_PREFIX + p.id);
  }
  on(document, "input", (e) => {
    if (!look.drafts || D.restoring) return;
    const id = threadId();
    if (!id) return;
    const n = e.target && e.target.isContentEditable ? editRoot(e.target) : null;
    if (!isComposer(n)) return;
    if (D.pending && D.pending.id !== id) flushDraft();
    D.revision += 1;
    D.pending = { id, text: editorText(n).replace(/\s+$/, "").slice(0, 20000) };
    clearTimeout(D.timer);
    D.timer = setTimeout(safe(flushDraft), 400);
  }, true);
  function draftKeydown(e) {
    if (!look.drafts || e.key !== "Enter" || e.shiftKey || e.isComposing) return;
    const n = e.target && e.target.isContentEditable ? editRoot(e.target) : null;
    if (isComposer(n)) checkDraftSent(n);
  }
  on(document, "click", (e) => {
    if (!look.drafts || !threadId()) return;
    const button = e.target.closest?.("button, [role=button]");
    if ((button?.getAttribute("aria-label") || button?.textContent || "").trim() === "Send") {
      const editor = findComposer();
      if (editor) checkDraftSent(editor);
    }
  }, true);
  function checkDraftSent(n) {
    const id = threadId(), revision = D.revision;
    if (!id) return;
    // A successful send empties the composer. Edits after the click belong to a new draft.
    const check = safe(() => {
      if (!look.drafts || threadId() !== id || D.revision !== revision) return;
      const editor = n.isConnected ? n : findComposer();
      if (!editor || editorText(editor).trim()) return;
      clearTimeout(D.timer); D.timer = 0; D.pending = null;
      ls.del(DRAFT_PREFIX + id);
    });
    setTimeout(check, 120); setTimeout(check, 600);
  }
  function scheduleRestore(id) {
    const r = look.drafts && id && ls.get(DRAFT_PREFIX + id) ? { id, revision: D.revision, tries: 0 } : null;
    D.restore = r;
    if (r) setTimeout(safe(() => tryRestore(r)), 300);
  }
  // Put a saved draft back into an empty composer, without ever fighting the user.
  function tryRestore(r) {
    if (D.restore !== r) return; // superseded (another thread, or done)
    if (threadId() !== r.id || !look.drafts) { D.restore = null; return; }
    const again = () => { if (++r.tries < 40) setTimeout(safe(() => tryRestore(r)), 250); else if (D.restore === r) D.restore = null; };
    if (D.revision !== r.revision) { D.restore = null; return; } // the user started typing: leave it alone
    const text = ls.get(DRAFT_PREFIX + r.id);
    if (!text) { D.restore = null; return; }
    if (document.hidden) return again();
    const n = findComposer();
    if (!n) return again();
    if (editorText(n).trim()) { D.restore = null; return; } // not empty: never overwrite
    const a = document.activeElement;
    if (a && a !== n && !n.contains(a) && a !== document.body && a !== document.documentElement) return again(); // focus is elsewhere
    try { n.focus({ preventScroll: true }); } catch (_) {}
    if (document.activeElement !== n && !n.contains(document.activeElement)) return again();
    caretToEnd(n);
    D.restoring = true;
    try { document.execCommand("insertText", false, text); } catch (_) {}
    D.restoring = false;
    setTimeout(safe(() => {
      if (D.restore !== r) return;
      if (editorText(n).trim()) { D.restore = null; toast("Draft restored"); }
      else again(); // the editor wasn't ready yet
    }), 80);
  }

  // ================================================================ routes (Focus / Messages-only)
  const MSG_ALLOWED = /^\/(direct|accounts|challenge|legal|privacy|two_factor|call)(\/|$)/;
  function blockedPath(p) {
    if (look.messagesOnly && !MSG_ALLOWED.test(p)) return "messages";
    if (look.focusMode && /^\/(reels?|explore)(\/|$)/.test(p) && !/^\/explore\/search\/keyword(\/|$)/.test(p)) return "focus";
    return "";
  }
  const R = { path: location.pathname, allowed: "", lastEnforce: 0, ready: false };
  function enforce(kind, how) {
    if (document.querySelector('input[type="password"]')) return;
    if (now() - R.lastEnforce < 400) return;
    R.lastEnforce = now();
    toast(kind === "focus" ? "Hidden by Focus mode" : "Messages-only mode is on");
    const back = R.allowed && !blockedPath(R.allowed.split(/[?#]/)[0]) ? R.allowed : "";
    const target = kind === "focus" ? back || "/" : "/direct/inbox/";
    if (how === "push" && back) {
      history.back();
      setTimeout(safe(() => { if (blockedPath(location.pathname)) go(target); }), 700);
    } else go(target);
  }
  function routeCheck(how) {
    const p = location.pathname;
    const prev = R.path;
    R.path = p;
    const kind = blockedPath(p);
    if (kind) { if (R.ready) enforce(kind, how); }
    else R.allowed = p + location.search;
    if (p !== prev || how === "init") onPathChange(prev, p, how === "init");
  }
  function onPathChange(prev, p, first) {
    if (!first && NOTES_INBOX.test(prev) && !NOTES_INBOX.test(p)) clearNotesRequest();
    flushDraft();
    const a = first ? "" : threadId(prev), b = threadId(p);
    if (b && b !== a) scheduleRestore(b);
    if (!b) D.restore = null;
    closeMenu();
    hideBar();
    if (protectedMediaPage()) {
      for (const video of document.getElementsByTagName("video")) restorePlayback(video);
      if (document.pictureInPictureElement) document.exitPictureInPicture().catch(() => {});
    }
    schedule();
  }
  // Wrap (never replace the behaviour of) Instagram's SPA navigation.
  for (const m of ["pushState", "replaceState"]) {
    const orig = history[m];
    if (typeof orig !== "function" || orig.__treo) continue;
    const wrapped = function () {
      if (m === "pushState") { try { if (D.pending) flushDraft(); } catch (e) { oops(e); } }
      const r = orig.apply(this, arguments);
      setTimeout(safe(() => routeCheck(m === "pushState" ? "push" : "replace")), 0);
      return r;
    };
    wrapped.__treo = true;
    try { history[m] = wrapped; } catch (_) {}
  }
  on(window, "popstate", () => setTimeout(safe(() => routeCheck("pop")), 0));
  on(window, "pagehide", flushDraft);

  // ================================================================ keyboard
  const MOD_KEYS = new Set(["Control", "Shift", "Alt", "Meta", "AltGraph", "CapsLock", "NumLock", "ScrollLock", "OS", "Fn", "Hyper", "Super", "Dead", "Unidentified", "Process"]);
  // Same normalisation as config::normalize_combo: Ctrl, Alt, Shift order; letters upper-case;
  // named keys as KeyboardEvent.key ("Space", "Escape", "ArrowLeft", "F5"); punctuation as is.
  function comboOf(e) {
    let k = e.key;
    if (!k || MOD_KEYS.has(k) || e.metaKey) return "";
    const code = e.code || "";
    const base = /^Key([A-Z])$/.exec(code) || /^Digit([0-9])$/.exec(code);
    const foreign = k.length === 1 && !/^[\x20-\x7e]$/.test(k);
    if (base && (e.altKey || e.shiftKey || foreign)) k = base[1];
    else if (k === " " || k === "Spacebar") k = "Space";
    else if (k === "Esc") k = "Escape";
    else if (k.length === 1) k = k.toUpperCase();
    return (e.ctrlKey ? "Ctrl+" : "") + (e.altKey ? "Alt+" : "") + (e.shiftKey ? "Shift+" : "") + k;
  }
  const stop = (e) => { e.preventDefault(); e.stopImmediatePropagation(); };

  function runAction(id) {
    switch (id) {
      case "palette":
        if (P.open) { closePalette(true); break; }
        openPalette(null);
        post({ type: "action", id });
        break;
      case "pip": pip(); break;
      case "emoji": openEmoji(); break;
      case "media": media("toggle"); break;
      case "bookmark": bookmark(); break;
      case "notes": openNotes(); break;
      case "noteMusic": openNotes({ music: true }); break;
      case "noteEmoji": {
        const editor = noteEditor();
        if (editor) openEmoji(editor, saveRange(editor));
        break;
      }
      case "copyNote": {
        const editor = noteEditor();
        const text = editor && (editor.isContentEditable ? editorText(editor) : editor.value);
        if (text?.trim()) copyText(text).then((ok) => toast(ok ? "Note text copied" : "Couldn't copy the note"));
        else toast("Write a note first");
        break;
      }
      case "copyChatForPhone": copyChatForPhone(); break;
      default: post({ type: "action", id });
    }
  }
  // Hub → page: run a page-side action picked from the sidebar, palette or tray.
  // Only actions the page itself performs; everything else lives in the hub.
  const PAGE_ACTIONS = new Set(["pip", "emoji", "media", "bookmark", "notes", "noteMusic"]);
  window.__treoRun = safe((id) => { if (PAGE_ACTIONS.has(id)) runAction(id); });

  on(window, "keydown", (e) => {
    if (e.isComposing || e.keyCode === 229) return;
    if (e.composedPath().some((n) => n.localName === "treo-feed" || n.localName === "treo-export")) return;
    if (menu.open && menuKey(e)) { stop(e); return; }
    if (e.getModifierState && e.getModifierState("AltGraph")) return; // AltGr+key types a character
    const combo = comboOf(e);
    const id = combo && keyMap.get(combo.toLowerCase());
    if (id) {
      const plain = !e.ctrlKey && !e.altKey;
      const fkey = /^F\d{1,2}$/.test(combo.split("+").pop());
      const typing = isEditable(document.activeElement) || (document.activeElement === host);
      if (plain && (!fkey || typing)) { /* plain typing is never a shortcut */ }
      else { stop(e); if (!e.repeat) runAction(id); return; }
    }
    if (!inUi(e) && videoKey(e)) { stop(e); return; }
    draftKeydown(e);
  }, true);

  // ================================================================ applying the look
  function persistLook() {
    const s = JSON.stringify(look);
    if (!ls.set(LOOK_KEY, s)) {
      // Too big for storage with the chat picture: keep the rest.
      const lite = Object.assign({}, look, { chatBg: Object.assign({}, look.chatBg, { image: null }) });
      ls.set(LOOK_KEY, JSON.stringify(lite));
    }
  }
  let lastDark = null;
  function applyLook(prev) {
    rebuildKeys();
    if (prev) {
      const theme = look.theme ? JSON.stringify(look.theme) : "";
      if (theme !== (prev.theme ? JSON.stringify(prev.theme) : "") || look.themeId !== prev.themeId) {
        try { if (typeof window.__treoSetTheme === "function") window.__treoSetTheme(look.theme || null, true); } catch (e) { oops(e); }
      }
      if (look.hideNav !== prev.hideNav) {
        try { if (typeof window.__treoSetHideNav === "function") window.__treoSetHideNav(look.hideNav); } catch (e) { oops(e); }
      }
      if (look.focusMode !== prev.focusMode) toast(look.focusMode ? "Focus mode on: Reels and Explore are hidden" : "Focus mode off");
      else if (look.messagesOnly !== prev.messagesOnly) toast(look.messagesOnly ? "Messages-only mode on" : "Messages-only mode off");
      if (look.videoSpeed !== prev.videoSpeed) {
        ss.del(SPEED_KEY);
        rated = new WeakSet();
        const s = wantedSpeed();
        for (const v of videos()) { rated.add(v); setRate(v, s); }
      }
    }
    lastDark = igDark();
    refreshDocStyle();
    syncVars();
    if (!look.videoControls) hideBar();
    if (!look.customMenu) closeMenu();
    if (!look.drafts) {
      flushDraft();
      D.restore = null;
    }
    if (prev) { R.ready = true; routeCheck("apply"); }
    schedule();
  }
  window.__treoApply = safe((l) => {
    const prev = look;
    look = normLook(l);
    persistLook();
    applyLook(prev);
  });

  // ================================================================ upkeep (one observer, throttled)
  let chatEl = null, chatFallbackAt = 0;
  function findMessageList() {
    const conv = document.querySelector("[aria-label^=\"Messages in conversation\"]");
    if (conv) return conv;
    if (chatEl && chatEl.isConnected && !chatEl.matches("[aria-label^=\"Messages in conversation\"]")) return chatEl;
    if (now() - chatFallbackAt < 2000) return null;
    chatFallbackAt = now();
    const main = document.querySelector("main, [role=\"main\"]");
    if (!main) return null;
    let best = null, area = 0;
    for (const d of main.querySelectorAll("div")) {
      if (d.scrollHeight <= d.clientHeight + 20 || d.closest("[data-treo-off]")) continue;
      if (!/(auto|scroll)/.test(getComputedStyle(d).overflowY)) continue;
      const a = d.clientWidth * d.clientHeight;
      if (a > area) { area = a; best = d; }
    }
    return best;
  }
  function syncChatBg() {
    const want = look.chatBg.kind !== "none" && DIRECT_T.test(location.pathname) ? findMessageList() : null;
    if (chatEl && chatEl !== want) chatEl.removeAttribute(CHATBG);
    if (want && !want.hasAttribute(CHATBG)) want.setAttribute(CHATBG, "");
    chatEl = want;
  }

  let tickTimer = 0;
  function schedule() { if (!tickTimer) tickTimer = setTimeout(safe(tick), 300); }
  function tick() {
    tickTimer = 0;
    attachDocStyle();
    if (document.hidden) return;
    if (location.pathname !== R.path) routeCheck("mutation");
    if (host && !host.isConnected && document.documentElement) document.documentElement.appendChild(host);
    syncChatBg();
    if (vb.v && (!vb.v.isConnected || !isPlaybackVideo(vb.v))) {
      restorePlayback(vb.v);
      hideBar();
    }
    if (E.open && E.target && !E.target.isConnected) E.target = null;
    if (!look.theme) {
      const d = igDark();
      if (d !== lastDark) { lastDark = d; refreshDocStyle(); syncVars(); }
    }
  }
  // Observes `document` itself so the style goes in as soon as <html> exists (before paint).
  new MutationObserver(safe(() => { if (!docStyle.isConnected) attachDocStyle(); schedule(); }))
    .observe(document, { childList: true, subtree: true });
  on(document, "visibilitychange", () => {
    if (document.hidden) { flushDraft(); hideBar(); closeMenu(); }
    else { schedule(); if (location.pathname !== R.path) routeCheck("poll"); }
  });
  try { matchMedia("(prefers-color-scheme: dark)").addEventListener("change", safe(() => { lastDark = null; schedule(); })); } catch (_) {}

  // ================================================================ start
  applyLook(null);
  routeCheck("init");
  const ready = safe(() => {
    post({ type: "enhancementsReady" });
    resumeNotes();
    setTimeout(safe(() => {
      if (R.ready) return;
      R.ready = true;
      const kind = blockedPath(location.pathname);
      if (kind) enforce(kind, "init");
    }), 450);
    schedule();
  });
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", ready, { once: true });
  else ready();
})();
