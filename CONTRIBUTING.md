# Contributing to WindowSplit

## Build and check

You need Windows 10 or 11 and the stable Rust toolchain (MSVC). From the repository root:

```powershell
cargo fmt --check
cargo clippy --release -- -D warnings
cargo test --release
cargo build --release          # target\release\winsplit.exe
```

`installer\build.ps1` builds the installer (`dist\WindowSplit-Setup-<version>.exe`) and needs NSIS 3. Quit a running WindowSplit before testing a new build: two copies would register the same global hotkeys.

- The template editor is plain HTML, CSS and JavaScript in `ui/`, built into the executable at compile time. No npm packages or bundler.
- Add editor text to `ui/i18n.js` and tray text to `src/lang.rs`, always in all four languages (English, Korean, Simplified Chinese, Japanese).
- To test with a separate settings file, set `WINSPLIT_CONFIG` to its path. `WINSPLIT_EDIT_SELFTEST=1 winsplit.exe --edit` opens the editor, saves the loaded settings and exits.

## Open a pull request

Keep each pull request focused on one change. Describe the behavior before and after, how to reproduce a bug, and which checks you ran. Include before and after screenshots for visible changes. Report vulnerabilities privately using the [security policy](SECURITY.md).

By submitting a contribution, you agree to license it under the GNU General Public License version 3 only (`GPL-3.0-only`). [Project license](LICENSE)

## 한국어 요약

Windows와 Rust(MSVC)만 있으면 `cargo test --release`, `cargo build --release`로 빌드·검증할 수 있습니다. 편집기 문구는 `ui/i18n.js`, 트레이 문구는 `src/lang.rs`에 네 언어로 함께 넣고, PR에는 변경 이유·재현 방법·검증 결과(화면 변경 시 전후 캡처)를 적어 주세요. 기여물에는 프로젝트와 같은 GPL-3.0-only가 적용됩니다.
