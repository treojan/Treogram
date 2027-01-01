# Treogram 0.2 — internal spec (shared by everyone working on the overhaul)

Treogram is a Rust app (tao + wry/WebView2) at the repo root. One native window holds three
WebView2 views: **sidebar** (`ui/sidebar.html`), **main** (instagram.com, visible) and **watcher**
(instagram.com, hidden, parked on the inbox to catch messages). Pop-up alert cards are their own
window (`src/popup.rs` + `ui/popup.html`). **New in 0.2:** a separate **Settings window**
(`src/settings.rs` + `ui/settings.html`), an **updater** (`src/http.rs`, `src/updater.rs`), and
**page enhancements** injected into the main Instagram view (`ui/enhance.js`).

`src/main.rs` is the hub: it owns every view and routes all messages. Only the hub edits it.

Design rules for all UI: Treogram has its own identity. Flat surfaces, hairline (1px) separators,
small radius (`var(--radius)`, default 6px), no gradients except the user's theme ring, no glassy
cards, no emoji-as-icons in chrome (inline SVG line icons, 1.75–2px stroke). Small uppercase
section labels (11px, letter-spacing .08em, `--sub` colour). Numbers in `font-variant-numeric:
tabular-nums`. Motion: 120–180ms ease-out; everything respects `.reduced-motion` (no transitions,
no animations). All colours come from CSS variables (below) so themes, high contrast and
colour-blind modes work everywhere.

## CSS variables (sidebar, settings, injected page UI)

`--bg --elev --hi --btn --press --sep --text --sub --dim --accent --accent2 --bubble --ring
--danger --ok --warn --radius --font --pad` (density: `--pad` = 6/10/14px for
compact/comfortable/spacious; row height scale `--row` = 34/42/50px).
Colour-blind modes swap `--danger/--ok/--warn` for safe pairs:
deuteranopia/protanopia → danger `#d55e00`, ok `#0072b2`, warn `#e69f00`;
tritanopia → danger `#d81b60`, ok `#009e73`, warn `#ffb000`. Indicators must also differ by
shape/text, never by colour alone.

## Config

`src/config.rs` (done) holds every setting with defaults and `sanitize()`. Field names are the
keys used in messages below. Read it for the full list. Highlights: `theme`, `custom_themes[]`
(`{id:"custom-…", name, mode:"dark"|"light", colors:{bg,surface,hi,btn,press,sep,text,sub,dim,
accent,accent2,bubble}}`), `density`, `font`, `font_everywhere`, `ui_scale` (80–150), `radius`
(0–14), `sidebar_side`, `sidebar_mode` ("expanded"|"compact"), `sidebar_width` (280–560),
`sidebar_tools`, `sidebar_notes`, `sidebar_filter`, `alert_history`, `collapsed[]`,
`shortcuts[]` (`{label,path}`), `titlebar` ("theme"|"system"|"custom"), `titlebar_color`,
`chat_bg` (`{kind:"none"|"color"|"pattern"|"image", value, dim}`), `app_icon`, `reduced_motion`,
`colorblind`, `high_contrast`, `underline_links`, `drafts`, `custom_menu`, `menu_items[]`,
`video_controls`, `video_speed`, `focus_mode`, `messages_only`, `bookmarks[]`
(`{id,title,path,collection,ts}`), `collections[]`, `keys{action:combo}`, `gpu`, `watcher`,
`trim_when_hidden`, `auto_update`, `update_channel`, `install_on_quit`, `skipped_version`,
`profiles[]` (`{id,name}`), `active_profile`, `quiet{enabled,start,end,allow_priority,
allow_calls}` (minutes after midnight), `muted_chats[]`, `mute_keywords[]`, `card_seconds`,
`notify_missed`, `notify_typing`, `sound_missed`, `custom_sounds[]` (`{id:"custom-…",name}`),
`start_page` ("inbox"|"home"|"last").

Actions (id, label, default key) are `config::ACTIONS`; right-click items are
`config::MENU_ITEMS`. Key combos are normalized strings like `Ctrl+Shift+K`, `Alt+1`, `Ctrl+,`,
`F5` (modifier order Ctrl, Alt, Shift; letter keys upper-case; `Space`, `Escape`, `ArrowLeft`…).
JS must build combos the same way from a KeyboardEvent.

## The "look" object (hub → pages)

Sent to the sidebar (inside its state), to the main Instagram page and to the settings window.

```js
look = {
  themeId: "grape",            // or "instagram" or "custom-…"
  theme: null | { id, name, mode: "dark"|"light", bg, surface, hi, btn, press, sep, text, sub,
                  dim, accent, accent2, bubble, ring },   // null = follow Instagram's own look
  font: "system", fontStack: "\"Segoe UI Variable Text\",\"Segoe UI\",system-ui,sans-serif",
  fontEverywhere: false, density: "comfortable", radius: 6, uiScale: 100,
  reducedMotion: false, colorblind: "none", highContrast: false, underlineLinks: false,
  chatBg: { kind: "none"|"color"|"pattern"|"image", value: "", dim: 30, image: null|"data:image/jpeg;base64,…" },
  focusMode: false, messagesOnly: false, hideNav: true,
  drafts: true, customMenu: true, menuItems: ["copy", …], videoControls: true, videoSpeed: 100,
  keys: { "Ctrl+K": "palette", … }   // combo → action id
}
```

## Main Instagram page

Load `ui/instagram.js` in both tabs. The main page also loads `ui/enhance.js`, `ui/media.js`
and `ui/feed.js` in that order. The visible page exposes `__treoSavePost(element)` for a
browser-managed export and `__treoFeed.open()` for preferences. `__treoFeed.review({more,less,hide})`
shows a selection dialog. Only the user's Apply action adds proposed topics. The browser profile's
`treogram-feed-v1` local storage entry holds rules, switches and up to 100 votes.

Injected as an initialization script, in this order: `window.__TREO_ROLE = "main"|"watcher";
window.__TREO_HIDE_NAV = bool; window.__TREO_LOOK = {look}; TREO_THEMES (ui/themes.js);
ui/instagram.js; ui/enhance.js`. `enhance.js` must do nothing unless `__TREO_ROLE === "main"`
(except theme, which instagram.js already handles for both roles).

Messages page → hub: `window.ipc.postMessage(JSON.stringify({role, type, ...}))`. Existing types:
notify, call, typing, callEnded, inbox, diag, avatar, page. New types:

| type | fields | meaning |
| --- | --- | --- |
| `action` | `id` (an ACTIONS id) | a shortcut was pressed in the page that the hub must handle (settings, focus, messagesOnly, sidebar, dnd, theme, home/reels/explore/inbox/profile, search) |
| `bookmark` | `path`, `title` | save this page/link as a bookmark |
| `openExternal` | `url` (http/https only) | open in the user's browser |
| `palette` | `pick: {kind, value}` | the user chose a palette item (kinds below) |
| `paletteQuery` | `q` | (optional) palette text changed; hub may answer with more items |
| `enhancementsReady` | — | main document can receive the latest appearance and feature settings |
| `toast` | — | (not used) |

Hub → page (functions enhance.js must define on `window`):

- `__treoApply(look)` — apply a new look live; also persist to `localStorage["treogram-look"]`
  so a full reload applies it before paint. On load, use localStorage if present, else
  `__TREO_LOOK`.
- `__treoPalette.open(items)` — open the Ctrl+K command palette with these items:
  `{kind, value, title, sub?, group}` where kind ∈ `go` (value = path), `chat` (value = chat
  name), `action` (value = action id), `theme` (value = theme id), `bookmark` (value = path),
  `account` (value = profile id). The palette always adds a last item "Search Instagram for
  “…”" (kind `search`, value = the text) when there is text. Fuzzy filter, arrow keys, Enter,
  Escape, grouped headers, ≤ 9 results visible with scrolling, mouse support. Picking posts
  `{type:"palette", pick:{kind, value}}`.
- `__treoToast(text)` — small transient message at the bottom centre (2.5s).
- `__treoMedia(cmd)` — `"toggle"` play/pause the most visible video, `"pause"` pause all.
- `__treoRun(id)` — run a page-side action (`pip`, `emoji`, `media`, `bookmark`, `notes`) picked outside the page (sidebar, palette, tray). `bookmark` answers with a `bookmark` message.
- `__treoClearDrafts()` — clear drafts in this Instagram profile and cancel in-flight draft writes.
- `__treoNotes({music?})` — open the inbox and activate Instagram's own Notes entry when it can be identified from its label; with `music: true`, then press Instagram's "Add song" button under the note's text box and focus its "Search music" field (`noteMusic` action). Instagram's note editor is a full-page "New note" panel whose text box is labelled "What's new...", and the Notes row is a `ul` of `li` items (song notes carry a sound-wave icon; their lines are song, artist, [text], name).
- `__treoNoteEdit({op, q?, i?, text?})` (instagram.js, both tabs; the hub sends it to the hidden tab, or the visible one without a hidden tab) — drive Instagram's note editor for the sidebar's note pop-up. Ops: `open`, `search` (Search music; `q` "" = For you), `pick` (index into the last results: click selects/previews, a second press adds), `closePicker`, `removeSong`, `share` (`text` ≤ 60), `close`. Replies `{type:"noteEdit", open, text, song:{title,artist}|null, audience, songs?:[{title,artist,dur,cover}], q?, ready?, picked?, shared?, closed?, error?}`, forwarded to `treo.noteEdit(state)` in the sidebar. Sidebar → hub: `noteEdit{op,q,i,text}`, `closeNote` (stop a friend's song: `__treoCloseNote()` in the visible tab). Notes items also carry `playing`.
- Instagram's endless lists in pop-ups (the song picker) get `overflow-anchor:none`: with scroll anchoring the loading row kept the list pinned to the bottom, loading forever.
- `__treoOpenNote(name)` — open a friend's note in Instagram's note viewer (sidebar `openNote{name}`, used for notes with a song) so Instagram plays it. Notes items carry `music: bool`. Autoplay is allowed without a gesture (`--autoplay-policy=no-user-gesture-required`); the watcher mutes any media it plays. The command palette also offers emoji insertion and text copying for the native Note editor, and copies the conversation URL for opening mobile-only DMs on a phone.

Handled entirely inside the page (they need a user gesture or page access): `palette` (open with
the last items the hub sent; the hub also refreshes them), `pip`, `emoji`, `media`, `bookmark`
(posts `bookmark` with `location.pathname` and a cleaned `document.title`). Every other action
key → post `{type:"action", id}`.

Page features in enhance.js (all switchable by the look):
1. Keyboard shortcuts from `look.keys` (capture phase, ignore when the combo has no modifier and
   focus is in a text field).
2. Command palette (above).
3. Focus mode: hide Reels/Explore entry points (links to `/reels`, `/explore`) and block those
   routes (SPA: watch `location.pathname` changes; if blocked, `history.back()` or go `/`, toast
   "Hidden by Focus mode"). Messages-only: allow only `/direct/`, `/accounts/`, `/challenge/`,
   `/call`, `/legal/`, `/privacy/` (and the login page); anything else → `/direct/inbox/`.
4. Drafts: in `/direct/t/<id>/`, the message composer (`[contenteditable="true"][role="textbox"]`
   or `div[aria-label="Message"][contenteditable]`) is saved per thread to localStorage
   (`treogram-draft:<id>`, debounced 400ms, cleared when it becomes empty). On entering a thread
   with an empty composer and a saved draft, insert it with `document.execCommand("insertText")`
   and toast "Draft restored".
5. Emoji picker (Ctrl+E or right-click item): a small panel with search, recent (localStorage),
   and ~400 common emojis with names; inserts into the focused/last composer via execCommand.
6. Picture in picture: the most visible playing (else largest) `<video>` →
   `requestPictureInPicture()`; toggles off if already in PiP.
7. Video controls (when `videoControls`): on hover over a video ≥ 200px wide, a slim bar with
   play/pause, seek, time, speed (0.5–2×, default `videoSpeed`), loop, mute, PiP. Keyboard when a
   video is focused/hovered: Space, ←/→ 5s, `,`/`.` speed. Must not break Instagram's own tap to
   pause/unmute on Reels.
8. Custom right-click menu (when `customMenu`): shows `menuItems` that apply to the target
   (link, image, video, editable, selection). Shift+right-click shows the native menu. Items:
   copy, paste (`navigator.clipboard.readText` → execCommand insertText), copyLink, openBrowser
   (posts openExternal with the absolute URL), bookmark, pip, speed (submenu 0.5–2×), emoji,
   copyImage (copies the image URL), reload.
9. Chat background: in `/direct/t/…`, put the background on the message list
   (`[aria-label^="Messages in conversation"]`, falling back to the largest scrollable element in
   `main`/`[role="main"]` on direct pages). Patterns are pure CSS (dots, grid, diagonal, waves,
   paper) drawn with the theme's `--sep`; `dim` overlays bg colour at dim%.
10. Look: font (when `fontEverywhere`, set `font-family` on body with !important), reduced
    motion (kill animations/transitions + `scroll-behavior:auto`), high contrast (stronger
    separators/text via theme vars), underline links, colour-blind (re-map Instagram's red
    badges/likes only via a CSS filter on known badge colours is not reliable — just apply
    `--danger` etc. to Treogram's own injected UI).

Injected UI lives in a closed **shadow root** on a host element `<treo-ui>` appended to
`document.documentElement`, so Instagram's CSS can't touch it and it can't break Instagram. Use
the look's theme colours (or Instagram-like neutrals when theme is null, following
`prefers-color-scheme`/Instagram's dark class).

## Sidebar (`ui/sidebar.html`)

Hub → sidebar: `window.treo.render(state)` (existing) and `window.treo.avatar(name, url)`.
`state` = `{ cfg, look, pins[{id,name,path,priority,unread}], activity[], page{path,chat,isThread},
theme ("dark"|"light" = Instagram's own mode), chats[{name,preview,time,unread}], sounds{message,
call}, profile, loggedIn, unread, update{state,version,progress}, profiles[{id,name}],
activeProfile, version, overlay }`. Each activity entry has `kind,name,body,ts,priority,status,generic`.
`status` holds the reason for a silent alert. `window.treo.alerts()` opens history.
`window.treo.previewNote(text)` opens a draft for review.

The sidebar sends `resizeSidebar{width,done}` during capture. The host relayouts live and
persists the width only at completion. `endOverlay` restores compact mode after temporary
expansion. `noteEdit` commands include a numeric `request` echoed with each response, plus
the expected `audience` and `song` when sharing.

Sidebar → hub (`{t, ...}`), existing: ready, go{path}, openChat{name,preview}, back, forward,
reload, clear, pin{name,path}, unpin{id}, pinPriority{id,on}, priorityAdd{name},
priorityRemove{name}, preview{sound}, setting{key,value}, test{kind}. New:
`set{key,value}` (any top-level config key, validated by the hub), `action{id}` (any ACTIONS id,
plus `openSettings`, `checkUpdate`, `installUpdate`), `bookmarkRemove{id}`,
`bookmarkAdd{path,title,collection}`, `shortcutAdd{label,path}`, `shortcutRemove{index}`,
`switchProfile{id}`, `palette{}` (open the palette in the main page).

## Settings window (`src/settings.rs` + `ui/settings.html`)

Its own tao window (980×680, min 760×520, native title bar coloured by the hub), created on
demand and destroyed when closed. HTML is injected like the sidebar: `/*__THEMES__*/` is replaced
with ui/themes.js.

`window.settings.go("agents")` opens the tools page. Only the Settings IPC handler accepts
`integration{op, ...}`. Operations are `models`, `curate`, `caption`, `note` and `meta`.
The first lists local models. The three generation operations take `model` and `input`.
`meta` takes a one-use Instagram user token. The worker returns `window.settings.result({op,data})`
or `{op,error}`. Closing the window invalidates pending results. Settings can then request
`reviewFeed{topics}`, `noteDraft{text}` or `viewPost{path}` by explicit user action.
Neither the browser scripts nor the palette can initiate these network requests.

Settings → hub (`window.ipc.postMessage(JSON.stringify({t, ...}))`):
`ready`; `set{key, value}` (any top-level config key; nested objects are sent whole, e.g.
`set{key:"quiet", value:{...}}`); `action{action, ...args}` where action ∈
`checkUpdate, installUpdate, rollback, skipVersion, unskip, openRepo, openReleases, previewSound{sound},
importSound{name, wav}` (wav = base64 of a 16-bit PCM mono 44.1 kHz WAV, ≤ 20 s), `deleteSound{id},
importIcon{png}` (base64 256×256 PNG), `resetIcon, importChatBg{jpeg}` (base64, ≤ 1920px),
`saveTheme{theme}` (a CustomTheme; hub assigns `custom-…` id if missing), `deleteTheme{id},
exportTheme{id}` (hub shows a Save dialog), `importTheme{json}` (file text), `exportBackup,
chooseBackup` (hub opens and reads a local backup with the native dialog), `resetSetting{key}`, `resetAll, openFolder{which: "data"|"config"|"logs"},
clearLog, clearDrafts, clearWebData` (signs out), `addProfile{name}, switchProfile{id},
renameProfile{id,name}, removeProfile{id}, refreshStats, test{kind:"message"|"call"}, restart`.

Hub → settings: `window.settings.state(S)` (full) and `window.settings.patch(partial)`
(e.g. `{update}` or `{stats}`), and `window.settings.toast(text, kind)`.
`S = { cfg, look, version, builtinThemes (also TREO_THEMES), sounds:{message:[[id,label]], call:[[id,label]], custom:[{id,name}]},
actions:[[id,label,defaultKey]], menuItems:[[id,label]], update:{state, version, notes, published,
progress, error, lastCheck, canRollback, previous}, stats:{total, app, webview, processes:[{name,
pid, mb, cpu}], uptime, gpu}, privacy:[{name, path, bytes, note}], profiles:[{id,name}],
activeProfile, platform:{windows, webview2, arch}, repo:"https://github.com/treojan/Treogram",
iconCustom: bool, iconPreview: string, chatBgImage: bool, chatBgPreview: string }`.
update.state ∈ `idle | checking | upToDate | available | downloading | ready | error | offline |
rateLimited | disabled`.

Categories (left nav, with a search box that filters settings by label across categories):
General · Appearance · Themes · Sounds · Notifications · Messaging · Privacy & Security ·
Accessibility · Keyboard Shortcuts · Performance · Updates · Advanced · About Treogram.
Every control saves immediately (live preview) and has a small "reset" affordance when it differs
from the default; Advanced has "Restore all defaults" (confirm).

## Updater

Repo `treojan/Treogram`. Release assets (made by `.github/workflows/release.yml`):
`Treogram-Setup.exe` (new installs), `treogram-x64.exe` (the app, used by updates),
`update-manifest.json`, `update-manifest.json.sig` (raw 64-byte Ed25519 signature of the exact
manifest bytes). Manifest:
`{"version":"0.2.0","exe":"treogram-x64.exe","sha256":"<hex>","size":123,
"min_windows_build":17763,"published":"<rfc3339>"}`. Public key (Ed25519, raw 32 bytes hex):
`6a3edf433bd8554ac1541aec6213317a4e0440332992dbdb84636357a9a73865`. The private key lives
outside the repo (`%USERPROFILE%\.treogram-signing\release-key.pem`) and in the GitHub secret
`TREOGRAM_SIGNING_KEY` (PEM text).
