//! 템플릿 편집기 창(`--edit` 모드). 화면은 WebView2 위의 HTML(ui/ 폴더)로 그리고,
//! 파일 저장·실행 중인 앱 조회·앱 묶음 테스트처럼 OS가 필요한 일만 여기서 처리한다.

use crate::config::{self, Config, Template};
use crate::lang::{self, M};
use crate::{bundle, icon, win};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Icon, Theme, Window, WindowBuilder};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
use wry::{PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

enum Ev {
    /// 화면(JS)에서 보낸 요청.
    Ipc(String),
    /// 앱 묶음 테스트가 끝남: (배치한 창 수, 실패 수), 또는 끝까지 돌지 못한 이유.
    TestDone(Result<bundle::Report, String>),
    /// 화면을 다 읽음(창 상태·아이콘을 이때부터 보낼 수 있다).
    Loaded,
    /// 다른 스레드에서 만든 앱 아이콘 `{소문자 경로: data URL}`.
    Icons(Map<String, Value>),
}

/// 앱 묶음 테스트를 돌린다. 안에서 패닉이 나도 오류 문구로 바꿔 돌려준다.
/// 그래야 "실행 중" 표시가 풀린다(패닉 내용은 main의 패닉 훅이 오류 기록 파일에 남긴다).
fn run_test<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|panic| {
        panic
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic".into())
    })
}

fn page() -> String {
    include_str!("../ui/editor.html")
        .replace("/*__CSS__*/", include_str!("../ui/editor.css"))
        .replace(
            "/*__JS__*/",
            concat!(
                include_str!("../ui/i18n.js"),
                "\n",
                include_str!("../ui/editor.js")
            ),
        )
}

/// 실행 중인 프로그램 목록. IconDock은 그룹마다 따로 선택할 수 있도록 모두 표시한다.
fn running_apps() -> Value {
    let me = std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().to_lowercase());
    let mut seen: Vec<String> = Vec::new();
    let mut list = Vec::new();
    for h in win::app_windows() {
        let Some(path) = win::exe_path(h) else {
            continue;
        };
        let path = stable_store_path(path);
        let key = path.to_lowercase();
        let group = win::is_icon_dock(h);
        // 스토어 앱의 껍데기 프로세스는 경로로 다시 실행할 수 없어 제외한다.
        if key.ends_with("\\applicationframehost.exe")
            || Some(&key) == me.as_ref()
            || (!group && seen.contains(&key))
        {
            continue;
        }
        seen.push(key);
        list.push(json!({ "path": path, "title": win::title(h), "match_title": group }));
    }
    Value::Array(list)
}

/// 스토어 앱의 실제 실행 파일은 버전이 붙은 폴더(`WindowsApps\Microsoft.WindowsTerminal_1.21…\WindowsTerminal.exe`)에 있어
/// 업데이트되면 경로가 바뀐다. 실행 별칭(`%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe`)이 있으면 그 경로를 대신 쓴다.
/// 창을 찾을 때는 win::same_program이 별칭(wt)과 창 프로세스(WindowsTerminal)를 같은 프로그램으로 본다.
fn stable_store_path(path: String) -> String {
    let key = path.to_lowercase();
    if key.contains("\\windowsapps\\microsoft.windowsterminal")
        && key.ends_with("\\windowsterminal.exe")
    {
        if let Some(alias) = std::env::var_os("LOCALAPPDATA")
            .map(|d| PathBuf::from(d).join("Microsoft\\WindowsApps\\wt.exe"))
        {
            if alias.exists() {
                return alias.to_string_lossy().into_owned();
            }
        }
    }
    path
}

fn browse(owner: isize) -> Option<String> {
    let filter = format!(
        "{}\0*.exe\0{}\0*.*\0\0",
        M::BrowsePrograms.text(),
        M::BrowseAll.text()
    );
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let mut file = [0u16; 1024];
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner as _;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        return None;
    }
    let len = file.iter().position(|&c| c == 0).unwrap_or(0);
    Some(String::from_utf16_lossy(&file[..len]))
}

/// 화면 쪽 `window.editor.<name>(arg)`를 부른다.
fn call(webview: &WebView, name: &str, arg: Value) {
    let _ = webview.evaluate_script(&format!("window.editor.{name}({arg})"));
}

/// 화면이 아직 받지 못할 수도 있는 알림(창 상태·아이콘). 함수가 없으면 조용히 넘어간다.
fn notify(webview: &WebView, name: &str, arg: Value) {
    let _ = webview.evaluate_script(&format!(
        "window.editor&&window.editor.{name}&&window.editor.{name}({arg})"
    ));
}

// ───────────────────────── 테마 ─────────────────────────

/// 설정의 테마 값이 어두운 쪽인지. "auto"는 Windows 앱 모드를 따른다.
fn is_dark(theme: &str) -> bool {
    match theme {
        "dark" => true,
        "light" => false,
        _ => !win::apps_use_light_theme(),
    }
}

/// tao에 넘길 테마. None이면 tao가 Windows 설정을 따르고, 설정이 바뀌면 알아서 다시 맞춘다.
fn window_theme(theme: &str) -> Option<Theme> {
    match theme {
        "dark" => Some(Theme::Dark),
        "light" => Some(Theme::Light),
        _ => None,
    }
}

/// 화면 바탕색(편집기 CSS의 앱 배경과 같은 값). 웹뷰가 그리기 전·크기를 바꾸는 순간에 이 색이 보인다.
fn background(dark: bool) -> (u8, u8, u8, u8) {
    if dark {
        (0x1B, 0x1C, 0x21, 0xFF)
    } else {
        (0xF3, 0xF4, 0xF7, 0xFF)
    }
}

/// 테마를 창(DWM 다크 모드 = 테두리·그림자·Alt+Tab 미리보기)과 바탕색에 바로 적용한다.
/// DWMWA_USE_IMMERSIVE_DARK_MODE는 tao의 set_theme가 설정한다 — 직접 쓰면 시스템 설정이 바뀔 때 tao가 되돌린다.
fn apply_theme(window: &Window, webview: &WebView, theme: &str) {
    window.set_theme(window_theme(theme));
    paint_background(window, webview, theme);
}

/// 바탕색만 테마에 맞춘다.
fn paint_background(window: &Window, webview: &WebView, theme: &str) {
    let bg = background(is_dark(theme));
    window.set_background_color(Some(bg));
    let _ = webview.set_background_color(bg);
    unsafe {
        windows_sys::Win32::Graphics::Gdi::InvalidateRect(window.hwnd() as _, std::ptr::null(), 1)
    };
}

// ───────────────────────── 제목 표시줄 없는 창 ─────────────────────────
// 기본 제목 표시줄은 없애고(화면이 40px 제목 표시줄을 직접 그린다) 나머지 창 동작은 Windows에 맡긴다.
// tao의 테두리 없는 창(with_decorations(false) + 그림자)은 WS_CAPTION·WS_THICKFRAME 스타일을 그대로 두고
// WM_NCCALCSIZE에서 클라이언트 영역만 넓힌다. 그래서 Aero 스냅(Win+화살표, 위로 끌어 최대화)·그림자·최소화 애니메이션이
// 그대로 살고, 왼쪽·오른쪽·아래의 크기 조절 띠는 보이지 않는 바깥 테두리(비클라이언트)로 남아 웹뷰와 상관없이 잡힌다.
// 위쪽만은 클라이언트 영역 안의 얇은 띠를 tao가 HTTOP으로 판정하는데, 웹뷰(WebView2 자식 창)가 그 위를 덮으면
// 마우스가 웹뷰로 가 버린다. 그래서 최대화가 아닐 때는 웹뷰를 그 띠 두께만큼 아래로 내려 위쪽 띠를 창이 받게 한다
// (그 띠는 창 바탕색으로 칠해진다). JS가 가장자리를 판정해 drag_resize_window를 부르는 방식보다 커서 모양·더블클릭·
// 스냅이 모두 Windows 기본 그대로라 튼튼하다. 최대화되면 tao가 클라이언트를 작업 영역에 딱 맞추므로(보이지 않는
// 테두리만큼 화면 밖으로 잘리지 않는다) 띠 없이 웹뷰를 창 전체에 둔다.

/// 웹뷰 위치를 창 상태에 맞춘다. wry가 WM_SIZE마다 웹뷰를 창 전체로 늘리므로 Resized 뒤에 다시 부른다.
fn place_webview(window: &Window, webview: &WebView) {
    let size = window.inner_size();
    if size.width == 0 || size.height == 0 || window.is_minimized() {
        return;
    }
    let top = if window.is_maximized() {
        0
    } else {
        win::top_resize_border(window.hwnd()).min(size.height / 4)
    };
    let _ = webview.set_bounds(Rect {
        position: wry::dpi::PhysicalPosition::new(0, top as i32).into(),
        size: wry::dpi::PhysicalSize::new(size.width, size.height - top).into(),
    });
}

/// 창 상태(최대화, 활성)가 마지막으로 알린 것과 다르면 화면에 알린다. `shown`이 None이면 아직 화면이 읽히기 전이다.
fn report_state(
    webview: &WebView,
    shown: &mut Option<(bool, bool)>,
    now: (bool, bool),
    force: bool,
) {
    if (force || shown.is_some()) && *shown != Some(now) {
        *shown = Some(now);
        notify(
            webview,
            "onWindowState",
            json!({ "maximized": now.0, "focused": now.1 }),
        );
    }
}

// ───────────────────────── 앱 아이콘 ─────────────────────────

/// 모든 템플릿의 영역 앱 경로.
fn zone_paths(cfg: &Config) -> Vec<String> {
    cfg.templates
        .iter()
        .flat_map(|t| &t.zones)
        .filter_map(|z| z.app.as_ref().map(|a| a.path.clone()))
        .collect()
}

/// 실행 중인 앱 목록(`running_apps`)의 경로.
fn app_paths(apps: &Value) -> Vec<String> {
    apps.as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["path"].as_str().map(str::to_string))
        .collect()
}

/// 아직 화면에 보내지 않은 경로의 아이콘을 다른 스레드에서 만들어 `Ev::Icons`로 보낸다(셸 아이콘 읽기는 느릴 수 있다).
fn request_icons(proxy: &EventLoopProxy<Ev>, sent: &mut HashSet<String>, paths: Vec<String>) {
    let mut new: Vec<String> = Vec::new();
    for p in paths {
        let key = p.to_lowercase();
        if !p.trim().is_empty() && sent.insert(key) {
            new.push(p);
        }
    }
    if new.is_empty() {
        return;
    }
    let proxy = proxy.clone();
    std::thread::spawn(move || {
        let map = icon::icons(&new);
        if !map.is_empty() {
            let _ = proxy.send_event(Ev::Icons(map));
        }
    });
}

/// 설정 파일이 마지막으로 바뀐 시각.
fn modified() -> Option<std::time::SystemTime> {
    std::fs::metadata(config::path())
        .and_then(|m| m.modified())
        .ok()
}

/// 실행 중인 트레이 프로그램에 메시지를 보낸다(설정 저장됨, 단축키 잠시 풀기 등). 떠 있지 않으면 아무 일도 없다.
fn notify_tray(msg: u32, wparam: usize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};
    let class = win::wide(crate::MAIN_CLASS);
    unsafe {
        let tray = FindWindowW(class.as_ptr(), std::ptr::null());
        if !tray.is_null() {
            PostMessageW(tray, msg, wparam, 0);
        }
    }
}

/// 트레이 프로그램에 메시지를 보내고 처리가 끝날 때까지 기다려 응답을 받는다(최대 1초).
/// 트레이가 떠 있지 않거나 응답하지 않으면 None.
fn ask_tray(msg: u32, wparam: usize) -> Option<isize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SendMessageTimeoutW, SMTO_ABORTIFHUNG, SMTO_BLOCK,
    };
    let class = win::wide(crate::MAIN_CLASS);
    unsafe {
        let tray = FindWindowW(class.as_ptr(), std::ptr::null());
        if tray.is_null() {
            return None;
        }
        let mut result: usize = 0;
        let ok = SendMessageTimeoutW(
            tray,
            msg,
            wparam,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            1000,
            &mut result,
        );
        (ok != 0).then_some(result as isize)
    }
}

/// 트레이가 지금 모니터마다 쓰고 있는 템플릿: `[{mon: 1부터 센 모니터 번호, name}]`. 트레이가 없으면 null.
/// 이름은 저장된 설정 파일에서 찾는다(트레이도 저장된 설정을 쓴다).
fn active_templates() -> Value {
    if ask_tray(crate::WM_QUERY_ACTIVE, usize::MAX).is_none() {
        return Value::Null;
    }
    let Ok(cfg) = config::load() else {
        return json!([]);
    };
    let list: Vec<Value> = (0..win::monitors().len())
        .filter_map(|mon| {
            let index = ask_tray(crate::WM_QUERY_ACTIVE, mon)?;
            let name = &cfg
                .templates
                .get(usize::try_from(index).ok()?.checked_sub(1)?)?
                .name;
            Some(json!({ "mon": mon + 1, "name": name }))
        })
        .collect();
    Value::Array(list)
}

/// 저장된 설정에서 이름이 `name`인 템플릿을 트레이에 켜 달라고 한다.
fn activate(name: &str) -> bool {
    let Ok(cfg) = config::load() else {
        return false;
    };
    let Some(index) = cfg.templates.iter().position(|t| t.name == name) else {
        return false;
    };
    ask_tray(crate::WM_ACTIVATE_TEMPLATE, index) == Some(1)
}

/// 첫 실행 안내를 이미 봤는지 적어 두는 파일(설정 파일과 따로 둔다: 저장하지 않은 편집과 섞이지 않게).
fn intro_mark() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("WindowSplit")
        .join("intro-seen")
}

/// 편집기 창의 최소 크기(논리 픽셀). 화면(ui/)은 이 크기에서도 배치가 깨지지 않게 만든다.
const MIN_W: f64 = 960.0;
const MIN_H: f64 = 600.0;

/// 창을 작업 영역에 맞춘 결과(물리 픽셀): 최소 안쪽 크기, 안쪽 크기, 바깥 왼쪽 위 위치.
#[derive(Debug, PartialEq)]
struct Fit {
    min: (u32, u32),
    inner: (u32, u32),
    pos: (i32, i32),
}

/// 창이 작업 영역 밖으로 넘치지 않게 줄이고 가운데에 놓는다. `frame`은 바깥 크기 - 안쪽 크기.
/// 높은 배율의 작은 화면에서는 최소 크기도 작업 영역에 맞게 줄인다(그대로 두면 창이 화면보다 커진다).
fn fit_window(inner: (u32, u32), frame: (u32, u32), min: (u32, u32), work: &win::R) -> Fit {
    let room = (
        (work.w().max(0) as u32).saturating_sub(frame.0),
        (work.h().max(0) as u32).saturating_sub(frame.1),
    );
    let min = (min.0.min(room.0), min.1.min(room.1));
    let inner = (
        inner.0.min(room.0).max(min.0),
        inner.1.min(room.1).max(min.1),
    );
    let (w, h) = ((inner.0 + frame.0) as i32, (inner.1 + frame.1) as i32);
    Fit {
        min,
        inner,
        pos: (work.l + (work.w() - w) / 2, work.t + (work.h() - h) / 2),
    }
}

fn fatal(text: &str) -> ! {
    let (t, c) = (win::wide(text), win::wide(M::AppName.text()));
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            t.as_ptr(),
            c.as_ptr(),
            MB_OK | MB_ICONERROR,
        )
    };
    std::process::exit(1)
}

pub fn run() {
    let (cfg, error) = match config::load() {
        Ok(c) => (c, None),
        Err(e) => (Config::default(), Some(e)),
    };
    lang::set(&cfg.language);
    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    // 화면을 띄우지 않고 "불러오기 → 저장 → 종료"만 확인하는 자체 점검 모드.
    let selftest = std::env::var_os("WINSPLIT_EDIT_SELFTEST").is_some();
    // 저장된 테마와 지금 보이는 테마(설정 화면에서 저장 전에 미리 바꿨을 수 있다).
    let mut saved_theme = cfg.theme.clone();
    let mut theme = saved_theme.clone();
    let bg = background(is_dark(&theme));
    // 제목 표시줄은 화면이 그린다(위 "제목 표시줄 없는 창" 설명). 그림자·크기 조절 테두리는 남긴다.
    let window = WindowBuilder::new()
        .with_title(M::EditorTitle.text())
        .with_inner_size(LogicalSize::new(1500.0, 860.0))
        .with_min_inner_size(LogicalSize::new(MIN_W, MIN_H))
        .with_visible(false)
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_theme(window_theme(&theme))
        .with_background_color(bg)
        .with_window_icon(Icon::from_resource(1, None).ok())
        .build(&event_loop)
        .unwrap_or_else(|e| fatal(&M::EditorWindowFailed.with(&[&e.to_string()])));
    win::round_corners(window.hwnd());

    // tao가 DPI 인식을 켠 뒤에 재야 실제 픽셀 크기가 나온다.
    let mons = win::monitors();
    let (x, y) = win::cursor();
    let current = win::monitor_at(&mons, x, y);
    let work = mons[current].work;
    let monitor_list: Vec<Value> = mons
        .iter()
        .map(|m| json!({ "w": m.work.w(), "h": m.work.h(), "primary": m.primary }))
        .collect();
    // 커서가 있는 모니터로 먼저 옮긴 뒤에 잰다. 배율이 다른 모니터로 옮겨지면 창 크기가 그 배율로 바뀐다.
    // 작은 화면에서는 작업 영역에 맞게 줄이고, 그 모니터 가운데에 놓는다.
    window.set_outer_position(PhysicalPosition::new(work.l, work.t));
    let (outer, inner) = (window.outer_size(), window.inner_size());
    let frame = (
        outer.width.saturating_sub(inner.width),
        outer.height.saturating_sub(inner.height),
    );
    let min = LogicalSize::new(MIN_W, MIN_H).to_physical::<u32>(window.scale_factor());
    let fit = fit_window(
        (inner.width, inner.height),
        frame,
        (min.width, min.height),
        &work,
    );
    // 테두리 없는 창의 최소 크기는 tao가 바깥 크기로 적용한다(WM_GETMINMAXINFO). 보이지 않는 크기 조절 테두리만큼
    // 더해야 안쪽(화면이 쓰는 영역)이 최소 크기를 지킨다. 줄이지 않았으면 배율이 바뀌어도 따라가게 논리 단위로 둔다.
    if fit.min == (min.width, min.height) {
        let scale = window.scale_factor();
        window.set_min_inner_size(Some(LogicalSize::new(
            MIN_W + frame.0 as f64 / scale,
            MIN_H + frame.1 as f64 / scale,
        )));
    } else {
        window.set_min_inner_size(Some(PhysicalSize::new(
            fit.min.0 + frame.0,
            fit.min.1 + frame.1,
        )));
    }
    if fit.inner != (inner.width, inner.height) {
        window.set_inner_size(PhysicalSize::new(fit.inner.0, fit.inner.1));
    }
    window.set_outer_position(PhysicalPosition::new(fit.pos.0, fit.pos.1));
    let apps = running_apps();
    // 아이콘은 화면을 띄운 뒤 다른 스레드에서 만들어 onIcons로 보낸다(시작을 늦추지 않게).
    let icon_paths: Vec<String> = app_paths(&apps)
        .into_iter()
        .chain(zone_paths(&cfg))
        .collect();
    let init = json!({
        "config": cfg, "apps": apps, "monitors": monitor_list, "current": current,
        "error": error, "selftest": selftest, "icons": {},
        // 트레이가 지금 쓰는 템플릿(null이면 트레이가 꺼져 있음)과 첫 실행 안내를 보여 줄지.
        "active": if selftest { Value::Null } else { active_templates() },
        "intro": !selftest && !intro_mark().exists(),
        // 템플릿을 이미 손본 사람(예전 버전에서 올라온 사람)에게는 첫 안내 대신 "바뀐 점"을 보여 준다.
        "upgrade": serde_json::to_value(&cfg.templates).ok() != serde_json::to_value(&Config::default().templates).ok(),
        // 설정이 "auto"일 때 화면이 쓸 언어.
        "system_language": lang::CODES[lang::system()],
    });

    let data_dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("WindowSplit")
        .join("webview");
    let mut context = WebContext::new(Some(data_dir));
    let ipc = proxy.clone();
    let loaded = proxy.clone();
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_html(page())
        .with_initialization_script(format!("window.__INIT__ = {init};"))
        .with_background_color(bg)
        .with_browser_accelerator_keys(false)
        .with_ipc_handler(move |req| {
            let _ = ipc.send_event(Ev::Ipc(req.body().clone()));
        })
        .with_on_page_load_handler(move |event, _| {
            if let PageLoadEvent::Finished = event {
                let _ = loaded.send_event(Ev::Loaded);
            }
        })
        .build(&window)
        .unwrap_or_else(|e| fatal(&M::EditorViewFailed.with(&[&e.to_string()])));
    place_webview(&window, &webview);
    // 웹뷰를 만든 뒤에 보인다(빈 흰 창이 먼저 보이지 않게). 바탕색은 테마 색이다.
    window.set_visible(!selftest);

    // 마지막으로 불러오거나 저장한 시점의 설정 파일 수정 시각.
    let mut stamp = modified();
    // 앱 묶음 테스트가 도는 중인지. 도는 동안 다시 요청이 와도 무시한다(같은 앱이 여러 번 뜨지 않게).
    let mut testing = false;
    // 트레이에 전역 단축키를 잠시 풀어 달라고 한 상태인지.
    let mut paused = false;
    // 아이콘을 이미 요청한 경로(소문자). 화면을 다 읽기 전에는 보내지 않고 모아 둔다.
    let mut sent: HashSet<String> = HashSet::new();
    let mut pending_icons = Some(icon_paths);
    // 화면에 마지막으로 알린 창 상태. 처음 읽은 뒤 한 번은 꼭 보낸다.
    let mut shown_state: Option<(bool, bool)> = None;
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            // 단축키 입력 칸에 포커스를 둔 채 닫혀도 전역 단축키가 꺼진 채 남지 않게 한다.
            Event::LoopDestroyed => {
                if paused {
                    notify_tray(crate::WM_HOTKEYS_PAUSE, 0);
                }
            }
            // 저장하지 않은 변경이 있으면 화면 쪽에서 확인한 뒤 "cancel"을 보낸다.
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => call(&webview, "onCloseRequest", Value::Null),
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => {
                place_webview(&window, &webview);
                let now = (window.is_maximized(), window.is_focused());
                report_state(&webview, &mut shown_state, now, false);
            }
            // tao가 창 테마를 바꿨다("auto"에서 Windows 앱 모드가 바뀌었거나 set_theme). 바탕색만 따라간다.
            Event::WindowEvent {
                event: WindowEvent::ThemeChanged(_),
                ..
            } => paint_background(&window, &webview, &theme),
            Event::WindowEvent {
                event: WindowEvent::Focused(focused),
                ..
            } => {
                report_state(
                    &webview,
                    &mut shown_state,
                    (window.is_maximized(), focused),
                    false,
                );
                if !focused {
                    return;
                }
                // 편집기가 열려 있는 동안 트레이 메뉴에서 설정을 바꿨을 수 있다(배치 저장, 켜질 때 앱 묶음 실행).
                // 창으로 돌아올 때 파일이 바뀌어 있으면 화면에 알려 다시 불러오게 한다.
                let now = modified();
                if now != stamp {
                    stamp = now;
                    if let Ok(cfg) = config::load() {
                        lang::set(&cfg.language);
                        window.set_title(M::EditorTitle.text());
                        if cfg.theme != saved_theme {
                            saved_theme = cfg.theme.clone();
                            theme = saved_theme.clone();
                            apply_theme(&window, &webview, &theme);
                        }
                        if shown_state.is_some() {
                            request_icons(&proxy, &mut sent, zone_paths(&cfg));
                        }
                        call(&webview, "onExternalChange", json!(cfg));
                    }
                }
            }
            Event::UserEvent(Ev::Loaded) => {
                // 화면이 새로 읽힐 때마다(처음 포함) 창 상태를 다시 알린다. 아이콘은 처음 한 번만 모아 보낸다.
                shown_state = None;
                report_state(
                    &webview,
                    &mut shown_state,
                    (window.is_maximized(), window.is_focused()),
                    true,
                );
                if let Some(paths) = pending_icons.take() {
                    request_icons(&proxy, &mut sent, paths);
                }
            }
            Event::UserEvent(Ev::Icons(map)) => notify(&webview, "onIcons", Value::Object(map)),
            Event::UserEvent(Ev::TestDone(result)) => {
                testing = false;
                match result {
                    Ok(report) => {
                        let misses: Vec<Value> = report
                            .missed
                            .iter()
                            .map(|(zone, why)| json!({ "zone": zone, "why": why.code() }))
                            .collect();
                        call(
                            &webview,
                            "onTestDone",
                            json!([report.placed, report.missed.len(), Value::Null, misses]),
                        )
                    }
                    Err(e) => call(&webview, "onTestDone", json!([0, 0, e])),
                }
            }
            Event::UserEvent(Ev::Ipc(text)) => {
                let Ok(msg) = serde_json::from_str::<Value>(&text) else {
                    return;
                };
                match msg["cmd"].as_str().unwrap_or("") {
                    "cancel" => *flow = ControlFlow::Exit,
                    // 화면이 그린 제목 표시줄의 단추·빈 곳.
                    "win" => match msg["op"].as_str().unwrap_or("") {
                        "drag" => {
                            let _ = window.drag_window();
                        }
                        "min" => window.set_minimized(true),
                        "max" => window.set_maximized(!window.is_maximized()),
                        // ✕는 Alt+F4와 같다: 저장하지 않은 변경이 있으면 화면이 먼저 묻고 "cancel"을 보낸다.
                        "close" => call(&webview, "onCloseRequest", Value::Null),
                        _ => {}
                    },
                    // 설정 화면에서 테마를 고르는 즉시(저장 전) 창 테두리·바탕색도 바꾼다.
                    "theme" => {
                        if let Some(value) = msg["value"].as_str() {
                            theme = value.to_string();
                            apply_theme(&window, &webview, &theme);
                        }
                    }
                    "save" => {
                        let saved = serde_json::from_value::<Config>(msg["config"].clone())
                            .map_err(|e| M::ConfigFormat.with(&[&e.to_string()]))
                            .and_then(|c| config::save(&c).map(|()| c));
                        match saved {
                            // 자체 점검일 때만 저장 후 종료한다. 평소에는 창을 열어 둔 채 계속 편집한다.
                            Ok(_) if selftest => *flow = ControlFlow::Exit,
                            Ok(saved) => {
                                lang::set(&saved.language);
                                window.set_title(M::EditorTitle.text());
                                saved_theme = saved.theme.clone();
                                theme = saved_theme.clone();
                                apply_theme(&window, &webview, &theme);
                                stamp = modified();
                                // 트레이가 새 설정을 받아들인 뒤에 무엇이 켜져 있는지 묻는다(보내고 기다림).
                                if ask_tray(crate::WM_CONFIG_SAVED, 0).is_some() {
                                    call(&webview, "onActive", active_templates());
                                }
                                request_icons(&proxy, &mut sent, zone_paths(&saved));
                                call(&webview, "onSaved", Value::Null);
                            }
                            Err(e) => call(&webview, "onSaveError", json!(e)),
                        }
                    }
                    // 단축키 입력 칸에 포커스가 있는 동안만 전역 단축키를 풀어 달라고 한다.
                    "capture" if !selftest => {
                        let on = msg["on"].as_bool().unwrap_or(false);
                        if on != paused {
                            paused = on;
                            notify_tray(crate::WM_HOTKEYS_PAUSE, on as usize);
                        }
                    }
                    "active" => call(&webview, "onActive", active_templates()),
                    "activate" if !selftest => {
                        activate(msg["name"].as_str().unwrap_or(""));
                        call(&webview, "onActive", active_templates());
                    }
                    "introSeen" => {
                        let mark = intro_mark();
                        if let Some(dir) = mark.parent() {
                            let _ = std::fs::create_dir_all(dir);
                        }
                        let _ = std::fs::write(mark, b"");
                    }
                    "apps" => {
                        let apps = running_apps();
                        request_icons(&proxy, &mut sent, app_paths(&apps));
                        call(&webview, "onApps", apps);
                    }
                    "browse" => {
                        let picked = browse(window.hwnd());
                        request_icons(&proxy, &mut sent, picked.iter().cloned().collect());
                        call(&webview, "onBrowse", json!(picked));
                    }
                    // 지금 각 영역에 놓여 있는 창의 프로그램을 알려 준다(트레이의 "현재 배치를 템플릿에 저장"과 같은 규칙).
                    // 화면이 받은 목록으로 영역의 앱을 채우고, 저장은 사용자가 한다.
                    "fill" => {
                        let Ok(tpl) = serde_json::from_value::<Template>(msg["template"].clone())
                        else {
                            return call(&webview, "onFill", Value::Null);
                        };
                        let gap = msg["gap"].as_i64().unwrap_or(8) as i32;
                        let mons = win::monitors();
                        let (x, y) = win::cursor();
                        let here = win::monitor_at(&mons, x, y);
                        let Some(work) = mons
                            .get(win::target_monitor(&tpl, here, mons.len()))
                            .map(|m| m.work)
                        else {
                            return call(&webview, "onFill", Value::Null);
                        };
                        let me = std::env::current_exe()
                            .ok()
                            .map(|p| p.to_string_lossy().to_lowercase());
                        let mut used = Vec::new();
                        let mut found = Vec::new();
                        let mut paths = Vec::new();
                        for (i, rect) in win::zone_rects(&work, &tpl.zones, gap).iter().enumerate()
                        {
                            let Some(h) = win::window_in_zone(rect, &used) else {
                                continue;
                            };
                            used.push(h);
                            let Some(path) = win::exe_path(h) else {
                                continue;
                            };
                            let key = path.to_lowercase();
                            // 스토어 앱의 껍데기 프로세스와 이 편집기 자신은 넣지 않는다.
                            if key.ends_with("\\applicationframehost.exe")
                                || Some(&key) == me.as_ref()
                            {
                                continue;
                            }
                            let path = stable_store_path(path);
                            let group = win::is_icon_dock(h).then(|| win::title(h));
                            paths.push(path.clone());
                            found.push(json!({ "zone": i, "path": path, "title": group }));
                        }
                        request_icons(&proxy, &mut sent, paths);
                        call(&webview, "onFill", json!(found));
                    }
                    "test" if !testing => {
                        let tpl = match serde_json::from_value::<Template>(msg["template"].clone())
                        {
                            Ok(t) => t,
                            // 화면이 "실행 중" 표시를 풀 수 있도록 실패도 끝났다고 알린다.
                            // 설정 파일과는 상관없으므로 오류 원문만 넘긴다(앞말은 화면의 testErr가 붙인다).
                            Err(e) => {
                                return call(&webview, "onTestDone", json!([0, 0, e.to_string()]))
                            }
                        };
                        testing = true;
                        let gap = msg["gap"].as_i64().unwrap_or(8) as i32;
                        let done = proxy.clone();
                        // 편집기 창은 건드리지 않는다(내리거나 닫지 않는다). 배치된 창들이 그 위로 올라온다.
                        // 템플릿에 지정된 모니터, 없으면 커서가 있는 모니터에 배치한다.
                        let mons = win::monitors();
                        let (x, y) = win::cursor();
                        let here = win::monitor_at(&mons, x, y);
                        let Some(work) = mons
                            .get(win::target_monitor(&tpl, here, mons.len()))
                            .map(|m| m.work)
                        else {
                            testing = false;
                            return call(&webview, "onTestDone", json!([0, 0, "no monitor"]));
                        };
                        std::thread::spawn(move || {
                            // bundle::run은 새로 띄운 창이 자리 잡을 때까지(1.5초 재배치 포함) 기다렸다 돌아오므로
                            // 트레이의 앱 묶음 실행처럼 바로 알린다. 패닉이 나도 끝났다고 알린다.
                            let result = run_test(|| bundle::run_report(&tpl, gap, &work));
                            let _ = done.send_event(Ev::TestDone(result));
                        });
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::R;

    const FRAME: (u32, u32) = (16, 39);

    #[test]
    fn test_run_reports_a_panic_instead_of_hanging() {
        assert_eq!(run_test(|| (3, 1)), Ok((3, 1)));
        assert_eq!(
            run_test(|| panic!("창 목록을 읽지 못함")),
            Err("창 목록을 읽지 못함".to_string())
        );
        let n = 7;
        assert_eq!(
            run_test(|| panic!("{n}개 실패")),
            Err("7개 실패".to_string())
        );
    }

    #[test]
    fn keeps_size_on_large_screen() {
        let work = R {
            l: 0,
            t: 0,
            r: 2560,
            b: 1400,
        };
        let fit = fit_window((1500, 860), FRAME, (960, 600), &work);
        assert_eq!(
            fit,
            Fit {
                min: (960, 600),
                inner: (1500, 860),
                pos: (522, 250)
            }
        );
    }

    #[test]
    fn shrinks_to_small_screen() {
        let work = R {
            l: 0,
            t: 0,
            r: 1366,
            b: 728,
        };
        let fit = fit_window((1500, 860), FRAME, (960, 600), &work);
        assert_eq!(
            fit,
            Fit {
                min: (960, 600),
                inner: (1350, 689),
                pos: (0, 0)
            }
        );
    }

    #[test]
    fn lowers_min_size_when_screen_is_smaller() {
        // 1920×1040 작업 영역, 200% 배율: 최소 960×600(논리) = 1920×1200(물리)은 화면보다 크다.
        let work = R {
            l: 0,
            t: 0,
            r: 1920,
            b: 1040,
        };
        let fit = fit_window((3000, 1720), FRAME, (1920, 1200), &work);
        assert_eq!(
            fit,
            Fit {
                min: (1904, 1001),
                inner: (1904, 1001),
                pos: (0, 0)
            }
        );
    }

    #[test]
    fn centers_on_monitor_left_of_primary() {
        let work = R {
            l: -1920,
            t: -200,
            r: 0,
            b: 880,
        };
        let fit = fit_window((1500, 860), FRAME, (960, 600), &work);
        assert_eq!(fit.pos, (-1920 + 202, -200 + 90));
    }
}
