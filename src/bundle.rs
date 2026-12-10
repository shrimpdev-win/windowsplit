//! 앱 묶음: 템플릿에 지정된 앱들을 (필요하면 실행해서) 각자의 영역에 배치한다.

use crate::config::{App, Template};
use crate::win::{self, wide, H, R};
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// %환경변수%를 푼 문자열(끝에 0이 붙은 UTF-16). 실패하면 원래 문자열.
pub fn expand_env(s: &str) -> Vec<u16> {
    let src = wide(s);
    let mut buf = vec![0u16; 4096];
    let mut n =
        unsafe { ExpandEnvironmentStringsW(src.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) }
            as usize;
    if n > buf.len() {
        // 긴 인수(URL 등)는 4096자를 넘을 수 있다. 필요한 크기로 한 번 더 푼다.
        buf.resize(n, 0);
        n = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) }
            as usize;
    }
    if n == 0 || n > buf.len() {
        return src;
    }
    buf.truncate(n);
    buf
}

/// `expand_env`의 결과를 문자열로.
pub fn expand_env_string(s: &str) -> String {
    let w = expand_env(s);
    String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(w.len())])
}

/// 셸로 파일·프로그램·URL을 연다. %환경변수%를 풀어 준다.
pub fn shell_open(path: &str, args: &str) -> bool {
    let (op, file, params) = (wide("open"), expand_env(path), expand_env(args));
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    r as usize > 32
}

/// 떠 있는 창을 찾지 못했을 때 앱을 새로 실행할지.
/// 제목을 적어 둔 지정은 제목이 최우선이다. 실행 파일을 인수 없이 띄우면 그 제목의 창이 아니라
/// 그냥 빈 프로그램 창(예: 크롬 새 창)이 뜰 뿐이므로 실행하지 않는다.
/// 인수(URL, 폴더 등)가 있거나 문서·URL·스토어 앱이면 그 대상을 여는 것이므로 실행한다.
pub fn should_launch(app: &App) -> bool {
    let is_exe = app.path.trim_matches('"').to_lowercase().ends_with(".exe");
    // IconDock은 실행하면 저장된 그룹 전체를 복원하므로 그룹 이름이 있어도 실행할 수 있다.
    app.title.is_none()
        || !app.args.trim().is_empty()
        || !is_exe
        || win::is_icon_dock_path(&app.path)
}

/// 영역 하나가 배치되지 못한 까닭.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Miss {
    /// 실행 자체가 안 됨(경로가 틀렸거나, 제목 조건만 있어 실행하지 않는 지정).
    Launch,
    /// 실행했거나 떠 있을 텐데 맞는 창을 찾지 못함(20초 안에).
    Window,
}

impl Miss {
    pub fn code(self) -> &'static str {
        match self {
            Miss::Launch => "launch",
            Miss::Window => "window",
        }
    }
}

/// 묶음 실행 결과: 배치한 창 수와, 배치하지 못한 영역(영역 번호, 까닭).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub placed: usize,
    pub missed: Vec<(usize, Miss)>,
}

/// 묶음을 `work`(모니터 작업 영역)에 실행하고 (배치한 창 수, 창을 찾지 못한 앱 수)를 돌려준다.
/// 오래 걸리므로 작업 스레드에서 부른다.
pub fn run(tpl: &Template, gap: i32, work: &R) -> (usize, usize) {
    let r = run_report(tpl, gap, work);
    (r.placed, r.missed.len())
}

/// `run`과 같되, 어느 영역이 왜 배치되지 못했는지까지 돌려준다(편집기의 테스트 실행이 영역마다 표시한다).
pub fn run_report(tpl: &Template, gap: i32, work: &R) -> Report {
    let rects = win::zone_rects(work, &tpl.zones, gap);

    // 1) 이미 떠 있는 창부터 배치
    let before = win::app_windows();
    let mut claimed: Vec<(H, usize)> = Vec::new();
    let mut pending: Vec<(usize, App)> = Vec::new();
    for (i, zone) in tpl.zones.iter().enumerate() {
        let Some(app) = &zone.app else { continue };
        let existing = before
            .iter()
            .copied()
            .find(|h| app.reuse && !claimed.iter().any(|(c, _)| c == h) && win::matches(*h, app));
        match existing {
            Some(h) => {
                claimed.push((h, i));
                let _ = win::place(h, &rects[i], true);
            }
            None => pending.push((i, app.clone())),
        }
    }

    // 2) 없는 앱은 실행하고, 새로 생긴 창이 나타나는 대로 배치
    let mut missed: Vec<(usize, Miss)> = Vec::new();
    pending.retain(|(i, app)| {
        let ok = should_launch(app) && shell_open(&app.path, &app.args);
        if !ok {
            missed.push((*i, Miss::Launch));
        }
        ok
    });
    let launched = !pending.is_empty();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !pending.is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(250));
        for h in win::app_windows() {
            if claimed.iter().any(|(c, _)| *c == h) {
                continue;
            }
            // 원래 떠 있던 창은 제목을 적어 둔 지정만 받을 수 있다. 이미 켜져 있는 브라우저는
            // URL을 새 창이 아니라 기존 창의 새 탭으로 열어서, 그 창의 제목이 뒤늦게 맞게 된다.
            if before.contains(&h) {
                let pos = pending
                    .iter()
                    .position(|(_, app)| app.reuse && app.title.is_some() && win::matches(h, app));
                if let Some(pos) = pos {
                    let (i, _) = pending.remove(pos);
                    claimed.push((h, i));
                    let _ = win::place(h, &rects[i], true);
                }
                continue;
            }
            // 제목까지 맞는 지정을 먼저 찾고, 없으면 제목 조건이 없는 같은 프로그램의 지정에 차례로 배정한다.
            // 제목을 적어 둔 지정은 제목이 맞는 창만 받는다. 새 창의 제목이 늦게 바뀌어도
            // (예: 탐색기는 "홈"으로 열린다) 기다리는 동안 계속 다시 확인하므로 맞는 순간 배치된다.
            let pos = pending
                .iter()
                .position(|(_, app)| win::matches(h, app))
                .or_else(|| {
                    pending
                        .iter()
                        .position(|(_, app)| app.title.is_none() && win::program_ok(h, app))
                });
            if let Some(pos) = pos {
                let (i, _) = pending.remove(pos);
                claimed.push((h, i));
                // 새 창은 뜬 직후 스스로 위치를 복원하기도 하므로 잠깐 기다렸다 배치한다.
                std::thread::sleep(Duration::from_millis(300));
                let _ = win::place(h, &rects[i], true);
            }
        }
    }
    // 3) 막 실행된 앱은 초기화 도중 다시 움직이거나 최소화되기도 한다. 자리 잡은 뒤 한 번 더 맞춘다.
    if launched {
        std::thread::sleep(Duration::from_millis(1500));
        for (h, i) in &claimed {
            let _ = win::place(*h, &rects[*i], true);
        }
    }
    missed.extend(pending.iter().map(|(i, _)| (*i, Miss::Window)));
    missed.sort_by_key(|(i, _)| *i);
    Report {
        placed: claimed.len(),
        missed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_names_the_zone_that_could_not_be_launched() {
        // 제목 조건만 있는 실행 파일 지정은 실행하지 않는다(빈 창만 뜨므로). 맞는 창도 없으니 그 영역이 '실행 안 됨'으로 남는다.
        // 아무것도 실행하지 않으므로 시험 중 화면에 창이 뜨지 않는다.
        use crate::config::Zone;
        let app = App {
            path: "winsplit-no-such-program.exe".into(),
            args: String::new(),
            exe: None,
            title: Some("winsplit 시험용으로 절대 없는 창 제목 7f3a".into()),
            reuse: true,
        };
        let zones = vec![
            Zone {
                x: 0.0,
                y: 0.0,
                w: 0.5,
                h: 1.0,
                app: None,
            },
            Zone {
                x: 0.5,
                y: 0.0,
                w: 0.5,
                h: 1.0,
                app: Some(app),
            },
        ];
        let tpl = Template {
            name: "t".into(),
            hotkey: None,
            launch_hotkey: None,
            monitor: None,
            grid: None,
            zones,
        };
        let work = R {
            l: 0,
            t: 0,
            r: 1000,
            b: 800,
        };
        let r = run_report(&tpl, 8, &work);
        assert_eq!(
            r,
            Report {
                placed: 0,
                missed: vec![(1, Miss::Launch)]
            }
        );
        assert_eq!(run(&tpl, 8, &work), (0, 1));
        assert_eq!(Miss::Window.code(), "window");
    }

    #[test]
    fn long_expansions_are_not_left_unexpanded() {
        let long = "x".repeat(5000);
        std::env::set_var("WINSPLIT_TEST_LONG_VALUE", &long);
        assert_eq!(
            expand_env_string(r"%WINSPLIT_TEST_LONG_VALUE%\a"),
            format!(r"{long}\a")
        );
        assert_eq!(expand_env_string("plain"), "plain");
        assert_eq!(*expand_env("plain").last().unwrap(), 0);
    }
}
