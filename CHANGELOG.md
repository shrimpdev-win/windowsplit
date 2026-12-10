# Changelog

## 0.9.0 — 2026-12-10

### Added
- Redesigned template editor: tabs in the title bar, overlay-style canvas with the same zone colors as the on-screen overlay, light and dark themes (follows Windows, or set in the editor settings).
- New Shift+drag overlay: rounded zones with a color per zone, app icons and a hint line.
- Real app icons in the editor, taken from the programs themselves.
- "In use" mark on the tab of the template the tray is using, and **Turn on this template** / **Save and turn on** in the template card.
- First-run guide (three steps), and a short "What's new" for people upgrading. Can be shown again from the settings.
- **Use current windows**: fills zones with the programs of the windows sitting in them now.
- Test run reports each failed zone with the reason (could not start, window not found) and a **Fix** button that jumps to the field to change.
- Keyboard control: arrow keys move a zone, Shift+arrows resize, F6 moves between areas, fewer Tab stops.
- "Wide left (2:1)" split preset; short preset labels on narrower windows.
- Warning when a hotkey without Ctrl+Alt or Win may take over another app's shortcut.
- In-app confirmation dialogs instead of the browser's.
- High contrast (forced colors) support in the editor.

### Changed
- Easier words in the editor (cell size, screen under the mouse, position only).
- Tabs keep their full names; tabs that do not fit move into the "⋯" menu.
- When a zone is selected, the template settings fold so the template name and the zone card stay in view.

### Fixed
- New zones could shrink to a small square in the top-left corner.
- Windows Terminal (`wt`) windows were not found when placing an app bundle.
- Hotkey fields could capture editor shortcuts such as Ctrl+S.

## 0.8.0 and earlier

Template editor, app bundles, per-template and per-monitor hotkeys, IconDock groups, four languages and the per-user installer. See the [download page](https://shrimpdev.win/en/programs/windowsplit/) for the release notes of earlier versions.
