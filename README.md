<p align="center"><img src="assets/icon.png" width="88" alt="WindowSplit"></p>
<h1 align="center">WindowSplit</h1>
<p align="center">Window zones, snapping and app bundles for Windows. Draw your own screen layouts, snap windows into them with Shift+drag or a hotkey, and open your usual apps in their places with one key.</p>

<p align="center">
  <a href="https://shrimpdev.win/en/programs/windowsplit/"><img alt="Download on shrimpdev.win" src="https://img.shields.io/badge/Download-shrimpdev.win-0f6cbd"></a>
  <a href="https://github.com/shrimpdev-win/windowsplit/actions/workflows/check.yml"><img alt="Checks" src="https://github.com/shrimpdev-win/windowsplit/actions/workflows/check.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="GPL-3.0-only" src="https://img.shields.io/badge/License-GPL--3.0-blue"></a>
  <a href="https://shrimpdev.win/en/programs/windowsplit/"><img alt="Version v0.9.1" src="https://img.shields.io/badge/Version-v0.9.1-326d54"></a>
  <img alt="Rust · WebView2" src="https://img.shields.io/badge/Stack-Rust%20%C2%B7%20WebView2-43556c">
  <img alt="Windows 10 · 11" src="https://img.shields.io/badge/Platform-Windows%2010%20%C2%B7%2011-0078d4">
  <img alt="EN · KO · ZH · JA" src="https://img.shields.io/badge/Languages-EN%20%C2%B7%20KO%20%C2%B7%20ZH%20%C2%B7%20JA-654e88">
</p>

<p align="center">
  <strong><a href="https://shrimpdev.win/en/programs/windowsplit/">Official Website &amp; Windows Download (shrimpdev.win)</a></strong> · <a href="https://shrimpdev.win/ko/programs/windowsplit/">한국어 다운로드 페이지</a>
</p>

**English** | [한국어](README.ko.md)

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/editor-en-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/editor-en-light.png">
  <img src="docs/screenshots/editor-en-light.png" alt="WindowSplit template editor: a 'Coding' template with three zones (Code on the left, a browser and a terminal on the right), its hotkeys and the list of zones and apps" width="860">
</picture>
</p>

## Why WindowSplit?

- **Zones you draw.** Paint zones on a grid or start from a preset (2 columns, 3 columns, 2 × 2, wide left, main + side). Each template remembers its own grid and gap.
- **Snap in one move.** Hold `Shift` while dragging a window and drop it on a zone, or press `Ctrl+Alt+1`…`9` to send the current window to zone 1–9.
- **App bundles.** Assign a program, document or URL to each zone. One key (`Ctrl+Alt+0`, or a per-template key) opens them all and puts every window in its zone. Windows that are already open are reused.
- **A layout per task, a layout per monitor.** Keep as many templates as you like, switch with a hotkey and tie templates to monitors.
- **Small and private.** One ~1.5 MB program (modern setup installer ~1.9 MB), no account, no telemetry, no internet connection. Runs in the tray.
- **Four languages, light and dark.** English, Korean, Simplified Chinese and Japanese. Both the editor and the modern tray popover follow your Windows theme.

## Download and install

Get the installer from the official website: **[shrimpdev.win/en/programs/windowsplit](https://shrimpdev.win/en/programs/windowsplit/)** (also in [한국어](https://shrimpdev.win/ko/programs/windowsplit/), [中文](https://shrimpdev.win/zh/programs/windowsplit/) and [日本語](https://shrimpdev.win/ja/programs/windowsplit/)).

- Installs for the current user only, without administrator rights, to `%LOCALAPPDATA%\Programs\WindowSplit\WindowSplit.exe`, with a Start menu shortcut and optional start with Windows.
- Upgrading keeps your templates. Uninstall from *Settings → Apps*; your templates are kept.
- Requires 64-bit Windows 10 or 11. The template editor uses the Microsoft Edge WebView2 Runtime (included with Windows 11).
- WindowSplit runs in the tray: look for its icon next to the clock. Double-click it to open the template editor, right-click for the menu.

## Getting started

1. **Split your screen.** Double-click the tray icon. Pick a split layout in the toolbar or drag across empty cells, or click **+ New template**.
2. **Save and turn on.** Click **Save and turn on** in the card on the right. The tab of the template in use shows a green dot.
3. **Send windows to zones.** Hold `Shift` and drag a window by its title bar onto a zone, or press `Ctrl+Alt+1`…`9`.
4. **Optional: add apps.** Choose an app for a zone, or arrange your windows and click **Use current windows**. Then **Test run**, or press `Ctrl+Alt+0` any time to open the whole bundle.

## Default hotkeys

| Hotkey | Action |
|---|---|
| `Shift` + drag a window | Show the zones and drop the window into one (`Esc` cancels) |
| `Ctrl+Alt+1` … `Ctrl+Alt+9` | Send the current window to zone 1–9 |
| `Ctrl+Alt+0` | Launch the app bundle of the template in use |
| `Ctrl+Alt+T` | Switch to the next template |
| `Ctrl+Alt+F1` / `F2` / `F3` | Switch to the built-in templates |

Each template's own hotkeys (switch to it, launch its app bundle) are set in the editor. The drag key can be changed in the tray popover → *Drag placement key* (`Off` / `Always` / any single or combined `Shift` · `Ctrl` · `Alt` keys such as `Ctrl+Shift`). The global hotkeys are in the `hotkeys` section of `%APPDATA%\WindowSplit\config.json`.

## Features in detail

- **Template editor** — tabs for templates, presets, custom grid size, gap, undo/redo, copy/cut/paste of zones, keyboard control (arrows move a zone, `Shift`+arrows resize, `F6` moves between areas), light and dark themes.
- **Know what is on** — the tab of the template in use has a green dot; **Turn on this template** switches the tray to it right away.
- **Test run with per-zone results** — failed zones are marked with the reason (could not start, window not found) and **Fix** takes you to the field to change.
- **Use current windows** — fills the zones with the programs of the windows sitting in them now (also in the tray popover: *Save layout*).
- **Matching rules** — reuse an open window or always start a new one, and tell windows of the same program apart by title.
- **Start with Windows**, optionally launching the app bundles at startup, and waiting for monitors that connect late.
- **IconDock** groups can be placed into zones too — see [docs/IconDock-연동.md](docs/IconDock-연동.md) (Korean).

## Build from source

You need Windows 10 or 11 and the stable Rust toolchain (MSVC).

```powershell
cargo test --release
cargo build --release                                            # target\release\winsplit.exe
powershell -ExecutionPolicy Bypass -File scripts\build-windows-setup.ps1  # dist\WindowSplit_<version>_x64-setup.exe (needs NSIS 3)
```

The template editor (`ui/`) is plain HTML, CSS and JavaScript compiled into the executable. Settings are read from `%APPDATA%\WindowSplit\config.json`; set `WINSPLIT_CONFIG` to test with another file. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Privacy

WindowSplit does not connect to the internet and sends no telemetry. Templates and options stay in `%APPDATA%\WindowSplit\config.json`. See [SECURITY.md](SECURITY.md).

## License

Copyright © 2026 shrimpdev. Released under the [GNU General Public License v3.0 only](LICENSE) (`GPL-3.0-only`).
