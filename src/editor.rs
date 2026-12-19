//! 템플릿 편집기 창(`--edit` 모드). 화면은 WebView2 위의 HTML(ui/ 폴더)로 그리고,
//! 파일 저장·실행 중인 앱 조회·앱 묶음 테스트처럼 OS가 필요한 일만 여기서 처리한다.

use crate::config::{self, Config, Template};
use crate::lang::{self, M};
use crate::{bundle, icon, win};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, SystemTime};
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::run_return::EventLoopExtRunReturn;
use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows};
use tao::window::{Icon, Theme, Window, WindowBuilder};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, MessageBoxW, PostMessageW, SendMessageTimeoutW, MB_ICONERROR, MB_OK,
    SMTO_ABORTIFHUNG, SMTO_BLOCK, WM_NCDESTROY, WM_SETFOCUS,
};
use wry::WebViewExtWindows;
use wry::{PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

enum Ev {
    /// 화면(JS)에서 보낸 요청.
    Ipc(String),
    /// 앱 묶음 테스트가 끝남: (배치한 창 수, 실패 수), 또는 끝까지 돌지 못한 이유.
    TestDone(Result<bundle::Report, String>, Option<u64>),
    /// 화면을 다 읽음(창 상태·아이콘을 이때부터 보낼 수 있다).
    Loaded(bool),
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

fn page() -> Result<String, String> {
    use windows_sys::Win32::Storage::Compression::{
        CloseDecompressor, CreateDecompressor, Decompress, COMPRESS_ALGORITHM_MSZIP,
    };

    let (size, bytes) = include_bytes!(concat!(env!("OUT_DIR"), "/editor.bin"))
        .split_first_chunk()
        .ok_or("Missing editor data")?;
    let size = u32::from_le_bytes(*size) as usize;
    let mut page = vec![0u8; size];
    if size == 0 {
        page.extend_from_slice(bytes);
    } else {
        unsafe {
            let mut handle = std::ptr::null_mut();
            if CreateDecompressor(COMPRESS_ALGORITHM_MSZIP, std::ptr::null(), &mut handle) == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let mut written = 0;
            let ok = Decompress(
                handle,
                bytes.as_ptr().cast(),
                bytes.len(),
                page.as_mut_ptr().cast(),
                size,
                &mut written,
            );
            CloseDecompressor(handle);
            if ok == 0 || written != size {
                return Err("Invalid editor data".into());
            }
        }
    }
    String::from_utf8(page).map_err(|e| e.to_string())
}

/// 실행 중인 프로그램 목록. IconDock은 그룹마다 따로 선택할 수 있도록 모두 표시한다.
fn running_apps() -> Value {
    let me = std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().to_lowercase());
    let mut seen = HashSet::new();
    let mut list = Vec::new();
    for h in win::app_windows() {
        let Some(path) = win::capture_path(h, me.as_deref()) else {
            continue;
        };
        let group = win::is_icon_dock(h);
        if !group && !seen.insert(path.to_lowercase()) {
            continue;
        }
        list.push(json!({ "path": path, "title": win::title(h), "match_title": group }));
    }
    Value::Array(list)
}

fn ipc_gap(gap: &Value) -> i32 {
    gap.as_f64()
        .filter(|n| n.is_finite())
        .unwrap_or(8.0)
        .round()
        .clamp(0.0, config::MAX_GAP as f64) as i32
}

fn decode_path(file: &[u16]) -> Option<String> {
    let len = file.iter().position(|&c| c == 0)?;
    (len > 0).then(|| String::from_utf16_lossy(&file[..len]))
}

fn browse(owner: isize) -> Option<String> {
    let filter = format!(
        "{}\0*.exe\0{}\0*.*\0\0",
        M::BrowsePrograms.text(),
        M::BrowseAll.text()
    );
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let mut file = vec![0u16; 32768];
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
    decode_path(&file)
}

fn evaluate(webview: &WebView, script: &str) -> bool {
    if let Err(error) = webview.evaluate_script(script) {
        crate::log_error(&format!("WebView2 evaluate_script failed ({error})"));
        return false;
    }
    true
}

fn call(webview: &WebView, name: &str, arg: Value) {
    evaluate(webview, &format!("window.editor?.{name}?.({arg})"));
}

fn reply(webview: &WebView, name: &str, arg: Value, request: Option<u64>) {
    if let Some(id) = request {
        evaluate(webview, &format!("window.editor?.{name}?.({arg},{id})"));
    } else {
        call(webview, name, arg);
    }
}

fn request_close(webview: &WebView, loaded: bool, flow: &mut ControlFlow) {
    let script = r#"if (typeof window.editor?.onCloseRequest === 'function') {
        window.editor.onCloseRequest();
    } else {
        window.ipc.postMessage(JSON.stringify({cmd:'cancel'}));
    }"#;
    if !loaded || !evaluate(webview, script) {
        *flow = ControlFlow::Exit;
    }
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
    paint_background(window, webview, is_dark(theme));
}

fn web_theme(dark: bool) -> wry::Theme {
    if dark {
        wry::Theme::Dark
    } else {
        wry::Theme::Light
    }
}

fn paint_background(window: &Window, webview: &WebView, dark: bool) {
    let bg = background(dark);
    window.set_background_color(Some(bg));
    let _ = webview.set_theme(web_theme(dark));
    let _ = webview.set_background_color(bg);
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

// The child is sized only here. Leave the native top hit-test strip outside WebView2.
fn web_bounds(window: &Window, size: PhysicalSize<u32>) -> Rect {
    let top = if window.is_maximized() {
        0
    } else {
        win::top_resize_border(window.hwnd())
            .clamp(4, 8)
            .min(size.height / 4)
    };
    Rect {
        position: wry::dpi::PhysicalPosition::new(0, top as i32).into(),
        size: wry::dpi::PhysicalSize::new(size.width, size.height - top).into(),
    }
}

fn place_webview(window: &Window, webview: &WebView, size: PhysicalSize<u32>, last: &mut Rect) {
    if size.width == 0 || size.height == 0 || window.is_minimized() {
        return;
    }
    let bounds = web_bounds(window, size);
    if bounds.position == last.position && bounds.size == last.size {
        return;
    }
    match webview.set_bounds(bounds) {
        Ok(()) => *last = bounds,
        Err(e) => crate::log_error(&format!("WebView2 set_bounds failed ({e})")),
    }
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
        call(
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

struct IconWorker {
    requests: mpsc::Sender<Vec<String>>,
    sent: HashSet<String>,
}

impl IconWorker {
    fn new(proxy: EventLoopProxy<Ev>) -> Self {
        let (requests, rx) = mpsc::channel::<Vec<String>>();
        std::thread::spawn(move || {
            while let Ok(mut paths) = rx.recv() {
                paths.extend(rx.try_iter().flatten());
                let map = crate::guarded(Map::new(), || icon::icons(&paths));
                if !map.is_empty() && proxy.send_event(Ev::Icons(map)).is_err() {
                    break;
                }
            }
        });
        Self {
            requests,
            sent: HashSet::new(),
        }
    }

    fn request(&mut self, mut paths: Vec<String>) {
        paths.retain(|p| !p.trim().is_empty() && self.sent.insert(p.to_lowercase()));
        if !paths.is_empty() {
            let _ = self.requests.send(paths);
        }
    }
}

/// 설정 파일이 마지막으로 바뀐 시각.
fn modified() -> Option<std::time::SystemTime> {
    std::fs::metadata(config::path())
        .and_then(|m| m.modified())
        .ok()
}

fn tray_handle() -> win::H {
    unsafe { FindWindowW(win::wide(crate::MAIN_CLASS).as_ptr(), std::ptr::null()) as win::H }
}

fn notify_tray(msg: u32, wparam: usize) {
    let tray = tray_handle();
    if tray != 0 {
        unsafe { PostMessageW(win::hwnd(tray), msg, wparam, 0) };
    }
}

fn ask_tray(tray: win::H, msg: u32, wparam: usize) -> Option<isize> {
    if tray == 0 {
        return None;
    }
    let mut result = 0;
    let timeout = if msg == crate::WM_QUERY_ACTIVE {
        100
    } else {
        500
    };
    let ok = unsafe {
        SendMessageTimeoutW(
            win::hwnd(tray),
            msg,
            wparam,
            0,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            timeout,
            &mut result,
        )
    };
    (ok != 0).then_some(result as isize)
}

fn active_templates(cfg: &Config, count: usize) -> Value {
    let tray = tray_handle();
    let mut list = Vec::new();
    for mon in 0..count {
        let Some(index) = ask_tray(tray, crate::WM_QUERY_ACTIVE, mon) else {
            return Value::Null;
        };
        if let Some(t) = (index as usize)
            .checked_sub(1)
            .and_then(|i| cfg.templates.get(i))
        {
            list.push(json!({ "mon": mon + 1, "name": t.name }));
        }
    }
    Value::Array(list)
}

fn activate(name: &str, cfg: &Config) {
    if let Some(index) = cfg.templates.iter().position(|t| t.name == name) {
        ask_tray(tray_handle(), crate::WM_ACTIVATE_TEMPLATE, index);
    }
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

fn monitor_scale(x: i32, y: i32, fallback: f64) -> f64 {
    let handle = win::monitor_handle_at(x, y);
    let (mut dx, mut dy) = (0u32, 0u32);
    if unsafe { GetDpiForMonitor(handle as _, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) } == 0 && dx > 0
    {
        dx as f64 / 96.0
    } else {
        fallback
    }
}

fn update_min_size(window: &Window, size: PhysicalSize<u32>, work: &win::R, scale: f64) -> Fit {
    let (outer, inner) = (window.outer_size(), window.inner_size());
    let frame = (
        outer.width.saturating_sub(inner.width),
        outer.height.saturating_sub(inner.height),
    );
    let min = LogicalSize::new(MIN_W, MIN_H).to_physical::<u32>(scale);
    let fit = fit_window(
        (size.width, size.height),
        frame,
        (min.width, min.height),
        work,
    );
    // Tao uses the outer bounds for an undecorated window's WM_GETMINMAXINFO.
    window.set_min_inner_size(Some(PhysicalSize::new(
        fit.min.0 + frame.0,
        fit.min.1 + frame.1,
    )));
    fit
}

struct TempProfile(PathBuf);

impl TempProfile {
    fn create() -> Result<Self, String> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "winsplit-webview-{}-{nonce}-{seq}",
            std::process::id()
        ));
        std::fs::create_dir(&path).map_err(|e| e.to_string())?;
        Ok(Self(path))
    }
}

impl Drop for TempProfile {
    fn drop(&mut self) {
        // WebView2 may hold profile files briefly after the controller has closed.
        for _ in 0..40 {
            match std::fs::remove_dir_all(&self.0) {
                Ok(()) => return,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        crate::log_error(&format!(
            "Could not remove temporary WebView2 profile {}",
            self.0.display()
        ));
    }
}

fn trusted_ipc(uri: &wry::http::Uri) -> bool {
    uri == "about:blank"
}

// Avoid a blocking WebView2 error dialog when the profile path is not writable.
fn check_profile(dir: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;
    std::fs::create_dir_all(dir)?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(dir.join(format!(".winsplit-{}.tmp", std::process::id())))?;
    Ok(())
}

// Wry skips its parent subclass for child views. Forward focus before Tao sees
// WM_SETFOCUS so the nested WM_KILLFOCUS cannot leave the active editor blurred.
fn forward_focus(window: &Window, webview: &Rc<WebView>) {
    unsafe extern "system" fn subclass(
        hwnd: HWND,
        msg: u32,
        w: WPARAM,
        l: LPARAM,
        id: usize,
        data: usize,
    ) -> LRESULT {
        let view = data as *mut Weak<WebView>;
        match msg {
            WM_SETFOCUS => {
                if let Some(view) = (*view).upgrade() {
                    let _ = view.focus();
                }
            }
            WM_NCDESTROY => {
                RemoveWindowSubclass(hwnd, Some(subclass), id);
                drop(Box::from_raw(view));
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }

    // The parent may outlive the controller during profile cleanup.
    let view = Box::into_raw(Box::new(Rc::downgrade(webview)));
    unsafe {
        if SetWindowSubclass(window.hwnd() as HWND, Some(subclass), 1, view as usize) == 0 {
            drop(Box::from_raw(view));
            crate::log_error("Could not install WebView2 focus handler");
        }
    }
}

fn build_view(
    window: &Window,
    proxy: &EventLoopProxy<Ev>,
    init: &Value,
    dark: bool,
    bounds: Rect,
    selftest: bool,
) -> Result<(WebView, WebContext, Option<TempProfile>), String> {
    let markup = page()?;
    let build = |dir| {
        let mut context = WebContext::new(Some(dir));
        let ipc = proxy.clone();
        let loaded = proxy.clone();
        let webview = WebViewBuilder::new_with_web_context(&mut context)
            // NavigateToString starts a data: navigation on WebView2. Bootstrap the
            // bundled markup in about:blank instead, keeping one strict navigation policy.
            .with_url("about:blank")
            .with_initialization_script(format!(
                r#"
                if (window === window.top && location.href === "about:blank") {{
                    window.__INIT__ = {init};
                    document.addEventListener("DOMContentLoaded", () => {{
                        document.open();
                        document.write({});
                        document.close();
                    }}, {{once: true}});
                }}
            "#,
                json!(markup)
            ))
            .with_background_color(background(dark))
            .with_theme(web_theme(dark))
            .with_bounds(bounds)
            // Wait for the parent's WM_SETFOCUS instead of focusing the hidden child.
            .with_focused(false)
            .with_browser_accelerator_keys(false)
            .with_default_context_menus(false)
            .with_navigation_handler(|u| u == "about:blank")
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_drag_drop_handler(|_| true)
            .with_download_started_handler(|_, _| false)
            .with_ipc_handler(move |req| {
                if trusted_ipc(req.uri()) {
                    let _ = ipc.send_event(Ev::Ipc(req.into_body()));
                }
            })
            .with_on_page_load_handler(move |event, url| {
                let ready = matches!(event, PageLoadEvent::Finished) && url == "about:blank";
                let _ = loaded.send_event(Ev::Loaded(ready));
            })
            .build_as_child(window)?;
        Ok::<_, wry::Error>((webview, context))
    };
    if !selftest {
        let dir = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("WindowSplit")
            .join("webview");
        let primary = check_profile(&dir)
            .map_err(|e| e.to_string())
            .and_then(|_| build(dir).map_err(|e| e.to_string()));
        match primary {
            Ok((view, context)) => return Ok((view, context, None)),
            Err(e) => crate::log_error(&format!(
                "WebView2 profile failed, retrying in a temporary directory ({e})"
            )),
        }
    }
    let profile = TempProfile::create()?;
    let (view, context) = build(profile.0.clone()).map_err(|e| e.to_string())?;
    Ok((view, context, Some(profile)))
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
    let mut stamp = modified();
    let (mut cfg, error) = match config::load() {
        Ok(c) => (c, None),
        Err(e) => (Config::default(), Some(e)),
    };
    if error.is_some() {
        stamp = None;
    } else if stamp.is_none() {
        // The first successful load may have created the default file.
        stamp = modified();
    }
    lang::set(&cfg.language);
    let mut event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    // 화면을 띄우지 않고 "불러오기 → 저장 → 종료"만 확인하는 자체 점검 모드.
    let selftest = std::env::var_os("WINSPLIT_EDIT_SELFTEST").is_some();
    // 저장된 테마와 지금 보이는 테마(설정 화면에서 저장 전에 미리 바꿨을 수 있다).
    let mut saved_theme = cfg.theme.clone();
    let mut theme = saved_theme.clone();
    let dark = is_dark(&theme);
    let bg = background(dark);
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
    let scale = monitor_scale(x, y, window.scale_factor());
    let wanted = LogicalSize::new(1500.0, 860.0).to_physical::<u32>(scale);
    let fit = update_min_size(&window, wanted, &work, scale);
    let inner = window.inner_size();
    if fit.inner != (inner.width, inner.height) {
        window.set_inner_size(PhysicalSize::new(fit.inner.0, fit.inner.1));
    }
    window.set_outer_position(PhysicalPosition::new(fit.pos.0, fit.pos.1));
    let apps = if selftest { json!([]) } else { running_apps() };
    let intro = !selftest && !intro_mark().exists();
    // 아이콘은 화면을 띄운 뒤 다른 스레드에서 만들어 onIcons로 보낸다(시작을 늦추지 않게).
    let icon_paths: Vec<String> = app_paths(&apps)
        .into_iter()
        .chain(zone_paths(&cfg))
        .collect();
    let init = json!({
        "config": cfg, "apps": apps, "monitors": monitor_list, "current": current,
        "error": error, "selftest": selftest, "icons": {},
        // 트레이가 지금 쓰는 템플릿(null이면 트레이가 꺼져 있음)과 첫 실행 안내를 보여 줄지.
        "active": if selftest { Value::Null } else { active_templates(&cfg, mons.len()) },
        "intro": intro,
        "version": env!("CARGO_PKG_VERSION"),
        // 템플릿을 이미 손본 사람(예전 버전에서 올라온 사람)에게는 첫 안내 대신 "바뀐 점"을 보여 준다.
        "upgrade": intro && serde_json::to_value(&cfg.templates).ok() != serde_json::to_value(&Config::default().templates).ok(),
        // 설정이 "auto"일 때 화면이 쓸 언어.
        "system_language": lang::CODES[lang::system()],
    });

    let mut bounds = web_bounds(&window, window.inner_size());
    let (webview, context, profile) = build_view(&window, &proxy, &init, dark, bounds, selftest)
        .unwrap_or_else(|e| fatal(&M::EditorViewFailed.with(&[&e])));
    let webview = Rc::new(webview);
    forward_focus(&window, &webview);
    drop(init);
    window.set_visible(!selftest);
    let mut loaded = false;
    let mut min_dirty = false;
    let mut icons = IconWorker::new(proxy.clone());
    // 앱 묶음 테스트가 도는 중인지. 도는 동안 다시 요청이 와도 무시한다(같은 앱이 여러 번 뜨지 않게).
    let mut testing = false;
    // 트레이에 전역 단축키를 잠시 풀어 달라고 한 상태인지.
    let mut paused = false;
    let mut pending_icons = (!selftest).then_some(icon_paths);
    // 화면에 마지막으로 알린 창 상태. 처음 읽은 뒤 한 번은 꼭 보낸다.
    let mut shown_state: Option<(bool, bool)> = None;
    let status = event_loop.run_return(|event, _, flow| {
        *flow = ControlFlow::Wait;
        let mut check_external = false;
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
            } => request_close(&webview, loaded, flow),
            Event::WindowEvent {
                event: WindowEvent::Resized(size),
                ..
            } => {
                if min_dirty && !window.is_maximized() && !window.is_minimized() {
                    min_dirty = false;
                    let mons = win::monitors();
                    let work = mons[win::monitor_of(&mons, window.hwnd())].work;
                    update_min_size(&window, size, &work, window.scale_factor());
                }
                place_webview(&window, &webview, size, &mut bounds);
                let now = (window.is_maximized(), window.is_focused());
                report_state(&webview, &mut shown_state, now, false);
            }
            Event::WindowEvent {
                event: WindowEvent::ScaleFactorChanged { scale_factor, .. },
                ..
            } => {
                // Tao's minimum-size setter resizes the window and can restore it.
                // Only measure the frame and apply constraints in the normal state.
                if window.is_maximized() || window.is_minimized() {
                    min_dirty = true;
                    return;
                }
                min_dirty = false;
                let mons = win::monitors();
                let work = mons[win::monitor_of(&mons, window.hwnd())].work;
                let size = window.inner_size();
                let fit = update_min_size(&window, size, &work, scale_factor);
                if size.width > fit.inner.0 || size.height > fit.inner.1 {
                    window.set_inner_size(PhysicalSize::new(fit.inner.0, fit.inner.1));
                }
                place_webview(&window, &webview, window.inner_size(), &mut bounds);
            }
            Event::WindowEvent {
                event: WindowEvent::Moved(_),
                ..
            } => {
                // A child webview does not install Wry's parent subclass.
                let _ = unsafe { webview.controller().NotifyParentWindowPositionChanged() };
            }
            Event::WindowEvent {
                event: WindowEvent::ThemeChanged(actual),
                ..
            } => {
                paint_background(&window, &webview, actual == Theme::Dark);
            }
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
                check_external = focused;
            }
            Event::UserEvent(Ev::Loaded(ready)) => {
                loaded = ready;
                if !ready {
                    shown_state = None;
                    return;
                }
                check_external = true;
                // 화면이 새로 읽힐 때마다(처음 포함) 창 상태를 다시 알린다. 아이콘은 처음 한 번만 모아 보낸다.
                shown_state = None;
                report_state(
                    &webview,
                    &mut shown_state,
                    (window.is_maximized(), window.is_focused()),
                    true,
                );
                if let Some(paths) = pending_icons.take() {
                    icons.request(paths);
                }
            }
            Event::UserEvent(Ev::Icons(map)) => call(&webview, "onIcons", Value::Object(map)),
            Event::UserEvent(Ev::TestDone(result, request)) => {
                testing = false;
                match result {
                    Ok(report) => {
                        let misses: Vec<Value> = report
                            .missed
                            .iter()
                            .map(|(zone, why)| json!({ "zone": zone, "why": why.code() }))
                            .collect();
                        reply(
                            &webview,
                            "onTestDone",
                            json!([report.placed, report.missed.len(), Value::Null, misses]),
                            request,
                        )
                    }
                    Err(e) => reply(&webview, "onTestDone", json!([0, 0, e]), request),
                }
            }
            Event::UserEvent(Ev::Ipc(text)) => {
                let Ok(msg) = serde_json::from_str::<Value>(&text) else {
                    return;
                };
                let request = msg["request"].as_u64();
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
                        "close" => request_close(&webview, loaded, flow),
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
                        let mut value = msg["config"].clone();
                        if let Some(gap) = value.get_mut("gap") {
                            *gap = json!(ipc_gap(gap));
                        }
                        let saved = serde_json::from_value::<Config>(value)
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
                                cfg = saved;
                                if ask_tray(tray_handle(), crate::WM_CONFIG_SAVED, 0).is_some() {
                                    call(
                                        &webview,
                                        "onActive",
                                        active_templates(&cfg, win::monitors().len()),
                                    );
                                }
                                icons.request(zone_paths(&cfg));
                                call(&webview, "onSaved", Value::Null);
                            }
                            Err(e) if selftest => {
                                crate::log_error(&e);
                                *flow = ControlFlow::ExitWithCode(1);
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
                    "active" if !selftest => call(
                        &webview,
                        "onActive",
                        active_templates(&cfg, win::monitors().len()),
                    ),
                    "activate" if !selftest => {
                        activate(msg["name"].as_str().unwrap_or(""), &cfg);
                        call(
                            &webview,
                            "onActive",
                            active_templates(&cfg, win::monitors().len()),
                        );
                    }
                    "introSeen" if !selftest => {
                        let mark = intro_mark();
                        if let Some(dir) = mark.parent() {
                            let _ = std::fs::create_dir_all(dir);
                        }
                        let _ = std::fs::write(mark, b"");
                    }
                    "apps" => {
                        let apps = running_apps();
                        icons.request(app_paths(&apps));
                        call(&webview, "onApps", apps);
                    }
                    "browse" => {
                        let picked = browse(window.hwnd());
                        icons.request(picked.iter().cloned().collect());
                        call(&webview, "onBrowse", json!(picked));
                    }
                    // 지금 각 영역에 놓여 있는 창의 프로그램을 알려 준다(트레이의 "현재 배치를 템플릿에 저장"과 같은 규칙).
                    // 화면이 받은 목록으로 영역의 앱을 채우고, 저장은 사용자가 한다.
                    "fill" => {
                        let Ok(tpl) = serde_json::from_value::<Template>(msg["template"].clone())
                        else {
                            return reply(&webview, "onFill", Value::Null, request);
                        };
                        let gap = ipc_gap(&msg["gap"]);
                        let mons = win::monitors();
                        let (x, y) = win::cursor();
                        let here = win::monitor_at(&mons, x, y);
                        let Some(work) = mons
                            .get(win::target_monitor(&tpl, here, mons.len()))
                            .map(|m| m.work)
                        else {
                            return reply(&webview, "onFill", Value::Null, request);
                        };
                        let me = std::env::current_exe()
                            .ok()
                            .map(|p| p.to_string_lossy().to_lowercase());
                        let mut used = Vec::new();
                        let mut found = Vec::new();
                        let mut paths = Vec::new();
                        let windows = win::app_windows();
                        for (i, rect) in win::zone_rects(&work, &tpl.zones, gap).iter().enumerate()
                        {
                            while let Some(h) = win::window_in_snapshot(&windows, rect, &used) {
                                used.push(h);
                                let Some(path) = win::capture_path(h, me.as_deref()) else {
                                    continue;
                                };
                                let group = win::is_icon_dock(h).then(|| win::title(h));
                                paths.push(path.clone());
                                found.push(json!({ "zone": i, "path": path, "title": group }));
                                break;
                            }
                        }
                        icons.request(paths);
                        reply(&webview, "onFill", json!(found), request);
                    }
                    "test" if testing => reply(
                        &webview,
                        "onTestDone",
                        json!([0, 0, M::BundleBusy.text()]),
                        request,
                    ),
                    "test" => {
                        let tpl = match serde_json::from_value::<Template>(msg["template"].clone())
                        {
                            Ok(t) => t,
                            // 화면이 "실행 중" 표시를 풀 수 있도록 실패도 끝났다고 알린다.
                            // 설정 파일과는 상관없으므로 오류 원문만 넘긴다(앞말은 화면의 testErr가 붙인다).
                            Err(e) => {
                                return reply(
                                    &webview,
                                    "onTestDone",
                                    json!([0, 0, e.to_string()]),
                                    request,
                                )
                            }
                        };
                        testing = true;
                        let gap = ipc_gap(&msg["gap"]);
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
                            return reply(
                                &webview,
                                "onTestDone",
                                json!([0, 0, "no monitor"]),
                                request,
                            );
                        };
                        std::thread::spawn(move || {
                            // bundle::run은 새로 띄운 창이 자리 잡을 때까지(1.5초 재배치 포함) 기다렸다 돌아오므로
                            // 트레이의 앱 묶음 실행처럼 바로 알린다. 패닉이 나도 끝났다고 알린다.
                            let result = run_test(|| bundle::run_report(&tpl, gap, &work));
                            let _ = done.send_event(Ev::TestDone(result, request));
                        });
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if loaded && check_external && !selftest {
            let now = modified();
            if now != stamp {
                if let Ok(updated) = config::load() {
                    lang::set(&updated.language);
                    window.set_title(M::EditorTitle.text());
                    if updated.theme != saved_theme {
                        saved_theme = updated.theme.clone();
                        theme = saved_theme.clone();
                        apply_theme(&window, &webview, &theme);
                    }
                    icons.request(zone_paths(&updated));
                    if evaluate(
                        &webview,
                        &format!("window.editor?.onExternalChange?.({})", json!(updated)),
                    ) {
                        cfg = updated;
                        stamp = now.or_else(modified);
                    }
                }
            }
        }
    });
    window.set_visible(false);
    drop(webview);
    drop(context);
    drop(profile);
    if status != 0 {
        std::process::exit(status);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::R;

    const FRAME: (u32, u32) = (16, 39);

    #[test]
    fn embedded_editor_round_trips_all_assets() {
        let source = include_str!("../ui/editor.html")
            .replace("/*__CSS__*/", include_str!("../ui/editor.css"))
            .replace(
                "/*__JS__*/",
                concat!(
                    include_str!("../ui/i18n.js"),
                    "\n",
                    include_str!("../ui/editor.js")
                ),
            );
        assert!(page().unwrap().as_bytes() == source.as_bytes());
    }

    #[test]
    fn ipc_accepts_only_the_embedded_document() {
        for uri in [
            "about:blank",
            "https://example.com/path",
            "about:blank?x",
            "file:///C:/test",
        ] {
            let request = wry::http::Request::builder().uri(uri).body(());
            assert_eq!(
                request.is_ok_and(|req| trusted_ipc(req.uri())),
                uri == "about:blank",
                "{uri}"
            );
        }
    }

    #[test]
    fn ipc_gap_handles_fractional_and_oversized_values() {
        assert_eq!(ipc_gap(&json!(1.5)), 2);
        assert_eq!(ipc_gap(&json!(-1.0)), 0);
        assert_eq!(ipc_gap(&json!(1e100)), 64);
        assert_eq!(ipc_gap(&Value::Null), 8);
    }

    #[test]
    fn picker_requires_a_nonempty_terminated_path() {
        assert_eq!(decode_path(&[0]), None);
        assert_eq!(decode_path(&[65]), None);
        assert_eq!(decode_path(&[65, 0, 66]).as_deref(), Some("A"));
    }

    #[test]
    fn a_blocked_webview_path_is_detected_before_building() {
        let root = TempProfile::create().unwrap();
        let dir = root.0.join("webview");
        std::fs::write(&dir, b"occupied").unwrap();
        assert!(check_profile(&dir).is_err());
        assert_eq!(std::fs::read(&dir).unwrap(), b"occupied");
        check_profile(&root.0).unwrap();
        assert_eq!(std::fs::read_dir(&root.0).unwrap().count(), 1);
    }

    #[test]
    fn temporary_profiles_are_unique_and_removed() {
        let first = TempProfile::create().unwrap();
        let second = TempProfile::create().unwrap();
        let path = first.0.clone();
        assert_ne!(path, second.0);
        assert!(path.is_dir());
        drop(first);
        assert!(!path.exists());
        assert!(second.0.is_dir());
    }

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
