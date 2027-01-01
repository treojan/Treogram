# Treogram

An Instagram desktop app written in [Blood](https://github.com/anomalyco/blood). Browse a filtered feed, read messages, manage alerts, save media and draft Notes from one sidebar.

Treogram displays Instagram's website in WebView2. Sign-in happens on Instagram and each Treogram account uses a separate WebView2 profile. Instagram controls which messaging, voice, profile editing, posting and Stories controls are available to each account on the web.

## January 2027 · Blood edition

[Read the announcement and download the Windows preview](https://github.com/treojan/Treogram/releases/tag/blood-0.2.0-preview.1)

Choose **Try Blood** in the sidebar or **Settings → Themes → Use Blood**. The January edition pairs a black cherry palette with three optional alert sounds. Preview **Drop**, **Pulse** and **Echo** before you apply the theme. To keep your usual sounds, turn off **Blood alert sounds** in **Settings → Sounds**. Dismiss the sidebar notice with **×** at any time.

Blood is available through January 31, 2027 UTC. At midnight UTC on February 1, Treogram restores the previous theme if Blood is active. Your regular sound choices stay saved.

![Blood theme and sound previews in Treogram Settings](docs/blood-january.png)

## Start here

| To do this | Where to go |
| --- | --- |
| Resize the sidebar | Drag the inside edge on either side. Double-click to reset. With the divider focused, use the arrow keys or Shift + arrow keys. |
| Simplify the sidebar | Click the panel icon or press `Ctrl+B`. In **Settings → Appearance**, choose the side, width, Notes, feed shortcut and chat filter. |
| Filter posts | **Your feed → AI content** at the top of the sidebar or `Ctrl+Alt+F` |
| Change an alert | **Settings → Sounds**. Use the play button to preview a sound. |
| Continue a DM on mobile | Open a chat and select **Open on phone** to scan a local QR code. |
| Review alerts | Click the bell or moon, or press `Ctrl+Alt+N`. Right-click a sender to mute their alerts. |
| Open the assistant | **Tools → AI tools & Meta** or `Ctrl+Alt+A` |
| Save an available post | Click the download icon on a post or video. Right-click downloads can be enabled in **Settings → Messaging**. |

## Feed controls

On Reels, **Super like**, **Super dislike**, **Download** and **Your feed** follow the current video in a side strip. On shorter videos they form a horizontal row. For regular feed videos, move the pointer over the video to bring these controls above the playback bar. Set the volume once to limit autoplay volume for the rest of the session. New muted clips stay muted.

The **AI content** filter looks for explicit disclosures such as Instagram's AI info label or a creator's #aigenerated tag. **Human only** hides disclosed posts. **Less AI** hides about four in five of them. **AI + human** shows both groups. **More AI** highlights disclosures and reduces unmarked posts. **AI only** hides unmarked posts. Disclosures can include edits, and an unmarked post may still use AI. No media is sent to a classifier. Use **Show once** on a filtered card to see it without changing the filter.

Super Like highlights other loaded posts with similar topics or the same creator. At Strong, about two thirds of unrelated posts with readable text collapse. Choose Balanced for a lighter effect or Highlight only to preserve variety. Super Dislike collapses that post and leaves roughly one in ten similar posts visible. Undo individual votes under **Recent feedback**.

Use the filter button on a post to block a creator locally, or enter topics, hashtags and account names in **Tune feed**. You can also hide recognized sponsored and suggested posts. Rules apply to recognizable posts on Home, Explore and Reels. They depend on the web page's available text, links, captions and image descriptions. Some posts lack identifying information.

Filtering changes what Treogram displays. It cannot request more posts from Instagram, update Meta's ranking model, block someone on Instagram or prevent messages. Use Instagram's own Block option for account-wide blocking. Rules and the latest 100 votes are stored in the Instagram site's local storage in this browser profile. The page can access this storage. Votes include a hashed post ID, creator and up to five terms. Use separate Treogram profiles for different accounts.

## AI tools and Meta on Windows

All integrations are optional. Feed controls, the player and notification settings work without them.

- Start [Ollama](https://docs.ollama.com/quickstart) on this PC with an installed chat model. Select **Find models**. Choose **Feed**, **Note** or **Caption**, type instructions and run the agent. Treogram sends your instructions to the selected model through Ollama on `127.0.0.1:11434`. It never automatically sends your chats, feed history or Meta token to the model. See the Ollama [chat](https://docs.ollama.com/api/chat) and [model list](https://docs.ollama.com/api/tags) references.
- Review the proposed keywords in Treogram and select which to apply. The writing tools produce editable drafts. You can copy the text or review a Note in the sidebar. Sharing is a separate step.
- For your own professional account, use an Instagram user access token with `instagram_business_basic` from [Meta's Instagram Login setup](https://developers.facebook.com/documentation/instagram-platform/instagram-api-with-instagram-login/get-started). Choose **Load posts** to read the account and up to 12 recent posts from the [media endpoint](https://developers.facebook.com/documentation/instagram-platform/instagram-graph-api/reference/ig-user/media). The token is used for that load only. It is excluded from settings, logs and backups. **Use caption** copies a caption into the writing instructions for review. Running the agent is a separate action.

## Save photos, videos and albums

Browse every slide of an album first. Pick a single photo or video, a ZIP of loaded slides or a cropped JPEG collage of photos. Check the preview and any omissions before saving. Use **Save as** where the browser offers it, or the downloads folder. Save only content you have permission to keep.

Each export supports up to 20 loaded items and 128 MiB of source media. Streaming video, expired links, cross-origin restrictions and missing slides can prevent export. Stories, calls and DMs are excluded. Instagram's own Save button and `Ctrl+D` bookmarks are separate from file downloads.

## Features

**Messaging and alerts**
- Native pop-ups for messages, calls and missed calls, plus typing bubbles. The notification center shows up to 50 alerts from this session, filterable by calls and hearted people. Turn off message text or history in **Settings → Notifications**.
- A hidden "watcher" tab keeps alerts working while you browse Reels or the app sits in the tray.
- "Hearts" for people who always get through. Do not disturb, quiet hours, muted chats and muted keywords.
- Give messages, hearted texts, calls and missed calls different sounds. Choose a Windows sound, Bell or your own audio.
- Pinned chats with unread badges, and drafts that are kept per chat.

**Navigation**
- `Ctrl+K` command palette for pages, chats, bookmarks, commands and shortcuts. It also searches Instagram.
- Customizable keyboard shortcuts for every action.
- Treogram bookmarks and collections, saved locally.
- A resizable sidebar for pinned chats and conversations. Find bookmarks and page shortcuts with **Search or jump**.

**Customization**
- 12 built-in themes that restyle Instagram too.
- A theme editor with live preview and `.treotheme` import/export.
- Accent colour, font, density, corner radius, UI scale and title-bar colour.
- Custom sounds (MP3/WAV/OGG) for each event, a custom app icon (PNG/ICO) and chat backgrounds.

**Focus and media**
- Focus mode hides Reels and Explore. Messages-only mode hides the rest of Instagram.
- Seek, adjust volume and speed, loop, go full screen or use picture-in-picture. Use `M` to mute and `F` for full screen on the active video.

**Privacy and performance**
- Open your local data and settings folders or clear the active account’s browser data in **Settings → Privacy**.
- Export and restore preferences, bookmarks and themes in JSON. Media files and browser profiles stay on this PC.
- Multiple Instagram accounts with separate sign-ins. Switching accounts reopens Treogram using the selected browser profile.
- Hardware-acceleration toggle, reduced motion and live app memory and uptime. WebView2 can lower its memory target while the app is in the tray.

**Accessibility**
- High contrast, colourblind-safe palettes, underlined links, reduced motion and UI scaling.

## Instagram feature availability

- Treogram uses the message replies, reactions, editing, pinning, group controls, media attachments, voice messages, Notes, and profile controls that Instagram exposes to your account on the web.
- Instagram reserves [view-once and replay media for the mobile app](https://about.fb.com/news/2024/10/instagram-campaign-protect-teens-sextortion-scams/). In a chat, select **Open on phone**, scan the QR code and open Instagram with the same account. The QR contains only the conversation link. Opening it leaves the choice to view the message to you. If the phone opens a browser, find the conversation in the Instagram app. **Ctrl+K → Copy chat link for phone** is also available.
- **Your note → Add a song** brings Instagram's music picker into view. Copy your draft first if you want to paste it into Instagram's editor. **Search here** keeps you in the sidebar when the background editor supports it. Select a friend's Note to open Instagram's viewer.
- Select **Your note** above Chats to write a draft of up to 60 characters, add emoji or use Instagram's song picker when available. Verify the audience, then choose **Share** or press `Ctrl+Enter`. Treogram checks the audience again and looks for confirmation in the Notes tray. If confirmation is unclear, check Instagram before retrying. A friend's Note opens Instagram's viewer for supported replies and reactions.
- Notes depend on the English web controls available to your account. If the editor, audience or music controls are unavailable, copy your draft and use Instagram's own editor. Colors and some mobile features may require the phone app.
- Treogram adds Reels and video playback controls and shortcuts to web pages such as the Story archive and Edit profile. Mobile-only creation controls, voice waveform previews, customized Notes and chat nicknames depend on Instagram's web client.
- Meta launched Instagram Plus in June 2026. Treogram offers its own free desktop icon customization using local PNG and ICO files. Story discovery, audience lists, rewatch analytics, viewer data and other subscription benefits are managed by Instagram. [Meta's announcement](https://about.fb.com/ltam/news/2026/06/presentamos-instagram-plus/)

## Install on Windows

Use Windows x64 with the [WebView2 Evergreen Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Quit any running copy of Treogram from the tray before changing versions.

- Run `dist/Treogram-Setup.exe` for a per-user install under `%LOCALAPPDATA%\Programs\Treogram`. Setup registers an uninstall entry and Start menu shortcut. The desktop shortcut is optional.
- Run `dist/treogram.exe` directly to skip installation. Both versions use the same user folders.
- Open **Settings → Updates** for the [releases page](https://github.com/treojan/Treogram/releases). Updates are manual. Keep a previous executable if you need to switch back.

Preferences live in `%APPDATA%\Treogram\config.json`. The main browser profile lives under `%LOCALAPPDATA%\Treogram\WebView`. Additional profiles use `Profiles\<id>\WebView` under the same Treogram folder. Removing an account from the menu or uninstalling the app leaves those files in place. Use **Sign out and clear** in the active account before removal to clear its browser data.

## Build on Windows

Use PowerShell on x64 Windows with the Visual Studio C++ build tools and Windows SDK. Install LLVM with Clang and LLD, or use 7-Zip for the portable LLVM fallback. The setup script downloads Blood 0.0.30 and the Microsoft WebView2 loader, verifies SHA-256 digests and keeps build tools under `target/devtools`.

```powershell
./tools/build.ps1 -Smoke
```

This runs the Blood checker, linter, unit tests, optimized build and packaging. The smoke tests open hidden WebView2 windows with disposable data. They check injected scripts, rendered controls, a background worker, installer extraction and a shortcut. The packages land in `target/dist`. To scan both packages with Microsoft Defender and copy the checked files into `dist`, run the following instead.

```powershell
./build-installer.ps1
```

For local development, dot-source the setup script to put the pinned compiler on your current shell's path.

```powershell
. ./tools/setup-blood.ps1
Push-Location blood
blood check
blood lint
blood test
blood run treogram.main
Pop-Location
```

The browser tests also need Node 22 or newer, Chrome and FFmpeg. Set `CHROME_PATH` to override Chrome discovery.

```powershell
. ./tools/setup-blood.ps1
npm install --prefix target/devtools --no-save playwright-core@1.66.1
$env:NODE_PATH = "$PWD\target\devtools\node_modules"
node --test ui/dev/blood-theme.test.cjs ui/dev/desktop.test.cjs ui/dev/feed.test.js ui/dev/media.test.cjs ui/dev/notes.test.cjs
```

## Linux preview

On x86-64 Linux, install Blood 0.0.30, Clang, LLD and the GTK3 and WebKitGTK 4.1 development packages. Run `bash tools/build-linux.sh` to produce `dist/treogram-linux-x86_64.tar.gz`. The preview has a GTK toolbar, Instagram, media controls and feed filtering. The Windows sidebar, tray alerts, installer and Settings window are Windows-specific.

## Project layout

| Path | Responsibility |
| --- | --- |
| [blood/package.blood](blood/package.blood) | Toolchain, platform linking and allowed native symbols |
| [blood/main.blood](blood/main.blood) | Startup, profile selection and message loop |
| [blood/webview.blood](blood/webview.blood) | WebView2 callbacks, navigation and origin checks |
| [blood/messages.blood](blood/messages.blood) | Typed routing between native actions and browser views |
| [blood/feed.blood](blood/feed.blood) | Feed rules compiled into a lookup table used by the browser |
| [blood/setup.blood](blood/setup.blood) | Installation, shortcuts, startup and uninstall |
| [ui](ui) | HTML, CSS, JavaScript, settings defaults and offline browser tests |
| [docs/RELEASING.md](docs/RELEASING.md) | Release signing and verification |
