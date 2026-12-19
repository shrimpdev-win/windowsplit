//! 앱 묶음: 템플릿에 지정된 앱들을 (필요하면 실행해서) 각자의 영역에 배치한다.

use crate::config::{App, Template};
use crate::win::{self, wide, H, R};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, SW_SHOWNORMAL};

/// Balance both S_OK and S_FALSE on the worker that entered the apartment.
pub struct ComApartment(std::marker::PhantomData<*mut ()>);

impl ComApartment {
    pub fn init() -> Option<Self> {
        let hr = unsafe {
            CoInitializeEx(
                std::ptr::null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            )
        };
        (hr >= 0).then_some(Self(std::marker::PhantomData))
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// %환경변수%를 푼 문자열(끝에 0이 붙은 UTF-16). 실패하면 원래 문자열.
pub fn expand_env(s: &str) -> Vec<u16> {
    let src = wide(s);
    if !s.contains('%') {
        return src;
    }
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
    if !s.contains('%') {
        return s.to_owned();
    }
    let w = expand_env(s);
    String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(w.len())])
}

/// 셸로 파일·프로그램·URL을 연다. %환경변수%를 풀어 준다.
pub fn shell_open(path: &str, args: &str) -> bool {
    let path = path.trim().trim_matches('"');
    if path.is_empty() || path.contains('\0') || args.contains('\0') {
        return false;
    }
    let file = expand_env(path);
    let params = (!args.trim().is_empty()).then(|| expand_env(args));
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            windows_sys::w!("open"),
            file.as_ptr(),
            params.as_ref().map_or(std::ptr::null(), |w| w.as_ptr()),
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
    let is_exe = expand_env_string(app.path.trim())
        .trim_matches('"')
        .to_lowercase()
        .ends_with(".exe");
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

struct Job<'a> {
    zone: usize,
    app: &'a App,
    rule: win::WindowRule,
}

fn jobs(tpl: &Template) -> Vec<Job<'_>> {
    let mut jobs: Vec<_> = tpl
        .zones
        .iter()
        .enumerate()
        .filter_map(|(zone, z)| {
            let app = z.app.as_ref()?;
            Some(Job {
                zone,
                app,
                rule: win::WindowRule::new(app),
            })
        })
        .collect();
    // Preserve zone order within each pass. Specific titles claim their windows first.
    jobs.sort_by_key(|job| job.app.title.is_none());
    jobs
}

fn pending_match(pending: &[Job<'_>], window: &win::WindowInfo, existing: bool) -> Option<usize> {
    // Existing browser tabs may acquire a matching title after ShellExecute.
    pending
        .iter()
        .position(|job| {
            job.app.title.is_some() && (!existing || job.app.reuse) && job.rule.matches(window)
        })
        .or_else(|| {
            if existing {
                None
            } else {
                pending
                    .iter()
                    .position(|job| job.app.title.is_none() && job.rule.matches(window))
            }
        })
}

pub fn run_report(tpl: &Template, gap: i32, work: &R) -> Report {
    let _com = ComApartment::init();
    let rects = win::zone_rects(work, &tpl.zones, gap);
    let before = win::app_windows();
    let mut claimed = HashSet::new();
    let mut info = HashMap::new();
    let mut missed = Vec::new();
    let mut pending = jobs(tpl);
    let total = pending.len();

    // 1. Reuse only unclaimed windows. A refused placement must not launch a duplicate.
    pending.retain(|job| {
        if !job.app.reuse {
            return true;
        }
        let Some(h) = before.iter().copied().find(|h| {
            !claimed.contains(h)
                && job
                    .rule
                    .matches(info.entry(*h).or_insert_with(|| win::WindowInfo::read(*h)))
        }) else {
            return true;
        };
        claimed.insert(h);
        if win::place(h, &rects[job.zone], true).is_err() {
            missed.push((job.zone, Miss::Window));
        }
        false
    });

    // 2. One IconDock launch restores all groups for the same executable and profile.
    let mut docks = HashMap::new();
    pending.retain(|job| {
        let app = job.app;
        let launch = || should_launch(app) && shell_open(&app.path, &app.args);
        let path = expand_env_string(app.path.trim().trim_matches('"'));
        let ok = if win::is_icon_dock_path(&path) {
            *docks
                .entry((path.to_lowercase(), app.args.trim()))
                .or_insert_with(launch)
        } else {
            launch()
        };
        if !ok {
            missed.push((job.zone, Miss::Launch));
        }
        ok
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut new_windows: Vec<(H, usize)> = Vec::new();
    while !pending.is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(250));
        let mut batch = Vec::new();
        for h in win::app_windows() {
            if pending.is_empty() {
                break;
            }
            let existing = before.contains(&h);
            if claimed.contains(&h)
                || (existing && !pending.iter().any(|j| j.app.reuse && j.app.title.is_some()))
            {
                continue;
            }
            let window = win::WindowInfo::read(h);
            if let Some(pos) = pending_match(&pending, &window, existing) {
                let i = pending.remove(pos).zone;
                claimed.insert(h);
                if existing {
                    if win::place(h, &rects[i], true).is_err() {
                        missed.push((i, Miss::Window));
                    }
                } else {
                    batch.push((h, i));
                }
            }
        }
        if !batch.is_empty() {
            std::thread::sleep(Duration::from_millis(300));
            for (h, i) in batch {
                if win::place(h, &rects[i], true).is_ok() {
                    new_windows.push((h, i));
                } else {
                    missed.push((i, Miss::Window));
                }
            }
        }
    }

    // 3. Let new apps finish restoring their own positions. Never pull reused windows back.
    if !new_windows.is_empty() {
        std::thread::sleep(Duration::from_millis(1500));
        for (h, i) in new_windows {
            if unsafe { IsWindow(win::hwnd(h)) } == 0 || win::place(h, &rects[i], true).is_err() {
                missed.push((i, Miss::Window));
            }
        }
    }
    missed.extend(pending.iter().map(|j| (j.zone, Miss::Window)));
    missed.sort_by_key(|(i, _)| *i);
    Report {
        placed: total - missed.len(),
        missed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specific_titles_win_both_matching_passes() {
        let mut tpl = crate::config::Config::default().templates.remove(2);
        let mut specific = tpl.zones[0].app.clone().unwrap();
        specific.title = Some("Notes".into());
        tpl.zones[1].app = Some(specific);
        let mut pending = jobs(&tpl);
        assert_eq!(pending[0].zone, 1);
        let mut window = win::WindowInfo {
            exe: Some("notepad.exe".into()),
            title: "my notes".into(),
            dock: false,
        };
        pending.swap(0, 1);
        assert_eq!(pending_match(&pending, &window, false), Some(1));
        assert_eq!(pending_match(&pending, &window, true), Some(1));
        window.title = "new".into();
        assert_eq!(pending_match(&pending, &window, false), Some(0));
        assert_eq!(pending_match(&pending, &window, true), None);
    }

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
