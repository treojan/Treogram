# Treogram

Your Instagram DMs in a Discord-style Windows desktop app, with native notifications for messages and calls.

## Features

- Sidebar with pinned chats
- Native Windows notifications and call pop-ups
- Runs in the tray
- 12 colour themes that restyle Instagram too (Preferences → Theme)

## Install

Download `Treogram-Setup.exe` from [Releases](../../releases) and run it.

- No admin rights needed. It installs for the current user, by default to `%LOCALAPPDATA%\Programs\Treogram`. Click **Change…** to install somewhere else.
- If the Microsoft Edge WebView2 Runtime is missing, setup installs it.
- To uninstall, go to Settings → Apps → Installed apps → Treogram.

## Build

You need [Rust](https://rustup.rs) with the MSVC toolchain on Windows 10 or 11.

```powershell
.\build-installer.ps1
```

This builds the app and the installer and writes `dist\Treogram-Setup.exe`. To run the app on its own during development, use `cargo run`.

## Layout

| Path | What it is |
| --- | --- |
| `src/` | The app (tao + wry/WebView2) |
| `ui/` | Sidebar, pop-up card, Instagram page script, themes |
| `installer/` | `Treogram-Setup.exe`, which embeds the built app |

Treogram is not affiliated with Instagram or Meta.
