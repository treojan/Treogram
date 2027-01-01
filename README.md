# Treogram

A customizable Windows desktop app for Instagram. Browse a filtered feed, read messages, manage alerts, save media and draft Notes from one sidebar.

Treogram displays Instagram's website in WebView2. Sign-in happens on Instagram and each Treogram account uses a separate WebView2 profile. Instagram controls which messaging, voice, profile editing, posting and Stories controls are available to each account on the web.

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
- Choose from 15 message effects and eight call alerts, including Wood tap, Paper flick, Halo, Orbit and Knock. Texts, hearted texts, incoming calls and missed calls have independent settings.
- Pinned chats with unread badges, and drafts that are kept per chat.

**Navigation**
- `Ctrl+K` command palette for pages, chats, bookmarks, commands, themes and accounts. It also searches Instagram.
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
- A privacy dashboard shows what is stored on this PC, with buttons to clear each item.
- Backup and restore of settings, themes and sounds. Backups never include your sign-in.
- Multiple Instagram accounts with separate sign-ins. Switching accounts reopens Treogram using the selected browser profile.
- Hardware-acceleration toggle, reduced motion and live memory/CPU stats. Memory is trimmed while the app is in the tray.

**Accessibility**
- High contrast, colourblind-safe palettes, underlined links, reduced motion and UI scaling.

**Updates**
- Checks GitHub Releases on launch and every 6 hours, on the stable or beta channel.
- Each download is checked against its SHA-256 hash and an Ed25519 signature before installing.
- If a new version fails to start, Treogram rolls back automatically. A manual rollback is also available.
- Your settings and sign-in are kept across updates.

## Instagram feature availability

- Treogram uses the message replies, reactions, editing, pinning, group controls, media attachments, voice messages, Notes, and profile controls that Instagram exposes to your account on the web.
- Instagram reserves [view-once and replay media for the mobile app](https://about.fb.com/news/2024/10/instagram-campaign-protect-teens-sextortion-scams/). In a chat, select **Open on phone**, scan the QR code and open Instagram with the same account. The QR contains only the conversation link. Opening it leaves the choice to view the message to you. If the phone opens a browser, find the conversation in the Instagram app. **Ctrl+K → Copy chat link for phone** is also available.
- **Your note → Add a song** brings Instagram's music picker into view. Copy your draft first if you want to paste it into Instagram's editor. **Search here** keeps you in the sidebar when the background editor supports it. Select a friend's Note to open Instagram's viewer.
- Select **Your note** above Chats to write a draft of up to 60 characters, add emoji or use Instagram's song picker when available. Verify the audience, then choose **Share** or press `Ctrl+Enter`. Treogram checks the audience again and looks for confirmation in the Notes tray. If confirmation is unclear, check Instagram before retrying. A friend's Note opens Instagram's viewer for supported replies and reactions.
- Notes depend on the English web controls available to your account. If the editor, audience or music controls are unavailable, copy your draft and use Instagram's own editor. Colors and some mobile features may require the phone app.
- Treogram adds Reels and video playback controls and shortcuts to web pages such as the Story archive and Edit profile. Mobile-only creation controls, voice waveform previews, customized Notes and chat nicknames depend on Instagram's web client.
- Meta launched Instagram Plus in June 2026. Treogram offers its own free desktop icon customization using local PNG and ICO files. Story discovery, audience lists, rewatch analytics, viewer data and other subscription benefits are managed by Instagram. [Meta's announcement](https://about.fb.com/ltam/news/2026/06/presentamos-instagram-plus/)

## Install on Windows

Download `Treogram-Setup.exe` from [Releases](../../releases) and run it.

- No admin rights are needed. Treogram installs for the current user, by default to `%LOCALAPPDATA%\Programs\Treogram`. Click **Change…** to install somewhere else.
- Quit Treogram from its system tray menu before updating or uninstalling.
- If Microsoft Edge WebView2 is missing, setup offers to open Microsoft's download page. Install the Evergreen Runtime there and reopen setup.
- If Windows Security flags the installer, leave it quarantined and check Protection History. Don't run it or add an exclusion.
- To uninstall, go to Settings → Apps → Installed apps → Treogram.
- Version 0.1.0 had no updater. If you have it, install the newest release once by hand. Later versions update themselves.

## Linux preview

The x86-64 build uses GTK and WebKitGTK 4.1. It opens on native Wayland, including Hyprland, and also supports X11. The preview includes Instagram sign-in and navigation, Treogram themes, and the in-page command palette. The Windows feature list above includes background alerts, tray controls, and automatic updates that are still Windows-only.

Install the system runtime before starting Treogram. On Arch Linux, install `webkit2gtk-4.1` and `xdg-utils`. On Debian 12 or Ubuntu 24.04, install `libwebkit2gtk-4.1-0` and `xdg-utils`. Extract the Linux archive and start the app:

```bash
tar -xzf treogram-linux-x86_64.tar.gz
./treogram
```

To build the archive yourself on x86-64 Linux, install Rust and the WebKitGTK 4.1 development files (`libwebkit2gtk-4.1-dev` on Debian/Ubuntu or `webkit2gtk-4.1` on Arch), then run `bash tools/build-linux.sh`. The archive is written to `dist/treogram-linux-x86_64.tar.gz` and the build enforces a 20 MB download limit.

## Build

You need [Rust](https://rustup.rs) with the MSVC toolchain on Windows 10 or 11. The local packaging script uses Windows PowerShell and requires Microsoft Defender real-time protection.

```powershell
.\build-installer.ps1
```

The script builds from the locked dependencies, scans the app and installer, then checks the copy in `dist\Treogram-Setup.exe`. Only use the output if the script finishes successfully and prints its SHA-256. A scan alone cannot guarantee safety.

To run the app on its own during development, use `cargo run`. Run the app's unit tests with `cargo test -p treogram`. After building the installer, `cargo test --workspace` also runs its tests without showing a window. Keep the same `CARGO_TARGET_DIR` for both steps if you customize it.

GitHub Actions builds releases and signs the **update manifest** when a `v*` tag is pushed. The Windows executables do not carry Authenticode signatures. See [docs/RELEASING.md](docs/RELEASING.md).

Run offline UI tests with Node 22+, `playwright-core`, Chrome and FFmpeg on your path. Set `CHROME_PATH` to use another local Chromium executable. Tests use synthetic fixtures and intercepted requests.

```powershell
node --test ui/dev/desktop.test.cjs ui/dev/feed.test.js ui/dev/media.test.cjs ui/dev/notes.test.cjs
```

On Windows, run `cargo test -p treogram --test windows_shell -- --ignored` to check that the native sidebar, Settings and notification views load and return actions through WebView2. This test uses a temporary profile and hidden windows.

## Layout

| Path | What it is |
| --- | --- |
| `src/main.rs` | The hub: windows, webviews, alerts, actions and routing between views |
| `src/config.rs` | Settings model, validation and migration |
| `src/look.rs` | Builds the theme/appearance object every view applies |
| `src/updater.rs`, `src/http.rs` | Signed GitHub-release updater |
| `src/settings.rs`, `ui/settings.html` | The Settings window |
| `src/integrations.rs` | Read-only Meta API and local Ollama requests from Settings |
| `ui/sidebar.html` | Sidebar |
| `ui/instagram.js`, `ui/enhance.js` | Scripts injected into instagram.com |
| `ui/feed.js`, `ui/media.js` | Local filtering, feedback, media downloads and collages |
| `ui/popup.html` | Corner pop-up cards |
| `installer/` | `Treogram-Setup.exe`, which embeds the built app |
| `docs/v2-spec.md` | The message protocol between the views and the hub |

Treogram is not affiliated with Instagram or Meta.
