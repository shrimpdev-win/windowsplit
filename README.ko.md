<p align="center"><img src="assets/icon.png" width="88" alt="윈도우스플릿"></p>
<h1 align="center">윈도우스플릿 (WindowSplit)</h1>
<p align="center">화면을 원하는 모양의 영역으로 나누고, Shift를 누른 채 끌거나 단축키 한 번으로 창을 제자리에 놓는 Windows 프로그램입니다. 자주 쓰는 앱 묶음도 키 하나로 열어 각자 자리에 배치합니다.</p>

<p align="center">
  <a href="https://shrimpdev.win/ko/programs/windowsplit/"><img alt="shrimpdev.win에서 다운로드" src="https://img.shields.io/badge/Download-shrimpdev.win-0f6cbd"></a>
  <a href="https://github.com/shrimpdev-win/windowsplit/actions/workflows/check.yml"><img alt="Checks" src="https://github.com/shrimpdev-win/windowsplit/actions/workflows/check.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="GPL-3.0-only" src="https://img.shields.io/badge/License-GPL--3.0-blue"></a>
  <a href="https://shrimpdev.win/ko/programs/windowsplit/"><img alt="Version v0.9.1" src="https://img.shields.io/badge/Version-v0.9.1-326d54"></a>
  <img alt="Rust · WebView2" src="https://img.shields.io/badge/Stack-Rust%20%C2%B7%20WebView2-43556c">
  <img alt="Windows 10 · 11" src="https://img.shields.io/badge/Platform-Windows%2010%20%C2%B7%2011-0078d4">
  <img alt="EN · KO · ZH · JA" src="https://img.shields.io/badge/Languages-EN%20%C2%B7%20KO%20%C2%B7%20ZH%20%C2%B7%20JA-654e88">
</p>

<p align="center">
  <strong><a href="https://shrimpdev.win/ko/programs/windowsplit/">공식 사이트 및 Windows 다운로드 (shrimpdev.win)</a></strong> · <a href="https://shrimpdev.win/en/programs/windowsplit/">English download page</a>
</p>

[English](README.md) | **한국어**

<p align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/editor-ko-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/editor-ko-light.png">
  <img src="docs/screenshots/editor-ko-light.png" alt="윈도우스플릿 템플릿 편집기: 영역 세 개(왼쪽 Code, 오른쪽 브라우저와 터미널)로 나눈 '코딩' 템플릿과 단축키, 영역과 앱 목록" width="860">
</picture>
</p>

## 이런 점이 좋습니다

- **직접 그리는 영역.** 격자 위에 빈 칸을 끌어 영역을 만들거나 분할 모양(2분할, 3분할, 2 × 2, 왼쪽 넓게, 주 + 보조)에서 고릅니다. 템플릿마다 칸 크기와 간격을 기억합니다.
- **한 번에 제자리로.** `Shift`를 누른 채 창을 끌어 영역에 놓거나, `Ctrl+Alt+1`~`9`로 지금 창을 1~9번 영역에 보냅니다.
- **앱 묶음.** 영역마다 프로그램·문서·URL을 지정해 두면 키 하나(`Ctrl+Alt+0` 또는 템플릿 전용 키)로 모두 열고 각자 자리에 놓습니다. 이미 열린 창은 다시 씁니다.
- **작업마다, 모니터마다 다른 배치.** 템플릿을 여러 개 만들어 단축키로 바꾸고, 템플릿을 모니터에 묶을 수 있습니다.
- **작고 안전합니다.** 실행 파일 약 1.5MB(모던 설치 파일 약 1.9MB), 회원 가입·인터넷 연결·사용 기록 전송이 없습니다. 시계 옆 트레이에서 동작합니다.
- **4개 언어, 라이트·다크.** 한국어·영어·중국어 간체·일본어를 지원하고, 편집기와 모던 트레이 팝오버 모두 Windows 테마를 따릅니다.

## 다운로드 및 설치

설치 파일은 공식 사이트에서 받습니다: **[shrimpdev.win/ko/programs/windowsplit](https://shrimpdev.win/ko/programs/windowsplit/)**

- 관리자 권한 없이 현재 사용자에게만 `%LOCALAPPDATA%\Programs\WindowSplit\WindowSplit.exe`로 설치되고, 시작 메뉴 바로 가기와 Windows 시작 시 실행(선택)이 추가됩니다.
- 업데이트해도 템플릿은 그대로입니다. 제거는 *설정 → 앱*에서 하며, 이때도 템플릿은 남습니다.
- 64비트 Windows 10 또는 11이 필요합니다. 템플릿 편집기는 Microsoft Edge WebView2 런타임을 씁니다(Windows 11에는 기본 포함).
- 실행하면 시계 옆에 아이콘이 생깁니다. 두 번 누르면 템플릿 편집기가 열리고, 오른쪽 버튼으로 메뉴를 엽니다.

## 시작하기

1. **화면 나누기.** 트레이 아이콘을 두 번 눌러 편집기를 엽니다. 도구 줄에서 분할 모양을 고르거나 빈 칸을 끌어 칠합니다. 새로 만들려면 **+ 새 템플릿**을 누릅니다.
2. **저장하고 켜기.** 오른쪽 카드의 **저장하고 켜기**를 누릅니다. 지금 쓰는 템플릿 탭에는 초록 점이 붙습니다.
3. **창을 영역으로.** `Shift`를 누른 채 창 제목 표시줄을 끌어 영역에 놓거나 `Ctrl+Alt+1`~`9`를 누릅니다.
4. **(선택) 앱 지정.** 영역에 앱을 고르거나, 창을 영역에 놓아 둔 뒤 **지금 배치 가져오기**를 누릅니다. **테스트 실행**으로 확인하고, 다음부터는 `Ctrl+Alt+0`으로 한꺼번에 엽니다.

## 기본 단축키

| 단축키 | 동작 |
|---|---|
| `Shift` + 창 끌기 | 영역을 띄우고 놓은 영역에 창을 맞춤(`Esc` 취소) |
| `Ctrl+Alt+1` ~ `Ctrl+Alt+9` | 지금 창을 1~9번 영역으로 |
| `Ctrl+Alt+0` | 지금 쓰는 템플릿의 앱 묶음 실행 |
| `Ctrl+Alt+T` | 다음 템플릿으로 바꾸기 |
| `Ctrl+Alt+F1` / `F2` / `F3` | 기본 템플릿으로 바꾸기 |

템플릿마다의 단축키(템플릿 전환, 앱 묶음 실행)는 편집기에서 정합니다. 드래그 키는 트레이 팝오버 → *드래그 배치 키*(*사용 안 함* / *항상* / `Shift`·`Ctrl`·`Alt` 단일 또는 `Ctrl+Shift` 같은 다중 조합)에서, 전역 단축키는 `%APPDATA%\WindowSplit\config.json`의 `hotkeys`에서 바꿉니다.

## 자세한 기능

- **템플릿 편집기** — 템플릿 탭, 분할 모양, 칸 크기 직접 입력, 간격, 실행 취소/다시 실행, 영역 복사·잘라내기·붙여넣기, 키보드 조작(화살표 이동, `Shift`+화살표 크기, `F6` 구역 이동), 라이트·다크 테마.
- **켜진 템플릿 표시** — 지금 쓰는 템플릿 탭에 초록 점이 붙고, **이 템플릿 켜기**로 바로 바꿉니다.
- **영역별 테스트 결과** — 실패한 영역에 까닭(실행 안 됨, 창 못 찾음)을 표시하고 **고치기**로 바로 그 칸에 갑니다.
- **지금 배치 가져오기** — 영역에 놓여 있는 창의 프로그램으로 영역의 앱을 채웁니다(트레이 팝오버의 *현재 배치 저장*과 같은 기능).
- **창 찾기 규칙** — 이미 열린 창을 다시 쓰거나 항상 새로 열고, 같은 프로그램의 창은 제목으로 구분합니다.
- **Windows 시작 시 실행**, 시작할 때 앱 묶음 열기(늦게 연결되는 모니터 기다림 포함).
- **IconDock** 그룹도 영역에 놓을 수 있습니다 — [docs/IconDock-연동.md](docs/IconDock-연동.md).

## 소스에서 빌드

Windows 10/11과 Rust 안정 버전(MSVC)이 필요합니다.

```powershell
cargo test --release
cargo build --release                                            # target\release\winsplit.exe
powershell -ExecutionPolicy Bypass -File scripts\build-windows-setup.ps1  # dist\WindowSplit_<버전>_x64-setup.exe (NSIS 3 필요)
```

템플릿 편집기(`ui/`)는 실행 파일에 함께 묶이는 HTML·CSS·JavaScript입니다. 설정은 `%APPDATA%\WindowSplit\config.json`에서 읽으며, 다른 파일로 시험하려면 `WINSPLIT_CONFIG`를 지정합니다. 자세한 내용은 [CONTRIBUTING.md](CONTRIBUTING.md)를 보세요.

## 개인 정보

윈도우스플릿은 인터넷에 연결하지 않고 사용 기록을 보내지 않습니다. 템플릿과 설정은 `%APPDATA%\WindowSplit\config.json`에만 저장됩니다. [SECURITY.md](SECURITY.md)

## 라이선스

Copyright © 2026 shrimpdev. [GNU General Public License v3.0 only](LICENSE)(`GPL-3.0-only`)로 배포합니다.
