# Security policy

## Report a vulnerability

Email **shrimpdev001@gmail.com** privately. Include the WindowSplit version, Windows version, steps to reproduce and the impact you observed. Remove personal file paths, window titles and other private data before sharing logs or images. Please coordinate public disclosure with the maintainer.

## Data and permissions

- **No network access.** WindowSplit does not connect to the internet and sends no telemetry. The template editor is a local page shown with the Microsoft Edge WebView2 Runtime; it loads nothing from the web.
- **Local files.** Templates and options are stored in `%APPDATA%\WindowSplit\config.json`. Unexpected errors are written to `%LOCALAPPDATA%\WindowSplit\error.log`. The editor keeps its WebView2 data under `%LOCALAPPDATA%\WindowSplit`.
- **Windows it touches.** WindowSplit moves and resizes windows only when you ask it to (hotkey, Shift+drag, app bundle or test run). To place app bundles it reads the program path and title of open windows on your PC; this information stays on your PC.
- **Programs it starts.** App bundles start only the programs, documents and URLs you assigned to zones.
- **Per-user install.** The installer writes only to `%LOCALAPPDATA%\Programs\WindowSplit`, your Start menu (and desktop, if chosen) and `HKEY_CURRENT_USER` (uninstall entry and, if enabled, the `Run` key for start with Windows). It needs no administrator rights.

## 한국어 요약

보안 문제는 **shrimpdev001@gmail.com**으로 비공개로 알려 주세요. 윈도우스플릿은 인터넷에 연결하지 않으며, 템플릿과 설정은 `%APPDATA%\WindowSplit\config.json`에만 저장합니다. 창은 단축키·Shift 끌기·앱 묶음 실행처럼 사용자가 요청할 때만 옮깁니다.
