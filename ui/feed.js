// Local feed controls for Treogram's visible Instagram webview. Only work with posts
// Instagram has already loaded. Never reorder React's nodes or send Instagram reactions.
(() => {
  "use strict";

  const POLICY = /*__FEED_POLICY__*/null ?? require("./dev/feed-policy.cjs");
  const STORAGE = "treogram-feed-v1";
  const TOPICS = ["hide", "less", "more"];
  const RULES = [...TOPICS, "blocked"];
  const AI_MODES = [
    ["human", "Human only", "Hide posts with an AI disclosure."],
    ["less", "Less AI", "Hide about four in five posts with an AI disclosure."],
    ["mixed", "AI + human", "Show both labeled and unlabeled posts."],
    ["more", "More AI", "Highlight AI disclosures and hide about two in three unlabeled posts."],
    ["only", "AI only", "Show only posts with an AI disclosure."],
  ];
  const LIMIT = 100, HISTORY = 100;
  const clean = (s) => typeof s === "string" ? s.normalize("NFKC").toLowerCase()
    .replace(/[\u200b-\u200f\u202a-\u202e\u2066-\u2069\ufeff]/g, "").replace(/\s+/g, " ").trim() : "";
  const handle = (s) => {
    const name = clean(s).replace(/^@/, "");
    return /^[a-z0-9_](?:[a-z0-9_.]{0,28}[a-z0-9_])?$/.test(name) && !name.includes("..") ? name : "";
  };
  const term = (s) => {
    const value = clean(s);
    return value.length <= 48 && !/[@,\x00-\x1f]/.test(value) && value !== "#" ? value : "";
  };
  const list = (a, n) => Array.isArray(a) ? a.slice(0, n) : [];

  function addRule(state, kind, input) {
    const name = kind === "blocked" ? handle(input) : term(input);
    if (!name || state[kind].includes(name) || state[kind].length >= LIMIT) return false;
    if (kind !== "blocked") {
      for (const k of TOPICS) state[k] = state[k].filter(t => t !== name);
    }
    state[kind].push(name);
    return true;
  }

  // Stored data comes from the page origin. Rebuild a small known schema on every load.
  function readState(data) {
    const s = {
      enabled: data?.enabled !== false, controls: data?.controls !== false,
      ai: AI_MODES.some(([key]) => data?.ai === key) ? data.ai : "mixed",
      ads: data?.ads === true, suggestions: data?.suggestions === true,
      variety: [35, 65, 100].includes(data?.variety) ? data.variety : 35,
      hide: [], blocked: [], more: [], less: [], votes: [],
    };
    for (const k of [...RULES].reverse()) {
      for (const raw of list(data?.[k], LIMIT)) addRule(s, k, raw);
    }
    for (const v of list(data?.votes, HISTORY)) {
      if (typeof v?.id !== "string" || !/^[a-z0-9]{1,10}$/.test(v.id) || ![1, -1].includes(v.dir)) continue;
      if (s.votes.some(other => other.id === v.id)) continue;
      s.votes.push({ id: v.id, dir: v.dir, user: handle(v.user), tags: list(v.tags, POLICY.max_tags).map(term).filter(Boolean) });
    }
    return s;
  }

  // A deterministic sample per post keeps the occasional exception stable on scroll/reload.
  function hash(value) {
    let n = 2166136261;
    for (const c of value) n = Math.imul(n ^ c.codePointAt(0), 16777619);
    return (n ^ (n >>> 16)) >>> 0;
  }
  const stop = new Set(("about after again also always another because been before being best click could comment comments days even every first from follow following friends good great have here hours into just know last like liked likes link love make more music never next only original other over people photo photos please post posts really reel reels right seconds share should show some sponsored suggested tags than that their them then there these they this time today video videos view views want what when where which will with would your audio instagram").split(" "));
  function signals(text) {
    // Prefer deliberate hashtags. Keep only a few distinctive terms, never whole captions.
    const tags = [...new Set(text.match(/#[\p{L}\p{N}_]+/gu) || [])].filter(t => t.length <= 48);
    if (tags.length) return tags.slice(0, POLICY.max_tags);
    const words = text.replace(/(?:https?:\/\/|@)\S+/g, "").match(/[\p{L}\p{M}]{4,32}/gu) || [];
    return [...new Set(words.filter(w => !stop.has(w)))].sort((a, b) => b.length - a.length).slice(0, 3);
  }

  function matches(text, word) {
    if (!word) return false;
    // Match whole words ("art" must not match "party"), without interpreting user regex.
    // Don't require a space between words in languages normally written without them.
    if (unsegmented.test(word)) return text.includes(word);
    const wordChar = /[\p{L}\p{N}_]/u;
    for (let start = text.indexOf(word); start >= 0; start = text.indexOf(word, start + 1)) {
      if (wordChar.test(word[0]) && wordChar.test(text[start - 1] || "")) continue;
      if (wordChar.test(word.at(-1)) && wordChar.test(text[start + word.length] || "")) continue;
      return true;
    }
    return false;
  }

  function castVote(state, post, dir) {
    const index = state.votes.findIndex(v => v.id === post.id);
    if (index >= 0 && state.votes.splice(index, 1)[0].dir === dir) return;
    state.votes.unshift({ id: post.id, dir, user: post.user, tags: post.tags });
    state.votes.length = Math.min(HISTORY, state.votes.length);
  }

  // A disclosure can also mean an AI edit. Don't guess from the creator, pixels,
  // tool names, an ordinary discussion of AI, or the absence of a label.
  function aiDisclosure(raw) {
    const value = clean(raw).replace(/[\u2010-\u2015]/g, "-");
    if (!value) return false;
    if (/^(ai info|ai information|made with ai|created with ai|generated by ai|ai[- ]generated(?: content| image| video| art)?)[.!]?$/.test(value)) return true;
    if (/\b(?:no|not|isn't|isn’t|never|without)\s+(?:made with |generated by |created with )?#?ai\b/.test(value)) return false;
    if (/(?:^|[\s,.])#(?:aigenerated|ai_generated|generatedbyai|madebyai|madewithai|aiart|aivideo)(?![\p{L}\p{N}_])/u.test(value)) return true;
    return /(?:^|[.!·|]\s*)(?:this (?:image|video|artwork|reel|post) (?:is |was )?)?(?:made with ai|created with ai|generated by ai|ai[- ]generated(?: content| image| video| art)?)(?:[.!·|]|$)/.test(value);
  }

  // Compile the vote history once per preference change. One scan of a caption
  // then finds all matching votes, including repeated terms across creators.
  const simpleWord = /^[\p{L}\p{N}_]+$/u;
  const unsegmented = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}]/u;
  function indexVotes(s) {
    const own = new Map(), creators = new Map(), words = new Map(), phrases = new Map();
    let boosted = s.more.length > 0;
    s.votes.forEach((vote, i) => {
      own.set(vote.id, vote.dir);
      if (vote.user && !creators.has(vote.user)) creators.set(vote.user, vote.dir);
      if (vote.dir > 0 && (vote.user || vote.tags.length)) boosted = true;
      for (const tag of vote.tags) {
        const topic = tag.replace(/^#/, "");
        const index = simpleWord.test(topic) && !unsegmented.test(topic) ? words : phrases;
        if (!index.has(topic)) index.set(topic, []);
        index.get(topic).push(i);
      }
    });
    return { own, creators, words, phrases, boosted, counts: new Uint8Array(s.votes.length) };
  }

  function affinity(s, p, index) {
    if (s.less.some(t => matches(p.text, t))) return -1;
    if (s.more.some(t => matches(p.text, t))) return 1;
    const { creators, words, phrases, counts } = index;
    if (creators.has(p.user)) return creators.get(p.user);
    if (!p.text || (!words.size && !phrases.size)) return 0;
    counts.fill(0);
    if (words.size) {
      const tokens = new Set(p.text.match(/[\p{L}\p{N}_]+/gu));
      for (const token of tokens) {
        const hits = words.get(token);
        if (hits) for (const i of hits) counts[i]++;
      }
    }
    for (const [topic, hits] of phrases) {
      if (matches(p.text, topic)) for (const i of hits) counts[i]++;
    }
    // History is newest first, so a tie never replaces an earlier match.
    let score = 0;
    for (let i = 0; i < counts.length; i++) {
      if (counts[i] > Math.abs(score)) score = s.votes[i].dir * counts[i];
    }
    return score;
  }

  function decide(s, p, index = indexVotes(s)) {
    if (!s.enabled) return "";
    const blocked = p.user && s.blocked.includes(p.user);
    const hidden = !blocked && s.hide.some(t => matches(p.text, t));
    const flags = (blocked ? 1 : 0) | (hidden ? 2 : 0) |
      (s.ads && p.ad ? 4 : 0) | (s.suggestions && p.suggestion ? 8 : 0);
    const rule = POLICY.modes[s.ai][p.ai ? 1 : 0];
    if (POLICY.hard[flags] || rule.always) return POLICY.hard[flags] || rule.always;
    const own = index.own.get(p.id);
    if (own) return own > 0 ? "liked" : "disliked";
    if (rule.reduce_ai && hash("ai:" + p.id) % rule.reduce_ai) return "ai";
    const score = affinity(s, p, index);
    if (score > 0) return "match";
    if (score < 0) return hash("less:" + p.id) % POLICY.keep_one_in ? "less" : "";
    if (rule.neutral) return rule.neutral;
    if (rule.reduce_unmarked && hash("ai:" + p.id) % rule.reduce_unmarked) return "unmarked";
    return index.boosted && p.text && hash("variety:" + p.id) % 100 >= s.variety ? "other" : "";
  }

  function proposed(state, data) {
    const edits = [];
    for (const kind of TOPICS) {
      for (const value of list(data?.[kind], 12)) {
        const topic = term(value);
        if (!topic || TOPICS.some(k => state[k].includes(topic)) || edits.some(e => e.topic === topic)) continue;
        if (state[kind].length + edits.filter(e => e.kind === kind).length >= LIMIT) break;
        edits.push({ kind, topic });
      }
    }
    return edits;
  }

  if (typeof window === "undefined") {
    if (typeof module === "object") module.exports = { readState, addRule, hash, matches, signals, castVote, indexVotes, decide, proposed, aiDisclosure };
    return;
  }
  if (window.top !== window || window.__TREO_ROLE !== "main" || window.__treoFeed) return;
  const testing = location.protocol === "file:" || ["localhost", "127.0.0.1"].includes(location.hostname);
  if (!testing && !(location.protocol === "https:" && /(^|\.)instagram\.com$/i.test(location.hostname))) return;
  const debug = testing && window.__TREO_DEBUG;
  function load() {
    try { return readState(JSON.parse(localStorage.getItem(STORAGE))); } catch (_) { return readState(); }
  }
  let state = load();
  let voteIndex = indexVotes(state);
  let transient = false;
  const toast = message => window.__treoToast?.(message);
  function save(message) {
    try {
      localStorage.setItem(STORAGE, JSON.stringify(state));
      transient = false;
    } catch (_) {
      transient = true;
    }
    refresh(true);
    if (transient || message) toast(transient ? "Couldn’t save this change. It lasts until you reload." : message);
  }

  const SECTIONS = { hide: "Hide topics", blocked: "Block accounts", more: "Show more", less: "Show less" };
  const REASONS = {
    blocked: "Blocked account", hide: "Hidden topic", ad: "Sponsored", suggestion: "Suggested",
    ai: "AI disclosure", unmarked: "No AI disclosure",
    disliked: "Super disliked", less: "Less like this", other: "Outside your mix",
  };
  const paths = {
    more: "M12 2 15.1 8.5 22 9.5 17 14.4 18.2 21.3 12 18 5.8 21.3 7 14.4 2 9.5 8.9 8.5Z",
    less: "M16 4H6.5a2 2 0 0 0-2 1.6l-1.6 7A2 2 0 0 0 5 15h5l-.7 4.5c-.3 2.1 2.2 2.8 3.2 1.1l4-7V4H21v10h-4.5",
    hide: "M3 3l18 18M10 5.3 12 5q6.5 0 10 7l-3 4m-3.5 2.2L12 19Q5.5 19 2 12l3-4m5 2a3 3 0 0 0 4 4",
    blocked: "M21 12A9 9 0 1 1 3 12a9 9 0 1 1 18 0M6 6l12 12",
    download: "M12 3v12m-5-5 5 5 5-5M4 15v4q0 2 2 2h12q2 0 2-2v-4",
    tune: "M3 7h3m4 0h11M3 17h11m4 0h3M6 7a2 2 0 1 0 4 0a2 2 0 1 0-4 0m8 10a2 2 0 1 0 4 0a2 2 0 1 0-4 0",
    close: "M6 6l12 12M6 18 18 6",
  };
  const el = (tag, cls, text) => {
    const n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text != null) n.textContent = text;
    return n;
  };
  function icon(name) {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("aria-hidden", "true");
    const path = document.createElementNS(svg.namespaceURI, "path");
    path.setAttribute("d", paths[name]);
    svg.append(path);
    return svg;
  }
  function button(label, name, action, cls, hideLabel = false) {
    const b = el("button", cls);
    b.type = "button";
    b.title = label;
    b.setAttribute("aria-label", label);
    if (name) b.append(icon(name));
    if (!hideLabel) b.append(el("span", "", label));
    b.onclick = event => {
      event.preventDefault();
      action(event);
    };
    return b;
  }

  const css = `
:host{all:initial;display:block!important;visibility:visible!important;direction:ltr!important}
:host(:not([data-float])){align-self:stretch;width:100%}
*{box-sizing:border-box}
.wrap{font:400 var(--fs,13px)/1.4 var(--font,system-ui);color:var(--text,#222);text-align:left;-webkit-font-smoothing:antialiased}
svg{display:block;flex:none;width:17px;height:17px;fill:none;stroke:currentColor;stroke-width:1.8;stroke-linecap:round;stroke-linejoin:round}
button,select,input{font:inherit;color:inherit;border:0;background:none;margin:0;min-width:0}
button,select,input[type=checkbox]{cursor:pointer}
button{display:inline-flex;align-items:center;justify-content:center;gap:6px;padding:6px 9px;border-radius:max(5px,var(--radius));font-weight:550;line-height:1.3}
button:hover{background:var(--hi);color:var(--text)}
button span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
:focus-visible{outline:2px solid var(--accent);outline-offset:-2px}
.grow{flex:1;min-width:0}
.row,.tools,header,footer,.line{display:flex;align-items:center;gap:6px}
.row{min-width:0;padding:5px 0;gap:2px;font-size:.94em;color:var(--text);container-type:inline-size}
.row button{min-width:34px;min-height:34px;flex:none;padding:6px 8px;transition:background .15s,color .15s,transform .15s}
.row button:active{transform:scale(.94)}
.row button svg{width:19px;height:19px}
.row .up svg{color:var(--accent)}
.row .down svg{color:var(--danger)}
.row button[aria-pressed=true],.hit{color:var(--accent)}
.row button[aria-pressed=true] svg{fill:currentColor}
.row button[aria-pressed=true]{background:color-mix(in srgb,var(--accent) 14%,transparent)}
.row .up[aria-pressed=true] svg{animation:star .26s cubic-bezier(.23,1,.32,1)}
@keyframes star{0%{transform:scale(.8)}50%{transform:scale(1.17)}}
.row.hidden{padding:5px 6px}
.reason{min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;flex:1;margin-left:5px}
@container (max-width:490px){.row:not(.hidden) button{flex-direction:column;font-size:11px;gap:4px;padding:4px;flex:1}.row:not(.hidden) .grow{display:none}}
@container (max-width:323px){.row:not(.hidden) button span,.row .hit{display:none}}
.player .row{padding:0;font-size:12px;justify-content:space-around}
.player .row .grow,.player .hit{display:none}
.player .row svg{width:18px;height:18px}
:host([data-away]){display:none!important}
.float .row{container-type:normal;color:white;background:rgba(10,12,17,.76);border-radius:22px;padding:4px;gap:0;width:max-content;max-width:100%}
.float .row button[aria-pressed=true],.float .hit{color:#8bd3ff}
.float .row button:hover{background:rgba(255,255,255,.2);color:white}
.float .row .grow{display:none}
.float .hidden{padding:6px 10px;gap:4px}
.rail .row{background:rgba(17,18,25,.91);border:1px solid #ffffff29;border-radius:18px;backdrop-filter:blur(14px);box-shadow:0 4px 18px #0002;flex-direction:column;padding:4px;gap:1px}
.rail .row button{flex-direction:column;gap:5px;font:550 11px/1.2 "Segoe UI",system-ui,sans-serif;color:white;width:78px;height:58px;padding:4px 1px;border-radius:13px}
.rail .row svg{width:22px;height:22px;stroke-width:1.95}
.rail .row .up svg{color:#ffcc68}
.rail .row .down svg{color:#ff99ad}
.rail .row .up[aria-pressed=true]{color:#ffda94;background:#ffce6a25}
.rail .row .hit{display:none}
.rail.flat .row{flex-direction:row}
.rail.flat .row button{width:clamp(40px,21vw,78px);height:49px}
.rail.small .row button{width:42px;height:40px}
.rail.small .row button span{display:none}
.rail{animation:railIn .19s cubic-bezier(.2,.75,.25,1)}
@keyframes railIn{from{opacity:0;transform:translateX(4px)}}
dialog[open]{animation:feedIn .18s cubic-bezier(.2,.8,.2,1)}
@keyframes feedIn{from{opacity:0;transform:translateY(5px) scale(.994)}}
:host([data-static]) *{transition:none!important;animation:none!important}
@media (prefers-reduced-motion:reduce){*{transition:none!important;animation:none!important}}
dialog{padding:0;border:1px solid var(--sep);border-radius:calc(10px + var(--radius));background:var(--elev);color:var(--text);box-shadow:0 18px 80px rgba(0,0,0,.28);width:min(490px,calc(100vw - 24px));max-width:none;max-height:calc(100vh - 32px);overscroll-behavior:contain}
dialog[open]{display:flex;flex-direction:column}
dialog::backdrop{background:rgba(9,12,18,.52)}
header{padding:18px 20px 15px;border-bottom:1px solid var(--sep);gap:12px}
header .mark{padding:10px;background:var(--hi);border-radius:50%;color:var(--accent)}
header .mark svg{width:20px;height:20px}
h2,h3,p{margin:0}
h2{font-size:1.4em;letter-spacing:-.025em}
h3{font-size:1em;margin-bottom:8px}
p{color:var(--sub);font-size:.94em}
section{padding:17px 20px}
section+section{border-top:1px solid var(--sep)}
.ai-mode .line{flex-wrap:wrap}
.ai-mode .line span{font-weight:650;min-width:max-content}
.ai-mode select{min-width:min(145px,100%)}
main{overflow:auto;overscroll-behavior:contain;scrollbar-width:thin}
footer{border-top:1px solid var(--sep);padding:12px 16px;flex-wrap:wrap}
.tools{flex-wrap:wrap;row-gap:8px}
select,input[type=text]{border:1px solid var(--sep);border-radius:max(6px,var(--radius));padding:8px;background:var(--bg)}
select{max-width:100%}
input[type=text]{width:100%;flex:1 1 145px}
input[type=checkbox]{accent-color:var(--accent);width:16px;height:16px;flex:none}
.primary{background:var(--text);color:var(--bg);padding:9px 14px}
.primary:hover{background:var(--text);color:var(--bg);opacity:.87}
.line{gap:12px;min-height:38px}
.line span{overflow-wrap:anywhere}
label.line{cursor:pointer}
.chip{border:1px solid var(--sep);max-width:100%;font-size:.94em;padding:5px 9px;border-radius:16px}
.chip svg{width:14px;height:14px}
.chip.remove{flex-direction:row-reverse}
.pills{display:flex;flex-wrap:wrap;gap:6px;margin-top:8px}
.subhead{display:flex;align-items:center;gap:7px;font-weight:600;color:var(--sub);margin-top:16px;font-size:.95em}
.subhead svg{width:15px;height:15px}
.msg{margin-top:9px}
.danger svg{color:var(--danger)}
details{margin-top:14px}
summary{cursor:pointer;font-weight:550}
summary+p{margin:8px 0}
`;
  const pageCss = el("style", "", `
[data-treo-filtered]{visibility:hidden!important}
[data-treo-filtered="home"]>:not(treo-feed){display:none!important}
[data-treo-filtered]:not([data-treo-filtered="home"])>:not(treo-feed){opacity:0!important;pointer-events:none!important}
[data-treo-position]{position:relative!important}
treo-feed[data-float]{position:absolute!important;left:10px!important;top:12px!important;max-width:calc(100% - 20px)!important;z-index:4!important}
html>treo-feed[data-float="reel"]{position:fixed!important;left:0!important;top:0!important;z-index:2147483645!important;width:max-content!important;transform:translate3d(var(--tx),var(--ty),0)!important}
html>treo-feed[data-away]{display:none!important}
[data-treo-filtered]:not([data-treo-filtered="home"])>treo-feed[data-float]{top:44%!important;left:50%!important;transform:translateX(-50%)!important}
treo-feed[data-float="grid"]{opacity:0!important}
:hover>treo-feed[data-float="grid"],:focus-within>treo-feed[data-float="grid"],[data-treo-filtered]>treo-feed[data-float="grid"]{opacity:1!important}
`);

  let palette = "";
  function createPanel() {
    const host = el("treo-feed");
    host.toggleAttribute("data-static", !!window.__treoReduceMotion?.());
    const root = host.attachShadow({ mode: debug ? "open" : "closed" });
    const look = el("style", "", palette);
    const wrap = el("div", "wrap");
    root.append(look, el("style", "", css), wrap);
    for (const event of ["pointerdown", "mousedown", "pointerup", "mouseup", "click", "dblclick", "keydown", "keyup", "keypress", "contextmenu"]) {
      root.addEventListener(event, e => e.stopPropagation());
    }
    return { host, wrap, look };
  }
  let modal = null;

  function openPanel({ post, edits } = {}) {
    if (!document.documentElement) return;
    modal?.dialog.close();
    palette = window.__treoUiVars?.() || palette;
    const panel = createPanel();
    const dialog = panel.dialog = el("dialog");
    modal = panel;
    panel.wrap.append(dialog);
    const header = el("header"), main = el("main"), footer = el("footer");
    const mark = el("div", "mark"), title = el("div", "grow");
    mark.append(icon("tune"));
    const heading = edits ? "Review suggestions" : "Your feed";
    dialog.setAttribute("aria-label", heading);
    title.append(el("h2", "", heading), el("p", "", "Treogram only · Home, Reels and Explore"));
    header.append(mark, title, button("Close", "close", () => dialog.close(), "", true));
    dialog.append(header, main, footer);
    dialog.onclose = () => {
      panel.host.remove();
      if (modal === panel) modal = null;
    };
    dialog.onclick = e => { if (e.target === dialog) dialog.close(); };
    const section = heading => {
      const n = el("section");
      if (heading) n.append(el("h3", "", heading));
      main.append(n);
      return n;
    };
    function checkbox(name, value, update) {
      const label = el("label", "line");
      const input = el("input");
      input.type = "checkbox";
      input.checked = value;
      input.onchange = () => update(input.checked);
      label.append(el("span", "grow", name), input);
      return label;
    }
    if (edits) {
      const review = section();
      review.append(el("p", "", "Choose what to add. Existing rules stay in place."));
      for (const kind of TOPICS) {
        const group = edits.filter(e => e.kind === kind);
        if (!group.length) continue;
        review.append(el("div", "subhead", SECTIONS[kind]));
        for (const edit of group) {
          edit.enabled = true;
          review.append(checkbox(edit.topic, true, checked => { edit.enabled = checked; }));
        }
      }
      if (!edits.length) review.append(el("p", "msg", "There are no new topics to add."));
      footer.append(el("div", "grow"), button("Cancel", null, () => dialog.close()));
      if (edits.length) footer.append(button("Apply selected", null, () => {
        let count = 0;
        for (const edit of edits) {
          if (edit.enabled && !TOPICS.some(k => state[k].includes(edit.topic)) && addRule(state, edit.kind, edit.topic)) count++;
        }
        dialog.close();
        if (count) save(count + (count === 1 ? " topic added" : " topics added") + (state.enabled ? "" : " · Feed controls paused"));
        else toast("No topics added");
      }, "primary"));
    } else {
      const status = el("p", "msg");
      status.setAttribute("role", "status");
      const report = message => {
        status.textContent = transient ? "Changes only last until reload. Local storage is unavailable." : message;
      };
      function onChange(key, value) {
        state[key] = value;
        save();
        report("Changes saved.");
        describeAiMode();
      }
      const aiSection = section();
      aiSection.className = "ai-mode";
      const aiLabel = el("label", "line"), aiSelect = el("select");
      const aiHelp = el("p", "msg");
      aiHelp.id = "ai-help";
      aiHelp.setAttribute("aria-live", "polite");
      aiSelect.setAttribute("aria-describedby", aiHelp.id);
      for (const [key, name] of AI_MODES) aiSelect.add(new Option(name, key));
      aiSelect.value = state.ai;
      aiSelect.onchange = () => onChange("ai", aiSelect.value);
      aiLabel.append(el("span", "grow", "AI content"), aiSelect);
      aiSection.append(aiLabel, aiHelp);
      function describeAiMode() {
        const detail = AI_MODES.find(([key]) => key === state.ai)[2];
        aiHelp.textContent = (state.enabled ? detail : "Paused. Turn on filters below to apply.") +
          " Treogram checks labels and captions. AI edits can count, and unlabeled posts may still use AI.";
      }
      describeAiMode();
      const group = section();
      const form = el("form", "tools");
      const kind = el("select"), input = el("input");
      kind.setAttribute("aria-label", "Rule type");
      for (const k of RULES) kind.add(new Option(SECTIONS[k], k));
      input.type = "text";
      input.autocomplete = "off";
      input.maxLength = 500;
      function hint() {
        input.placeholder = kind.value === "blocked" ? "@username" : "Word, phrase or #tag";
        input.setAttribute("aria-label", input.placeholder);
      }
      hint();
      kind.onchange = () => { hint(); input.focus(); };
      const add = el("button", "primary", "Add");
      add.type = "submit";
      form.append(kind, input, add);
      const rules = el("div");
      group.append(form, status, rules);

      function renderRules() {
        rules.replaceChildren();
        for (const k of RULES) {
          if (!state[k].length) continue;
          const name = el("div", "subhead");
          name.append(icon(k), SECTIONS[k]);
          const pills = el("div", "pills");
          for (const value of state[k]) {
            const label = (k === "blocked" ? "@" : "") + value;
            const chip = button(label, "close", () => {
              state[k] = state[k].filter(item => item !== value);
              save();
              report("Rule removed.");
              renderRules();
              input.focus();
            }, "chip remove");
            chip.title = "Remove " + label;
            chip.setAttribute("aria-label", chip.title);
            pills.append(chip);
          }
          rules.append(name, pills);
        }
      }
      function addValues(key, raw) {
        const invalid = raw.split(",").filter(v => v.trim() && !addRule(state, key, v));
        save();
        renderRules();
        report(!raw.trim() ? "Enter a rule." : invalid.length ?
          "Remaining entries are duplicates, invalid or exceed the " + LIMIT + " rules per list." :
          (state.enabled ? "Saved for this profile." : "Saved. Turn on filtering below to apply."));
        return invalid.join(", ");
      }
      form.onsubmit = e => {
        e.preventDefault();
        input.value = addValues(kind.value, input.value);
        input.focus();
      };
      report("Separate entries with commas. Click a rule to remove it.");
      renderRules();

      if (post) {
        const context = el("section");
        aiSection.after(context);
        const actions = el("div", "tools");
        if (state.enabled) actions.append(
          button("Super like", "more", () => { dialog.close(); vote(post, 1); }),
          button("Super dislike", "less", () => { dialog.close(); vote(post, -1); }));
        if (post.user && !state.blocked.includes(post.user)) actions.append(button("Block @" + post.user, "blocked", () => {
          if (addRule(state, "blocked", post.user)) {
            dialog.close();
            save(state.enabled ? "Account blocked in Treogram · Unblock in Your feed" : "Account saved · Feed controls paused");
          } else report("Your block list is full.");
        }, "danger"));
        context.append(actions);
        if (post.tags.length) {
          context.append(el("p", "msg", "Hide a topic from this post"));
          const pills = el("div", "pills");
          for (const tag of post.tags) {
            const chip = button(tag, "hide", () => { if (!addValues("hide", tag)) chip.remove(); }, "chip");
            chip.setAttribute("aria-label", "Hide " + tag);
            pills.append(chip);
          }
          context.append(pills);
        }
      }

      const options = section("Feed controls");
      for (const [key, name] of [["enabled", "Apply my filters and feedback"], ["controls", "Show controls on posts"],
        ["ads", "Hide sponsored posts"], ["suggestions", "Hide suggested posts"]]) {
        options.append(checkbox(name, state[key], value => onChange(key, value)));
      }
      const line = el("label", "line"), variety = el("select");
      for (const [value, name] of [[35, "Strong"], [65, "Balanced"], [100, "Highlight only"]]) {
        variety.add(new Option(name, String(value)));
      }
      variety.value = String(state.variety);
      variety.onchange = () => onChange("variety", Number(variety.value));
      line.append(el("span", "grow", "Super like strength"), variety);
      options.append(line, el("p", "msg", "Super likes highlight related posts. Strong folds about two in three unrelated posts, Balanced folds one in three. Super dislikes leave about one in ten similar posts visible."));
      const history = el("details");
      function renderHistory() {
        history.replaceChildren(el("summary", "", "Recent feedback (" + state.votes.length + ")"));
        history.append(el("p", "", "The last 100 votes guide your feed on this device. Remove a vote to undo it."));
        for (const v of state.votes) {
          const row = el("div", "line");
          row.append(icon(v.dir === 1 ? "more" : "less"), el("span", "grow", [v.user ? "@" + v.user : "", ...v.tags].filter(Boolean).join(" · ") || "This post only"),
            button("Undo", null, () => {
              state.votes = state.votes.filter(vote => vote !== v);
              save();
              renderHistory();
            }));
          history.append(row);
        }
        if (state.votes.length) history.append(button("Clear feedback", null, event => {
          const b = event.currentTarget;
          if (b.dataset.confirm) {
            state.votes = [];
            save();
            renderHistory();
          } else {
            b.dataset.confirm = "true";
            b.textContent = "Clear all votes?";
            b.setAttribute("aria-label", b.textContent);
          }
        }));
      }
      renderHistory();
      options.append(history);
      footer.append(el("p", "grow", "Matches detected captions, tags and accounts. Instagram’s recommendations stay unchanged."), button("Done", null, () => dialog.close(), "primary"));
    }
    document.documentElement.append(panel.host);
    dialog.showModal();
  }

  // Collect metadata without relying on Instagram's frequently changing class names.
  const ARTICLE = 'article,[role="article"]';
  const EXCLUDED = '[role="dialog"],[aria-modal="true"],aside,nav,[role="navigation"],[aria-label^="Messages in conversation"]';
  const META_PAGE = /^(?:accounts|about|activity|api|challenge|developer|direct|download|explore|feed|legal|p|privacy|reel|reels|stories|tags|tv|web)$/;
  function linkPath(anchor) {
    try {
      const u = new URL(anchor.getAttribute("href"), testing ? "https://www.instagram.com/" : location.href);
      if (u.protocol === "https:" && /^(?:www\.)?instagram\.com$/i.test(u.hostname)) return u.pathname;
    } catch (_) {}
    return "";
  }
  const shortcode = path => /^\/(?:[\w.]+\/)?(?:p|reels?|tv)\/([\w-]+)\/?$/.exec(path)?.[1] || "";
  function author(path) {
    const name = handle(/^\/([\w.]+)(?:\/(?:p|reels?|tv)\/[\w-]+)?\/?$/.exec(path)?.[1]);
    return META_PAGE.test(name) ? "" : name;
  }
  let nextFallback = Date.now();
  const fallbackIds = new WeakMap();
  function metadata(node) {
    const path = node.matches("a[href]") ? linkPath(node) : "";
    let user = author(path), key = shortcode(path);
    for (const link of node.querySelectorAll("a[href]")) {
      const path = linkPath(link);
      if (!key) key = shortcode(path);
      if (!user && !link.closest('footer,[role="comment"]')) user = author(path);
      if (key && user) break;
    }
    const text = [], caption = [];
    const excluded = '[hidden],[aria-hidden="true"],[role="comment"],[contenteditable],textarea,script,style';
    let ai = aiDisclosure(node.getAttribute("aria-label"));
    for (const label of node.querySelectorAll("[aria-label]")) {
      if (ai) break;
      if (!label.closest(excluded)) ai = aiDisclosure(label.getAttribute("aria-label")?.slice(0, 1000));
    }
    let ad = !!node.querySelector('[aria-label="Sponsored" i]');
    let suggestion = !!node.querySelector('[aria-label="Suggested for you" i]');
    const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
    for (let leaf, count = 0; count < 180 && (leaf = walker.nextNode()); count++) {
      const value = clean(leaf.nodeValue.slice(0, 2200));
      if (!value || leaf.parentElement.closest('svg,script,style,textarea,[contenteditable],time,[role="comment"]')) continue;
      if (!ai && aiDisclosure(value) && !leaf.parentElement.closest(excluded)) ai = true;
      if (value === "sponsored" || /^paid partnership(?: with |$)/.test(value)) ad = true;
      if (value === "suggested for you" || /^because you follow(?: |$)/.test(value)) suggestion = true;
      text.push(value);
      if (value !== user && !leaf.parentElement.closest('header,footer,button,[role="button"]')) caption.push(value);
    }
    for (const image of node.querySelectorAll("img[alt],video[aria-label]")) {
      const alt = clean((image.alt || image.getAttribute("aria-label") || "").slice(0, 1000));
      if (!alt || /profile picture/.test(alt)) continue;
      if (!ai && aiDisclosure(alt) && !image.closest(excluded)) ai = true;
      if (!user) user = handle(/^(?:photo|video|reel) by ([\w.]+) (?:on|in|with) /.exec(alt)?.[1]);
      text.push(alt);
      if (!caption.length && !/^(photo|video|reel) by /.test(alt)) caption.push(alt);
    }
    const combined = text.join(" ").slice(0, 7000);
    const tags = signals(caption.join(" ") || combined).filter(t => t !== user);
    if (!key) {
      const media = node.querySelector("video") || node.querySelector('img:not([alt*="profile picture" i])');
      const file = (media?.poster || media?.src || "").split("?")[0].split("/").pop();
      const date = node.querySelector("time[datetime]")?.dateTime;
      // A lazy-loaded tile with no shortcode, timestamp or media yet must not
      // accidentally inherit a previous vote on a different empty tile.
      if (!file && !date && !fallbackIds.has(node)) fallbackIds.set(node, ++nextFallback);
      key = [user, date || file || fallbackIds.get(node), ...tags].join("|");
    }
    return { id: hash(key).toString(36), user, tags, ai, ad, suggestion, text: combined };
  }

  function candidates() {
    const posts = new Map();
    const path = location.pathname;
    const home = path === "/";
    const explore = /^\/explore\/?$/.test(path);
    const reels = /^\/(?:[\w.]+\/)?reels?(?:\/[\w-]+)?\/?$/.test(path);
    const single = /^\/(?:[\w.]+\/)?p\/[\w-]+\/?$/.test(path);
    if (!home && !explore && !reels && !single) return posts;
    for (const node of document.querySelectorAll(ARTICLE)) {
      if (node.closest(EXCLUDED) && !((single || reels) && window.__treoCanExport?.(node))) continue;
      if (node.parentElement?.closest(ARTICLE)) continue;
      if (reels && node.querySelectorAll("video").length !== 1) continue;
      if (node.querySelector("video,img,a[href]")) posts.set(node, reels ? "reel" : "home");
    }
    if (explore) {
      for (const link of document.querySelectorAll('main a[href],[role="main"] a[href]')) {
        if (!link.closest(ARTICLE + "," + EXCLUDED) && shortcode(linkPath(link)) && link.querySelector("img,video")) posts.set(link, "grid");
      }
    }
    if (reels) {
      for (const video of document.querySelectorAll("video")) {
        if (video.srcObject || posts.has(video.closest(ARTICLE)) || video.closest(EXCLUDED)) continue;
        // Some Reels don't have article markup, a main landmark, or a creator link
        // until after playback starts. Never treat a shared scroller as a single post.
        let root = null;
        for (let n = video.parentElement; n && !n.matches('main,[role="main"],body,html'); n = n.parentElement) {
          if (n.querySelectorAll("video").length !== 1) break;
          root ||= n;
          if (n.matches('[role="listitem"],[aria-posinset]') ||
              [...n.querySelectorAll("a[href]")].some(a => author(linkPath(a)) || shortcode(linkPath(a)))) { root = n; break; }
        }
        if (root) posts.set(root, "reel");
      }
    }
    return posts;
  }

  function vote(post, dir) {
    castVote(state, post, dir);
    const applied = state.votes.some(v => v.id === post.id);
    const topic = post.tags[0] || (post.user && "@" + post.user);
    const message = !applied ? "Feedback removed" : !topic ? (dir > 0 ? "Post highlighted" : "Post hidden") :
      (dir > 0 ? "Showing more like " : "Showing much less like ") + topic;
    save(message + " in Treogram");
  }

  const cards = new Map();
  let railFrame = 0;
  const sizeWatcher = new ResizeObserver(queueRails);
  function queueRails() {
    if (!railFrame && onReels) railFrame = requestAnimationFrame(positionRails);
  }
  let onReels = false;
  // Mount outside Instagram's clipped, transformed scrolling containers. Follow the
  // video itself and leave a lane for Instagram's own like, comment and share icons.
  function positionRails() {
    railFrame = 0;
    const rails = [];
    let active = null, largest = 0;
    for (const card of cards.values()) {
      if (!card.video) continue;
      rails.push(card);
      const r = card.video.getBoundingClientRect();
      const w = Math.min(innerWidth, r.right) - Math.max(0, r.left);
      const h = Math.min(innerHeight, r.bottom) - Math.max(0, r.top);
      if (w < 160 || h < Math.min(120, r.height * .7) || h < 72 || w*h <= largest) continue;
      const target = document.elementFromPoint(Math.max(0,r.left) + w/2, Math.max(0,r.top) + h/2);
      if (target?.closest('[role="dialog"],[aria-modal="true"]') &&
          !target.closest('[role="dialog"],[aria-modal="true"]').contains(card.video)) continue;
      largest = w*h;
      active = card;
      card.rect = r;
    }
    for (const card of rails) {
      const { host, wrap } = card;
      const away = card !== active || !!document.fullscreenElement || document.hidden;
      host.toggleAttribute("data-away", away);
      if (away) continue;
      const r = card.rect, top = Math.max(0,r.top), bottom = Math.min(innerHeight,r.bottom);
      const right = Math.min(innerWidth,r.right), width = right - Math.max(0,r.left);
      const flat = bottom - top < 334, small = (flat && width < 354) || width < 270;
      wrap.classList.toggle("flat", flat);
      wrap.classList.toggle("small", small);
      const outside = !flat && right + 165 < innerWidth;
      const x = outside ? right + 64 : right - host.offsetWidth - 10;
      const y = flat ? top + 9 : top + (bottom - top - host.offsetHeight) * .40;
      host.style.setProperty("--tx", Math.round(Math.max(4,x)) + "px");
      host.style.setProperty("--ty", Math.round(y) + "px");
    }
  }
  for (const event of ["resize","scroll","fullscreenchange","visibilitychange"]) {
    window.addEventListener(event,queueRails,{capture:true,passive:true});
  }

  // Reuse the very same controls on the active player. The placeholder keeps the
  // feed's scroll position stable as the pointer enters or leaves the video.
  let playing = null, dock = null, docked = null, playerPanel = null;
  function player(video, slot) {
    playing = video;
    dock = slot;
    const node = playing?.closest(ARTICLE);
    const card = node && cards.get(node);
    const next = card?.layout === "home" && !node.hasAttribute("data-treo-filtered") && playing.isConnected ? card : null;
    if (docked && docked !== next) {
      if (docked.row?.parentNode === playerPanel.wrap) docked.wrap.replaceChildren(docked.row);
      docked.wrap.style.height = "";
      playerPanel.host.remove();
      docked = null;
    }
    if (!next || !slot) return;
    if (!playerPanel) {
      playerPanel = createPanel();
      playerPanel.wrap.classList.add("player");
    }
    if (docked === next && playerPanel.wrap.firstChild === next.row) return;
    if (!docked) next.wrap.style.height = next.wrap.offsetHeight + "px";
    docked = next;
    playerPanel.look.textContent = palette;
    playerPanel.wrap.replaceChildren(next.row);
    slot.replaceChildren(playerPanel.host);
  }
  function unmark(node, card) {
    if (card.video) sizeWatcher.unobserve(card.video);
    node.removeAttribute("data-treo-filtered");
    node.removeAttribute("data-treo-position");
    card.host.remove();
    cards.delete(node);
  }
  const pause = video => { if (!video.paused && !video.srcObject) video.pause(); };
  document.addEventListener("play", e => {
    if (e.target.tagName === "VIDEO" && e.target.closest("[data-treo-filtered]")) pause(e.target);
  }, true);

  function render(node, layout, card) {
    const p = card.post;
    const result = decide(state, p, voteIndex);
    const canReveal = ["other", "less", "suggestion", "ad", "hide", "ai", "unmarked"].includes(result);
    const hidden = REASONS[result] && !(canReveal && card.shown === result);
    const grid = layout === "grid";
    const download = typeof window.__treoSavePost === "function";
    if (!hidden && !state.controls) { unmark(node, card); return; }
    if (hidden) {
      for (const video of node.querySelectorAll("video")) pause(video);
    }
    const reel = !hidden && layout === "reel" && node.querySelector("video");
    if (card.video !== reel) {
      if (card.video) sizeWatcher.unobserve(card.video);
      card.video = reel;
      if (reel) sizeWatcher.observe(reel);
      card.wrap.classList.toggle("rail", !!reel);
      card.host.toggleAttribute("data-away", !!reel);
      queueRails();
    }
    const parent = reel ? document.documentElement : node;
    if (card.host.parentNode !== parent) parent.append(card.host);
    const signature = [p.id, result, !!hidden, state.enabled, download].join(":");
    if (card.signature === signature) return;
    card.signature = signature;
    if (hidden) node.setAttribute("data-treo-filtered", layout);
    else node.removeAttribute("data-treo-filtered");
    const row = el("div", hidden ? "row hidden" : "row");
    row.setAttribute("role", "group");
    row.setAttribute("aria-label", "Treogram feed controls");
    if (hidden) {
      row.append(icon(result === "blocked" ? "blocked" : "hide"));
      if (!grid) row.append(el("span", "reason", REASONS[result]));
      if (result === "disliked") row.append(button("Undo", null, () => vote(p, -1)));
      if (canReveal) row.append(button(grid ? "Show" : "Show once", null, () => {
        card.shown = result;
        render(node, layout, card);
      }));
    } else {
      if (state.enabled && !grid) {
        const up = button("Super like", "more", () => vote(card.post, 1), "vote up");
        up.title = "Super like · Show more like this in Treogram";
        up.setAttribute("aria-pressed", String(result === "liked"));
        const down = button("Super dislike", "less", () => vote(card.post, -1), "vote down");
        down.title = "Super dislike · Show much less like this in Treogram";
        row.append(up, down);
      }
      row.append(el("span", "grow"));
      if (result === "match") {
        const match = el("span", "hit");
        match.append(icon("more"));
        match.title = "Matches your feed preferences";
        row.append(match);
      }
      if (!grid && download) {
        const save = button("Download media", "download", () => window.__treoSavePost(card.video || (docked === card && playing) || node));
        save.lastChild.textContent = "Download";
        row.append(save);
      }
    }
    const tune = button(hidden ? "Manage filters" : "Tune feed", "tune", () => openPanel(hidden ? {} : { post: card.post }), "", hidden || grid);
    if (!hidden && !grid) tune.lastChild.textContent = "Your feed";
    row.append(tune);
    card.row = row;
    card.wrap.replaceChildren(row);
  }

  let timer = 0, previousPath;
  function refresh(force = false) {
    if (force) voteIndex = indexVotes(state);
    clearTimeout(timer);
    timer = 0;
    if (!document.documentElement) return;
    if (!pageCss.isConnected) document.documentElement.append(pageCss);
    const posts = candidates();
    onReels = [...posts.values()].includes("reel");
    previousPath = location.pathname;
    for (const [node, card] of cards) {
      if (posts.get(node) !== card.layout) unmark(node, card);
    }
    if (!posts.size && !modal) { if (docked) player(null, null); return; }
    palette = window.__treoUiVars?.() || palette;
    if (modal && modal.look.textContent !== palette) modal.look.textContent = palette;
    // Read layout once per batch before mounting overlays in a large Explore grid.
    const staticNodes = new Set();
    for (const [node, layout] of posts) {
      if (layout !== "home" && !cards.has(node) && getComputedStyle(node).position === "static") staticNodes.add(node);
    }
    for (const [node, layout] of posts) {
      let card = cards.get(node);
      if (!card) {
        card = createPanel();
        card.layout = layout;
        if (layout !== "home") {
          if (staticNodes.has(node)) node.setAttribute("data-treo-position", "");
          card.host.dataset.float = layout;
          card.wrap.classList.add("float");
        }
        cards.set(node, card);
      }
      if (card.look.textContent !== palette) card.look.textContent = palette;
      if (card.dirty || !card.post) {
        const next = metadata(node);
        if (card.post?.id !== next.id) card.shown = "";
        card.post = next;
        card.dirty = false;
      } else if (!force && card.host.isConnected) continue;
      if (force) card.shown = "";
      render(node, layout, card);
    }
    if (playing) player(playing, dock);
    queueRails();
  }

  function schedule() {
    if (!timer && !document.hidden) {
      const filtering = state.enabled && (state.ai !== "mixed" || state.blocked.length || state.hide.length || state.ads || state.suggestions);
      timer = setTimeout(() => refresh(), filtering ? 16 : 70);
    }
  }
  new MutationObserver(records => {
    if (location.pathname === previousPath && !cards.size && !modal && !/^\/(?:(?:[\w.]+\/)?(?:explore|reels?|p)\/|$)/.test(previousPath)) return;
    for (const r of records) {
      let node = r.target;
      while (node && !cards.has(node)) node = node.parentNode;
      if (node) cards.get(node).dirty = true;
    }
    schedule();
  }).observe(document, {
    subtree: true, childList: true, characterData: true, attributes: true,
    attributeFilter: ["href", "alt", "src", "poster", "aria-label"],
  });
  window.addEventListener("popstate", schedule);
  window.navigation?.addEventListener("navigatesuccess", schedule);
  document.addEventListener("visibilitychange", schedule);
  window.addEventListener("storage", event => {
    if (event.key === STORAGE || event.key === null) {
      state = load();
      modal?.dialog.close();
      refresh(true);
    }
  });

  window.__treoFeed = Object.freeze({
    player,
    open: () => openPanel(),
    topics: () => Object.fromEntries(TOPICS.map(k => [k, state[k].slice(0, 24)])),
    review: data => openPanel({ edits: proposed(state, data) }),
    clear() {
      modal?.dialog.close();
      state = readState();
      try { localStorage.removeItem(STORAGE); transient = false; }
      catch (_) { transient = true; toast("Couldn’t clear local storage"); }
      refresh(true);
    },
  });
  refresh();
})();
