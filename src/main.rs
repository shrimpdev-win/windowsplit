//! WindowSplit: 템플릿 하나로 단축키 배치, 드래그 배치, 앱 묶음 실행을 모두 처리한다.
#![windows_subsystem = "windows"]

mod bundle;
mod config;
mod editor;
mod icon;
mod lang;
mod overlay;
mod tray_popup;
mod win;

use config::{Config, DragMode, Template, DRAG_ALT, DRAG_CTRL, DRAG_SHIFT};
use lang::M;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard};
use win::{hwnd, wide, H, R};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND,
    HANDLE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForMonitor, GetSystemMetricsForDpi, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = WM_APP + 1;
const WM_BUNDLE_DONE: u32 = WM_APP + 2;
const WM_EDITOR_CLOSED: u32 = WM_APP + 3;
/// 편집기(다른 프로세스)가 설정을 저장했을 때 보내는 메시지.
pub const WM_CONFIG_SAVED: u32 = WM_APP + 4;
/// 편집기가 단축키 입력을 받기 시작(wParam 1)하거나 끝냈을(0) 때 보내는 메시지.
pub const WM_HOTKEYS_PAUSE: u32 = WM_APP + 5;
/// 이미 실행 중일 때 다시 실행하면, 새 프로세스가 떠 있는 프로세스에 편집기를 열어 달라고 보내는 메시지.
pub const WM_OPEN_EDITOR: u32 = WM_APP + 6;
/// 편집기가 묻는다: wParam번(0부터) 모니터에 지금 쓰이는 템플릿은? 응답은 설정의 템플릿 번호 + 1(모르면 0).
pub const WM_QUERY_ACTIVE: u32 = WM_APP + 7;
/// 편집기가 wParam번(설정의 템플릿 번호) 템플릿을 켜 달라고 한다. 알아들으면 1을 돌려준다.
pub const WM_ACTIVATE_TEMPLATE: u32 = WM_APP + 8;
/// `WM_OPEN_EDITOR`를 알아들었다는 응답. 이 메시지를 모르는 예전 버전은 0을 돌려준다.
const OPEN_EDITOR_OK: isize = 0x5753;
pub const MAIN_CLASS: &str = "WinSplitMain";
static PAUSED: AtomicBool = AtomicBool::new(false);

const TIMER_DRAG: usize = 1;
const TIMER_FLASH: usize = 2;
const TIMER_TRAY_CLICK: usize = 3;
const TIMER_START: usize = 4;
const TIMER_TRAY_RETRY: usize = 5;

// 단축키 ID: 1~9는 영역 번호.
const HK_LAUNCH: i32 = 100;
const HK_NEXT: i32 = 101;
const HK_TEMPLATE: i32 = 200; // + 템플릿 번호: 전환
const HK_TEMPLATE_LAUNCH: i32 = 10_000; // + 템플릿 번호: 전환 후 앱 묶음 실행

const MOD_NOREPEAT: u32 = 0x4000;
const EVENT_SYSTEM_MOVESIZESTART: u32 = 0x000A;
const EVENT_SYSTEM_MOVESIZEEND: u32 = 0x000B;

struct State {
    cfg: Config,
    /// 사용자가 고른 템플릿: 모니터 번호(0부터) → 템플릿 번호. 고른 적 없는 모니터는 `template_on`이 기본값을 정한다.
    active: HashMap<usize, usize>,
    main: H,
    overlay: H,
    drag: Option<DragStart>,
    overlay_visible: bool,
    drag_mons: Vec<win::Monitor>,
    /// 드래그 중 보여주는 영역(모니터·템플릿이 바뀔 때만 다시 계산한다).
    drag_view: Option<DragView>,
    hotkeys: Vec<i32>,
    /// 마지막으로 본 모니터들의 장치 이름(`active`의 번호 순서). 번호가 바뀌면 `active`를 옮기는 데 쓴다.
    mon_ids: Vec<String>,
    /// 지금 연결되어 있지 않은 모니터에서 고른 템플릿: 장치 이름 → 템플릿 이름. 다시 연결되면 되살린다.
    parked: HashMap<String, String>,
    /// 관리자 권한 창이라 옮기지 못했다고 마지막으로 알린 창(같은 알림을 연달아 띄우지 않는다).
    denied: Option<H>,
    /// 설정 파일을 읽지 못해 기본값(또는 예전 설정)으로 도는 중. 지금 설정이 파일과 다를 수 있으므로
    /// 트레이에서 저장하기 전에 파일을 다시 읽어 본다(`change_config`). 제대로 읽으면 풀린다.
    unread: bool,
}

#[derive(Clone, Copy)]
struct DragStart {
    target: H,
    origin: R,
}

/// 드래그 중 오버레이에 그리는 내용.
struct DragView {
    mon: usize,
    tpl: usize,
    work: R,
    /// 간격을 둔 실제 배치 영역.
    rects: Vec<R>,
    /// 커서 판정용(간격 없는) 영역.
    hit: Vec<R>,
    labels: Vec<String>,
    /// 오버레이에 마지막으로 보낸 강조 영역. 아직 보내지 않았으면 None.
    shown: Option<Option<usize>>,
}

/// 템플릿을 `mon`번(0부터) 모니터에서 쓸 수 있는지. 지정한 모니터가 지금 연결되어 있지 않으면 어디서나 쓴다.
fn applies(t: &Template, mon: usize, count: usize) -> bool {
    match t.monitor {
        Some(n) if n >= 1 && n as usize <= count => n as usize == mon + 1,
        _ => true,
    }
}

impl State {
    fn new(cfg: Config, main: H, overlay: H) -> State {
        State {
            cfg,
            active: HashMap::new(),
            main,
            overlay,
            drag: None,
            overlay_visible: false,
            drag_mons: Vec::new(),
            drag_view: None,
            hotkeys: vec![],
            mon_ids: Vec::new(),
            parked: HashMap::new(),
            denied: None,
            unread: false,
        }
    }

    /// 모니터 목록(장치 이름)이 바뀌었으면 모니터별로 고른 템플릿을 같은 모니터의 새 번호로 옮긴다.
    /// 빠진 모니터의 선택은 따로 두었다가 그 모니터가 다시 연결되면 되살린다.
    fn sync_monitors(&mut self, ids: &[String]) {
        if self.mon_ids == ids {
            return;
        }
        let mut active = HashMap::new();
        for (mon, tpl) in &self.active {
            let Some(id) = self.mon_ids.get(*mon) else {
                continue;
            };
            match ids.iter().position(|x| x == id) {
                Some(now) => {
                    active.insert(now, *tpl);
                }
                None => {
                    if let Some(t) = self.cfg.templates.get(*tpl) {
                        self.parked.insert(id.clone(), t.name.clone());
                    }
                }
            }
        }
        for (now, id) in ids.iter().enumerate() {
            let parked = self.parked.remove(id);
            if active.contains_key(&now) {
                continue;
            }
            if let Some(name) = parked {
                if let Some(i) = self.cfg.templates.iter().position(|t| t.name == name) {
                    active.insert(now, i);
                }
            }
        }
        self.active = active;
        self.mon_ids = ids.to_vec();
    }

    /// 창을 옮기지 못한 결과를 기록하고, 관리자 권한 알림을 띄워야 하면 true.
    /// 같은 창에 대한 알림은 그 사이에 다른 배치가 성공하기 전까지 다시 띄우지 않는다.
    fn note_placement(&mut self, h: H, denied: bool) -> bool {
        if !denied {
            self.denied = None;
            return false;
        }
        self.denied.replace(h) != Some(h)
    }

    /// `mon`번 모니터에서 지금 쓰이는 템플릿 번호.
    /// 사용자가 고른 것 → 그 모니터로 지정된 템플릿 → 설정의 기본 템플릿 → 쓸 수 있는 첫 템플릿 순으로 정한다.
    fn template_on(&self, mon: usize, count: usize) -> usize {
        let ts = &self.cfg.templates;
        let ok = |i: &usize| *i < ts.len() && applies(&ts[*i], mon, count);
        // 다른 모니터로 지정된 템플릿(그 모니터가 지금 없어서 `applies`는 통과한 것)은 기본값으로 삼지 않는다.
        // 사용자가 직접 고르거나 달리 쓸 템플릿이 없을 때만 쓴다.
        let own = |i: &usize| ok(i) && !elsewhere(&ts[*i], mon);
        let chosen = self.active.get(&mon).copied().filter(|i| ok(i));
        chosen
            .or_else(|| {
                ts.iter()
                    .position(|t| t.monitor.is_some_and(|n| n as usize == mon + 1))
            })
            .or_else(|| {
                ts.iter()
                    .position(|t| t.name == self.cfg.active)
                    .filter(|i| own(i))
            })
            .or_else(|| (0..ts.len()).find(|i| own(i)))
            .or_else(|| (0..ts.len()).find(|i| ok(i)))
            .unwrap_or(0)
    }

    /// 켜질 때 실행할 앱 묶음 [(템플릿 번호, 모니터 번호)]와, 지정한 모니터가 아직 연결되지 않아 기다리는 템플릿 번호들.
    /// 모니터가 지정된 템플릿은 그 모니터에서만 실행한다 — 로그인 직후처럼 모니터가 덜 잡힌 때에 다른 모니터로 보내지 않는다.
    // Names survive reordering while the monitor list settles.
    fn startup_jobs(
        &self,
        count: usize,
        done: &HashSet<String>,
    ) -> (Vec<(usize, usize)>, Vec<usize>) {
        let ts = &self.cfg.templates;
        let has_apps = |t: &Template| t.zones.iter().any(|z| z.app.is_some());
        let mut jobs: Vec<(usize, usize)> = Vec::new();
        for m in 0..count {
            let i = self.template_on(m, count);
            let fresh = !done.contains(&ts[i].name) && !jobs.iter().any(|(j, _)| *j == i);
            if fresh && has_apps(&ts[i]) && !elsewhere(&ts[i], m) {
                jobs.push((i, m));
            }
        }
        let waiting = (0..ts.len())
            .filter(|i| {
                !done.contains(&ts[*i].name)
                    && has_apps(&ts[*i])
                    && ts[*i].monitor.is_some_and(|n| n as usize > count)
            })
            .collect();
        (jobs, waiting)
    }
}

/// 템플릿이 `mon`번(0부터)이 아닌 다른 모니터로 지정되어 있는지.
fn elsewhere(t: &Template, mon: usize) -> bool {
    t.monitor.is_some_and(|n| n >= 1 && n as usize != mon + 1)
}

/// 켜질 때 앱 묶음 실행의 진행 상태. 모니터 구성이 자리 잡을 때까지 기다리는 동안만 있다.
struct Startup {
    /// 마지막으로 본 모니터 작업 영역들.
    layout: Vec<R>,
    /// `layout`이 그대로였던 연속 틱 수.
    stable: u32,
    ticks: u32,
    done: HashSet<String>,
}

static STARTUP: Mutex<Option<Startup>> = Mutex::new(None);

/// 앱 묶음이 실행되는 동안 true. 두 묶음이 동시에 돌면 두 번째 묶음은 첫 번째가 띄운 창이 아직 안 보여서
/// 같은 앱을 또 실행하므로, 한 번에 하나만 돌린다(단축키·트레이 메뉴·켜질 때 실행 모두).
static BUNDLE_BUSY: AtomicBool = AtomicBool::new(false);

/// 앱 묶음 실행 권리. 버려지면(작업 스레드가 끝나거나 패닉으로 풀리면) 다른 묶음을 실행할 수 있다.
struct BundleTurn;

impl BundleTurn {
    fn take() -> Option<BundleTurn> {
        BUNDLE_BUSY
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| BundleTurn)
    }
}

impl Drop for BundleTurn {
    fn drop(&mut self) {
        BUNDLE_BUSY.store(false, Ordering::SeqCst);
    }
}

const START_TICK_MS: u32 = 500;
/// 모니터 구성이 이만큼(2초) 그대로여야 자리 잡은 것으로 본다.
const START_STABLE_TICKS: u32 = 4;
/// 지정한 모니터가 늦게 켜지는 것을 기다리는 한도(2분).
const START_MAX_TICKS: u32 = 240;

static STATE: Mutex<Option<State>> = Mutex::new(None);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
/// 편집기 프로세스가 떠 있는 동안 true.
static EDITING: AtomicBool = AtomicBool::new(false);

/// 잠금을 얻는다. 다른 곳에서 잠금을 쥔 채 패닉이 났어도(중독) 계속 쓴다 — 창 메시지 처리기에서 패닉이 이어지면
/// 프로그램이 아무 말 없이 사라진다.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 상태에 잠깐 접근한다. 창 메시지가 재진입할 수 있으므로 잠금을 쥔 채 Win32 호출을 하지 않는다.
fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(lock(&STATE).as_mut().expect("state"))
}

// ───────────────────────── 오류 기록 ─────────────────────────

/// 오류 기록 파일: %LOCALAPPDATA%\WindowSplit\error.log
fn error_log_path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(
        std::path::PathBuf::from(base)
            .join("WindowSplit")
            .join("error.log"),
    )
}

/// 오류 기록 파일 한 줄. 시각은 UTC.
fn log_line(secs: u64, text: &str) -> String {
    let (y, mo, d, h, mi, s) = config::utc_parts(secs);
    let mode = if std::env::args().any(|a| a == "--edit") {
        "editor"
    } else {
        "tray"
    };
    let thread = std::thread::current().name().unwrap_or("?").to_string();
    let text = text.replace("\r\n", "\n").replace('\n', "\n    ");
    format!(
        "{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02} UTC  v{} {mode} [{thread}]  {text}\n",
        env!("CARGO_PKG_VERSION")
    )
}

/// 오류를 기록 파일 끝에 덧붙인다. 1MB를 넘으면 새로 시작한다. 기록하지 못해도 조용히 넘어간다.
fn log_error(text: &str) {
    use std::io::Write;
    let Some(p) = error_log_path() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > 1 << 20) {
        let _ = std::fs::remove_file(&p);
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&p)
    {
        let _ = f.write_all(log_line(secs, text).as_bytes());
    }
}

/// 창이 없는 프로그램이라 패닉이 나면 흔적이 남지 않는다. 내용과 위치를 오류 기록 파일에 남긴다.
fn install_panic_log() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log_error(&format!("panic: {info}"));
        default(info);
    }));
}

/// 창 메시지 처리 중 패닉이 나도 프로그램 전체가 끝나지 않게 막는다(내용은 패닉 훅이 기록한다).
/// `extern "system"` 함수 밖으로 패닉이 나가면 프로세스가 곧바로 종료된다.
fn guarded<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(fallback)
}

struct Instance(HANDLE);

impl Drop for Instance {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

fn main() {
    install_panic_log();
    lang::set("auto");
    if std::env::args().any(|a| a == "--edit") {
        editor::run();
        return;
    }
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let mutex_name = wide("Local\\WinSplit.SingleInstance");
        let instance = Instance(CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr()));
        let error = GetLastError();
        if error == ERROR_ALREADY_EXISTS || (instance.0.is_null() && error == ERROR_ACCESS_DENIED) {
            // 보통 설정 창을 열려고 다시 누른 것이다. 떠 있는 프로그램에 편집기를 열게 하고 조용히 끝낸다.
            if !ask_running_to_open_editor() {
                message_box(M::AlreadyRunning.text());
            }
            return;
        }

        if instance.0.is_null() {
            log_error(&format!("CreateMutexW failed ({error})"));
            return;
        }
        let (cfg, load_error) = match config::load() {
            Ok(c) => (c, None),
            Err(e) => (Config::default(), Some(e)),
        };
        lang::set(&cfg.language);
        repair_autostart();
        // 트레이 메뉴가 Windows 다크 모드를 따르도록 창·메뉴를 만들기 전에 켠다.
        win::allow_dark_menus();

        let inst = GetModuleHandleW(std::ptr::null());
        let class = wide(MAIN_CLASS);
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = inst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let main = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            inst,
            std::ptr::null(),
        ) as H;
        if main == 0 {
            log_error(&format!("CreateWindowExW failed ({})", GetLastError()));
            return;
        }
        // Allow only the payload-free request to raise the editor across integrity levels.
        ChangeWindowMessageFilterEx(
            hwnd(main),
            WM_OPEN_EDITOR,
            MSGFLT_ALLOW,
            std::ptr::null_mut(),
        );
        let overlay = overlay::create(inst);
        tray_popup::init(inst, tray_snapshot, handle_tray_action);

        let mut state = State::new(cfg, main, overlay);
        state.unread = load_error.is_some();
        *lock(&STATE) = Some(state);

        let msg_name = wide("TaskbarCreated");
        TASKBAR_CREATED.store(RegisterWindowMessageW(msg_name.as_ptr()), Ordering::Relaxed);
        if !tray(NIM_ADD, None) {
            // 로그인 직후 자동 실행되면 알림 영역이 아직 준비되지 않아 추가가 실패할 수 있다. 될 때까지 다시 해 본다.
            SetTimer(main as HWND, TIMER_TRAY_RETRY, TRAY_RETRY_MS, None);
        }

        let failed = register_hotkeys();
        let hook = SetWinEventHook(
            EVENT_SYSTEM_MOVESIZESTART,
            EVENT_SYSTEM_MOVESIZEEND,
            std::ptr::null_mut(),
            Some(on_win_event),
            0,
            0,
            0x0002, // WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS
        );

        match load_error {
            Some(e) => notify(&M::UsingDefaults.with(&[&e])),
            None if !failed.is_empty() => notify(&hotkey_error(&failed)),
            None => notify(M::Running.text()),
        }
        if with(|s| s.cfg.launch_on_start) {
            // 로그인 직후에는 모니터가 아직 다 잡히지 않았을 수 있다. 구성이 자리 잡은 뒤에 실행한다.
            *lock(&STARTUP) = Some(Startup {
                layout: Vec::new(),
                stable: 0,
                ticks: 0,
                done: HashSet::new(),
            });
            SetTimer(main as HWND, TIMER_START, START_TICK_MS, None);
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if !hook.is_null() {
            UnhookWinEvent(hook);
        }
        tray_popup::destroy();
        if IsWindow(hwnd(main)) != 0 {
            DestroyWindow(hwnd(main));
        }
        if overlay != 0 {
            overlay::hide(overlay);
            DestroyWindow(hwnd(overlay));
        }
        let icon = std::mem::take(&mut *lock(&TRAY_ICON)).1;
        if icon != 0 {
            DestroyIcon(icon as HICON);
        }
        lock(&STATE).take();
    }
}

fn message_box(text: &str) {
    let (t, c) = (wide(text), wide(M::AppName.text()));
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            t.as_ptr(),
            c.as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        )
    };
}

/// 이미 떠 있는 WindowSplit에 편집기를 열어 달라고 한다. 그 프로세스가 요청을 알아들었으면 true.
fn ask_running_to_open_editor() -> bool {
    let class = wide(MAIN_CLASS);
    unsafe {
        let running = FindWindowW(class.as_ptr(), std::ptr::null());
        if running.is_null() {
            return false;
        }
        // 방금 사용자가 실행한 이 프로세스에는 창을 앞으로 가져올 권한이 있다. 편집기 창이 앞에 뜨도록 넘겨준다.
        AllowSetForegroundWindow(ASFW_ANY);
        let mut answer = 0usize;
        let sent = SendMessageTimeoutW(
            running,
            WM_OPEN_EDITOR,
            0,
            0,
            SMTO_ABORTIFHUNG,
            5000,
            &mut answer,
        );
        sent != 0 && answer as isize == OPEN_EDITOR_OK
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    guarded(0, || handle_message(h, msg, wp, lp))
}

unsafe fn handle_message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // CreateWindowExW dispatches messages before STATE can be installed.
    let drag = {
        let guard = lock(&STATE);
        let Some(s) = guard.as_ref() else {
            drop(guard);
            return DefWindowProcW(h, msg, wp, lp);
        };
        if msg == WM_TIMER && wp == TIMER_DRAG {
            s.drag
                .map(|d| (d, DragMode::parse(&s.cfg.drag_modifier), s.overlay_visible))
        } else {
            None
        }
    };
    match msg {
        WM_HOTKEY => on_hotkey(wp as i32),
        WM_TIMER if wp == TIMER_DRAG => {
            if let Some((drag, key, visible)) = drag {
                on_drag_tick(drag, key, visible);
            }
        }
        WM_TIMER if wp == TIMER_START => on_start_tick(),
        WM_TIMER if wp == TIMER_TRAY_RETRY => {
            static TRIES: AtomicU32 = AtomicU32::new(0);
            if tray(NIM_ADD, None) || TRIES.fetch_add(1, Ordering::Relaxed) >= TRAY_RETRY_MAX {
                KillTimer(h, TIMER_TRAY_RETRY);
            }
        }
        WM_OPEN_EDITOR => {
            open_editor();
            return OPEN_EDITOR_OK;
        }
        WM_QUERY_ACTIVE => {
            let count = monitors().len();
            return if wp < count {
                with(|s| s.template_on(wp, count)) as isize + 1
            } else {
                0
            };
        }
        WM_ACTIVATE_TEMPLATE => {
            if wp >= with(|s| s.cfg.templates.len()) {
                return 0;
            }
            activate_on(wp, None);
            return 1;
        }
        // 모니터를 꽂거나 뽑으면 모니터별 템플릿이 달라지므로 트레이 설명을 맞춘다.
        WM_DISPLAYCHANGE => {
            refresh_drag_monitors();
            tray(NIM_MODIFY, None);
            tray_popup::refresh_if_open();
        }
        // 배율이 바뀌면 트레이 아이콘을 그 크기에 맞는 것으로 다시 불러온다.
        WM_DPICHANGED | WM_SETTINGCHANGE => {
            if msg == WM_DPICHANGED || wp == SPI_SETWORKAREA as usize {
                refresh_drag_monitors();
            }
            if msg == WM_SETTINGCHANGE && lp != 0 && wp == 0 {
                // WM_SETTINGCHANGE supplies a NUL-terminated section name. Stop on the first mismatch.
                let section = lp as *const u16;
                if "ImmersiveColorSet"
                    .encode_utf16()
                    .chain([0])
                    .enumerate()
                    .all(|(i, ch)| *section.add(i) == ch)
                {
                    win::allow_dark_menus();
                    tray_popup::refresh_if_open();
                }
            }
            if tray_icon_size() != lock(&TRAY_ICON).0 {
                tray(NIM_MODIFY, None);
            }
            if msg == WM_SETTINGCHANGE {
                return DefWindowProcW(h, msg, wp, lp);
            }
        }
        WM_TIMER if wp == TIMER_FLASH => {
            KillTimer(h, TIMER_FLASH);
            if let Some(overlay) = with(|s| {
                (s.drag.is_none() && std::mem::take(&mut s.overlay_visible)).then_some(s.overlay)
            }) {
                overlay::hide(overlay);
            }
        }
        WM_TRAY => {
            // 오른쪽 클릭: 모던 팝오버. 왼쪽 더블클릭: 편집기. 왼쪽 한 번 클릭: 더블클릭이 아닌 게 확인되면 모던 팝오버.
            static AFTER_DOUBLE: AtomicBool = AtomicBool::new(false);
            match lp as u32 & 0xFFFF {
                WM_RBUTTONUP => {
                    KillTimer(h, TIMER_TRAY_CLICK);
                    let pos = win::cursor();
                    *lock(&TRAY_CLICK_POS) = pos;
                    show_menu(pos);
                }
                WM_LBUTTONDBLCLK => {
                    KillTimer(h, TIMER_TRAY_CLICK);
                    AFTER_DOUBLE.store(true, Ordering::SeqCst);
                    tray_popup::hide();
                    open_editor();
                }
                // 더블클릭의 두 번째 "뗌"은 무시한다.
                WM_LBUTTONUP if !AFTER_DOUBLE.swap(false, Ordering::SeqCst) => {
                    *lock(&TRAY_CLICK_POS) = win::cursor();
                    let wait =
                        windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime();
                    SetTimer(h, TIMER_TRAY_CLICK, wait, None);
                }
                _ => {}
            }
        }
        WM_TIMER if wp == TIMER_TRAY_CLICK => {
            KillTimer(h, TIMER_TRAY_CLICK);
            let pos = *lock(&TRAY_CLICK_POS);
            show_menu(pos);
        }
        WM_BUNDLE_DONE if lp != 0 => {
            notify(&M::BundleResult.with(&[&wp.to_string(), &lp.to_string()]));
        }
        WM_EDITOR_CLOSED => reload(true),
        // 편집기에서 저장: 템플릿과 단축키를 바로 반영한다(편집기는 열린 채로).
        WM_CONFIG_SAVED => match config::load() {
            Ok(cfg) => {
                adopt_config(cfg);
                tray_popup::refresh_if_open();
            }
            Err(e) => {
                with(|s| s.unread = true);
                notify(&M::KeepingOld.with(&[&e]));
            }
        },
        // 편집기의 단축키 입력 칸에 포커스가 있는 동안만 전역 단축키를 잠시 푼다(누른 키가 입력 칸까지 가도록).
        WM_HOTKEYS_PAUSE => {
            PAUSED.store(wp != 0, Ordering::SeqCst);
            if wp != 0 {
                unregister_hotkeys(h);
            } else {
                register_hotkeys();
            }
        }
        WM_DESTROY => {
            tray_popup::destroy();
            unregister_hotkeys(h);
            tray(NIM_DELETE, None);
            PostQuitMessage(0);
        }
        _ if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            tray(NIM_ADD, None);
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}

// ───────────────────────── 트레이 ─────────────────────────

fn copy_into(dst: &mut [u16], s: &str) {
    if dst.is_empty() {
        return;
    }
    let mut n = 0;
    for ch in s.encode_utf16().take(dst.len() - 1) {
        dst[n] = ch;
        n += 1;
    }
    if n > 0 && (0xD800..=0xDBFF).contains(&dst[n - 1]) {
        n -= 1;
    }
    dst[n] = 0;
}

/// 알림 영역 아이콘 추가를 다시 해 보는 간격과 횟수(약 2분).
const TRAY_RETRY_MS: u32 = 3000;
const TRAY_RETRY_MAX: u32 = 40;

/// 지금 트레이에 쓰는 아이콘: (크기 px, 핸들). 직접 불러온 것이라 바꿀 때 지워야 한다. 아직 없으면 (0, 0).
static TRAY_ICON: Mutex<(i32, isize)> = Mutex::new((0, 0));

/// 트레이 아이콘에 알맞은 크기(px): 알림 영역이 있는 주 모니터의 배율에서의 작은 아이콘 크기.
fn tray_icon_size() -> i32 {
    unsafe {
        let primary = MonitorFromPoint(
            windows_sys::Win32::Foundation::POINT { x: 0, y: 0 },
            MONITOR_DEFAULTTOPRIMARY,
        );
        let (mut dpi, mut unused) = (0u32, 0u32);
        if GetDpiForMonitor(primary, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused) != 0 || dpi == 0 {
            dpi = 96;
        }
        GetSystemMetricsForDpi(SM_CXSMICON, dpi)
    }
}

/// 지금 배율에 맞는 크기로 불러온 트레이 아이콘. 크기가 바뀌었으면 새로 불러오고, 지워야 할 이전 아이콘도 돌려준다.
/// (`LoadIconW`는 32px 아이콘 하나를 줄여 써서 흐리다. icon.ico에는 16~256px가 모두 들어 있다.)
fn tray_icon() -> (HICON, Option<HICON>) {
    let size = tray_icon_size();
    let mut cur = lock(&TRAY_ICON);
    if cur.0 == size && cur.1 != 0 {
        return (cur.1 as HICON, None);
    }
    // build.rs가 넣은 아이콘(리소스 ID 1).
    let icon = unsafe {
        LoadImageW(
            GetModuleHandleW(std::ptr::null()),
            1 as _,
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        )
    };
    if icon.is_null() {
        // 공유 아이콘이므로 지우지 않는다. 다음에 다시 불러와 본다.
        return (
            unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) },
            None,
        );
    }
    let old = std::mem::replace(&mut *cur, (size, icon as isize)).1;
    (icon as HICON, (old != 0).then_some(old as HICON))
}

/// 트레이 아이콘을 추가/갱신/삭제한다. `info`가 있으면 풍선 알림을 띄운다. 알림 영역이 받아들였으면 true.
fn tray(action: u32, info: Option<&str>) -> bool {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd(with(|s| s.main));
    nid.uID = 1;
    if action == NIM_DELETE {
        return unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) != 0 };
    }
    let count = monitors().len();
    let name = with(|s| {
        let names: Vec<&str> = (0..count)
            .map(|m| s.cfg.templates[s.template_on(m, count)].name.as_str())
            .collect();
        match names.as_slice() {
            [only] => only.to_string(),
            many => many
                .iter()
                .enumerate()
                .map(|(i, n)| format!("{}: {n}", i + 1))
                .collect::<Vec<_>>()
                .join(" / "),
        }
    });
    unsafe {
        let (icon, old) = tray_icon();
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = icon;
        copy_into(&mut nid.szTip, &format!("{} - {name}", M::AppName.text()));
        if let Some(text) = info {
            nid.uFlags |= NIF_INFO;
            copy_into(&mut nid.szInfoTitle, M::AppName.text());
            copy_into(&mut nid.szInfo, text);
        }
        let mut ok = Shell_NotifyIconW(action, &nid) != 0;
        // 아이콘이 아직 없으면(처음 추가가 실패한 경우) 고치는 대신 추가한다.
        if !ok && action == NIM_MODIFY {
            ok = Shell_NotifyIconW(NIM_ADD, &nid) != 0;
        }
        // 알림 영역은 아이콘을 복사해 가므로 이전 것은 지워도 된다.
        if let Some(old) = old {
            DestroyIcon(old);
        }
        ok
    }
}

fn notify(text: &str) {
    tray(NIM_MODIFY, Some(text));
}

static TRAY_CLICK_POS: Mutex<(i32, i32)> = Mutex::new((0, 0));

fn show_menu(anchor: (i32, i32)) {
    tray_popup::toggle(anchor);
}

fn tray_snapshot() -> tray_popup::Snapshot {
    let count = monitors().len();
    let (mon_items, launch_on_start, drag_mode, chosen_language, dark) = with(|s| {
        let mon_items = (0..count)
            .map(|m| {
                let templates = s
                    .cfg
                    .templates
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| applies(t, m, count))
                    .map(|(i, t)| (i, t.name.clone()))
                    .collect();
                tray_popup::MonitorItem {
                    active: s.template_on(m, count),
                    templates,
                }
            })
            .collect();
        let dark = match s.cfg.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => !win::apps_use_light_theme(),
        };
        (
            mon_items,
            s.cfg.launch_on_start,
            DragMode::parse(&s.cfg.drag_modifier),
            lang::CODES.iter().position(|c| *c == s.cfg.language),
            dark,
        )
    });
    tray_popup::Snapshot {
        monitors: mon_items,
        autostart: autostart_enabled(),
        launch_on_start,
        drag_mode,
        chosen_language,
        active_language: lang::current(),
        dark,
        version: env!("CARGO_PKG_VERSION"),
    }
}

fn handle_tray_action(action: tray_popup::Action) {
    match action {
        tray_popup::Action::ToggleMonitor(_) => {}
        tray_popup::Action::EditTemplates => open_editor(),
        tray_popup::Action::ToggleAutostart => {
            if !set_autostart(!autostart_enabled()) {
                notify(M::AutostartFailed.text());
            }
        }
        tray_popup::Action::ToggleLaunchOnStart => {
            report(change_config(|c| c.launch_on_start = !c.launch_on_start));
        }
        tray_popup::Action::SetDragMode(mode) => {
            let value = mode.as_config();
            report(change_config(|c| c.drag_modifier = value));
        }
        tray_popup::Action::SetLanguage(code) => set_language(code),
        tray_popup::Action::Exit => {
            let main = with(|s| s.main);
            unsafe { DestroyWindow(hwnd(main)) };
        }
        tray_popup::Action::Capture(m) => capture_layout(m),
        tray_popup::Action::Launch(m) => {
            let count = monitors().len();
            if m < count {
                launch_on(with(|s| s.template_on(m, count)), Some(m));
            }
        }
        tray_popup::Action::Activate(m, name) => {
            let count = monitors().len();
            if m < count {
                let index = with(|s| {
                    s.cfg
                        .templates
                        .iter()
                        .position(|t| t.name == name && applies(t, m, count))
                });
                if let Some(i) = index {
                    activate_on(i, Some(m));
                }
            }
        }
    }
}

// ───────────────────────── Windows 시작 시 자동 실행 ─────────────────────────
// 설치 프로그램이 쓰는 것과 같은 레지스트리 값(HKCU ...\Run\WindowSplit)을 쓴다.

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "WindowSplit";

fn autostart_enabled() -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let (key, value) = (wide(RUN_KEY), wide(RUN_VALUE));
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ) == 0
    }
}

/// 자동 실행을 켜거나 끈다. 켤 때는 지금 실행 중인 이 파일의 경로를 등록한다. 성공하면 true.
fn set_autostart(on: bool) -> bool {
    use windows_sys::Win32::System::Registry::{
        RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
    };
    let (key, value) = (wide(RUN_KEY), wide(RUN_VALUE));
    unsafe {
        if !on {
            return matches!(
                RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr()),
                0 | ERROR_FILE_NOT_FOUND
            );
        }
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let data = wide(&format!("\"{}\"", exe.display()));
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            REG_SZ,
            data.as_ptr() as *const _,
            (data.len() * 2) as u32,
        ) == 0
    }
}

/// 자동 실행에 등록된 명령(REG_SZ). 없거나 읽지 못하면 None.
fn autostart_value() -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let (key, value) = (wide(RUN_KEY), wide(RUN_VALUE));
    let mut buf = vec![0u16; 2048];
    let mut bytes = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut _,
            &mut bytes,
        )
    };
    if r != 0 {
        return None;
    }
    let len = (bytes as usize / 2).min(buf.len());
    let text = &buf[..len];
    Some(String::from_utf16_lossy(
        &text[..text.iter().position(|&c| c == 0).unwrap_or(len)],
    ))
}

/// 자동 실행 명령에서 실행 파일 경로만 꺼낸다(따옴표와 인수를 뺀다).
fn run_target(command: &str) -> &str {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        return rest.split('"').next().unwrap_or("").trim();
    }
    // 따옴표가 없으면 공백이 든 경로일 수 있으므로 ".exe"까지를 경로로 본다.
    match command.to_ascii_lowercase().find(".exe") {
        Some(i) => &command[..i + 4],
        None => command,
    }
}

/// 자동 실행에 등록된 파일이 더 이상 없어서 지금 실행 파일로 다시 등록해야 하는지.
/// 자동 실행이 꺼져 있거나 등록된 파일이 있으면(개발용 빌드를 돌릴 때 등) 건드리지 않는다.
fn autostart_needs_repair(command: Option<&str>, exists: impl Fn(&str) -> bool) -> bool {
    let Some(command) = command else { return false };
    let target = run_target(command);
    !target.is_empty() && !exists(target)
}

/// 실행 파일 이름이 바뀐 새 버전으로 옮겨 오면(winsplit.exe → WindowSplit.exe) 자동 실행 값이 없는 파일을 가리킨다.
/// 그럴 때만 지금 실행 중인 파일로 다시 등록한다.
fn repair_autostart() {
    let command = autostart_value();
    let exists = |p: &str| std::path::Path::new(&bundle::expand_env_string(p)).is_file();
    if autostart_needs_repair(command.as_deref(), exists) {
        set_autostart(true);
    }
}

/// 표시 언어를 바꿔 저장한다. 트레이의 문구는 바로 바뀌고, 열려 있는 편집기는 창으로 돌아올 때 따라 바뀐다.
fn set_language(code: &str) {
    let saved = change_config(|c| c.language = code.to_string());
    if !matches!(saved, Saved::Failed(_)) {
        lang::set(code);
        tray(NIM_MODIFY, None);
    }
    report(saved);
}

/// 트레이에서 설정을 바꿔 저장한 결과.
enum Saved {
    Yes,
    /// 설정 파일을 읽을 수 없어 덮어쓰지 않았다. 바꾼 값은 지금 실행에만 쓴다. 값은 읽기 오류 문구.
    OnlyNow(String),
    /// 쓰지 못했다. 바꾼 값은 되돌렸다. 값은 오류 문구.
    Failed(String),
}

/// 저장하지 못했으면 알린다.
fn report(saved: Saved) {
    match saved {
        Saved::Yes => {}
        Saved::OnlyNow(e) => notify(&M::NotSavedUnread.with(&[&e])),
        Saved::Failed(e) => notify(&e),
    }
}

/// 설정 파일을 읽지 못한 채(기본값이나 예전 설정으로) 돌고 있으면, 저장하기 전에 파일을 다시 읽어 본다.
/// 이제 읽히면 그 설정을 먼저 적용한다(편집기 저장 알림을 받았을 때와 같다).
/// 여전히 읽을 수 없어 덮어쓰면 안 되면 그 오류 문구를 돌려준다.
fn sync_before_save() -> Result<(), String> {
    if !with(|s| s.unread) {
        return Ok(());
    }
    match config::reread() {
        config::Reread::Loaded(cfg) => {
            adopt_config(cfg);
            Ok(())
        }
        // 형식 오류인 원본을 보관해 두었거나 파일이 없다: 지금 설정으로 덮어써도 잃는 것이 없다.
        config::Reread::Overwritable => Ok(()),
        config::Reread::Unreadable(e) => Err(e),
    }
}

/// 트레이에서 설정 일부를 바꿔 저장한다(언어, 켜질 때 앱 묶음 실행, 드래그 배치 키, 지금 배치 저장).
/// 설정 파일을 읽지 못한 채 돌던 중이면 먼저 다시 읽어, 그 위에 바꾼 것만 얹어 저장한다.
/// 그래도 읽을 수 없으면 파일을 덮어쓰지 않는다(그 안의 사용자 설정을 기본값으로 지우지 않도록).
fn change_config(change: impl FnOnce(&mut Config)) -> Saved {
    save_change(sync_before_save(), change)
}

/// `change_config`의 뒷부분: `synced`는 방금 한 `sync_before_save`의 결과.
fn save_change(synced: Result<(), String>, change: impl FnOnce(&mut Config)) -> Saved {
    let (before, cfg) = with(|s| {
        let before = s.cfg.clone();
        change(&mut s.cfg);
        (before, s.cfg.clone())
    });
    if let Err(e) = synced {
        cancel_disabled_startup();
        return Saved::OnlyNow(e);
    }
    match config::save(&cfg) {
        Ok(()) => {
            // 이제 파일과 지금 설정이 같다.
            with(|s| s.unread = false);
            cancel_disabled_startup();
            Saved::Yes
        }
        Err(e) => {
            with(|s| s.cfg = before);
            Saved::Failed(e)
        }
    }
}

/// 새로 읽은 설정을 적용하고 단축키·트레이 메뉴를 맞춘다.
fn adopt_config(cfg: Config) {
    apply_config(cfg);
    if !PAUSED.load(Ordering::SeqCst) {
        let failed = register_hotkeys();
        if !failed.is_empty() {
            notify(&hotkey_error(&failed));
        }
    }
    tray(NIM_MODIFY, None);
}

/// 새 설정으로 바꾼다. 모니터별로 고른 템플릿은 이름으로 다시 찾아 유지한다.
fn apply_config(cfg: Config) {
    lang::set(&cfg.language);
    with(|s| {
        let chosen: Vec<(usize, usize)> = s
            .active
            .iter()
            .filter_map(|(mon, i)| {
                let name = &s.cfg.templates.get(*i)?.name;
                Some((*mon, cfg.templates.iter().position(|t| &t.name == name)?))
            })
            .collect();
        s.active = chosen.into_iter().collect();
        s.cfg = cfg;
        s.unread = false;
        // 드래그 중이면 바뀐 템플릿으로 다시 그린다.
        s.drag_view = None;
    });
    cancel_disabled_startup();
}

fn cancel_disabled_startup() {
    if let Some(main) = with(|s| (!s.cfg.launch_on_start).then_some(s.main)) {
        lock(&STARTUP).take();
        unsafe { KillTimer(hwnd(main), TIMER_START) };
    }
}

/// 설정을 다시 읽고 단축키를 다시 등록한다. `quiet`이면 문제가 있을 때만 알린다.
fn reload(quiet: bool) {
    if EDITING.load(Ordering::SeqCst) {
        notify(M::EditorOpen.text());
        return;
    }
    match config::load() {
        Ok(cfg) => {
            apply_config(cfg);
            let failed = register_hotkeys();
            tray(NIM_MODIFY, None);
            if !failed.is_empty() {
                notify(&hotkey_error(&failed));
            } else if !quiet {
                notify(M::Reloaded.text());
            }
        }
        Err(e) => {
            with(|s| s.unread = true);
            register_hotkeys();
            notify(&M::KeepingOld.with(&[&e]));
        }
    }
}

// ───────────────────────── 단축키 ─────────────────────────

fn hotkey_error(failed: &[String]) -> String {
    M::HotkeysFailed.with(&[&failed.join(", ")])
}

/// 설정에 따라 전역 단축키를 다시 등록하고, 실패한 단축키 문자열을 돌려준다.
fn register_hotkeys() -> Vec<String> {
    let mut failed = Vec::new();
    let (main, old, wanted) = with(|s| {
        let hk = &s.cfg.hotkeys;
        let mut wanted: Vec<(i32, String)> = Vec::new();
        if hk.zone.contains("{n}") {
            wanted.extend((1..=9).map(|n| (n, hk.zone.replace("{n}", &n.to_string()))));
        } else if !hk.zone.trim().is_empty() {
            failed.push(hk.zone.clone());
        }
        wanted.push((HK_LAUNCH, hk.launch.clone()));
        wanted.push((HK_NEXT, hk.next.clone()));
        for (i, t) in s.cfg.templates.iter().enumerate() {
            if let Some(k) = &t.hotkey {
                wanted.push((HK_TEMPLATE + i as i32, k.clone()));
            }
            if let Some(k) = &t.launch_hotkey {
                wanted.push((HK_TEMPLATE_LAUNCH + i as i32, k.clone()));
            }
        }
        (s.main, std::mem::take(&mut s.hotkeys), wanted)
    });
    let mut registered = Vec::new();
    unsafe {
        for id in old {
            UnregisterHotKey(hwnd(main), id);
        }
        for (id, text) in wanted {
            if text.trim().is_empty() {
                continue;
            }
            match config::parse_hotkey(&text) {
                Some((mods, vk))
                    if RegisterHotKey(hwnd(main), id, mods | MOD_NOREPEAT, vk) != 0 =>
                {
                    registered.push(id)
                }
                _ => failed.push(text),
            }
        }
    }
    with(|s| s.hotkeys = registered);
    failed
}

fn unregister_hotkeys(h: HWND) {
    for id in with(|s| std::mem::take(&mut s.hotkeys)) {
        unsafe { UnregisterHotKey(h, id) };
    }
}

fn on_hotkey(id: i32) {
    match id {
        1..=9 => place_foreground(id as usize - 1),
        HK_LAUNCH => launch_active(),
        HK_NEXT => {
            // 커서가 있는 모니터에서 쓸 수 있는 다음 템플릿으로.
            let (mon, count) = cursor_monitor();
            let next = with(|s| {
                let (cur, n) = (s.template_on(mon, count), s.cfg.templates.len());
                (1..=n)
                    .map(|k| (cur + k) % n)
                    .find(|i| applies(&s.cfg.templates[*i], mon, count))
                    .unwrap_or(cur)
            });
            activate_on(next, Some(mon));
        }
        _ if id >= HK_TEMPLATE_LAUNCH => {
            let index = (id - HK_TEMPLATE_LAUNCH) as usize;
            activate(index);
            launch(index);
        }
        _ if id >= HK_TEMPLATE => activate((id - HK_TEMPLATE) as usize),
        _ => {}
    }
}

/// 연결된 모니터 목록. 모니터를 꽂거나 빼서 번호가 바뀌었으면, 모니터별로 고른 템플릿이 엉뚱한 모니터로
/// 옮겨 가지 않게 같은 모니터(장치 이름)의 새 번호로 옮긴다.
fn monitors() -> Vec<win::Monitor> {
    let mons = win::monitors();
    let ids: Vec<String> = mons.iter().map(|m| m.name.clone()).collect();
    with(|s| s.sync_monitors(&ids));
    mons
}

/// (커서가 있는 모니터 번호, 모니터 수)
fn cursor_monitor() -> (usize, usize) {
    let mons = monitors();
    let (x, y) = win::cursor();
    (win::monitor_at(&mons, x, y), mons.len())
}

/// 창을 영역에 배치한다. 관리자 권한으로 뜬 창이라 Windows가 거부하면 알린다(같은 창이면 연달아 알리지 않는다).
fn place_or_warn(target: H, r: &R) {
    let denied = win::place(target, r, false) == Err(ERROR_ACCESS_DENIED);
    if with(|s| s.note_placement(target, denied)) {
        notify(&M::AdminWindow.with(&[&win::title(target)]));
    }
}

/// 지금 포커스된 창을, 그 창이 있는 모니터의 템플릿 `zone`번 영역에 배치한다.
fn place_foreground(zone: usize) {
    let target = unsafe { GetForegroundWindow() } as H;
    if !win::is_snappable(target) {
        return;
    }
    let mons = monitors();
    let mon = win::monitor_of(&mons, target);
    let (tpl, gap) = with(|s| {
        (
            s.cfg.templates[s.template_on(mon, mons.len())].clone(),
            s.cfg.gap,
        )
    });
    let rects = win::zone_rects(&mons[mon].work, &tpl.zones, gap);
    if let Some(r) = rects.get(zone) {
        place_or_warn(target, r);
    }
}

/// 단축키로 전환: 모니터가 지정된 템플릿은 그 모니터에, 아니면 커서가 있는 모니터에 적용된다.
fn activate(index: usize) {
    activate_on(index, None);
}

/// 템플릿을 전환하고 영역을 잠깐 화면에 보여준다. `on`이 있으면 그 모니터에 적용한다(트레이 메뉴에서 고른 경우).
/// 모니터 하나에는 템플릿이 하나만 활성화된다 — 새로 고르면 그 모니터의 이전 선택을 대신한다.
fn activate_on(index: usize, on: Option<usize>) {
    let mons = monitors();
    let (x, y) = win::cursor();
    let here = win::monitor_at(&mons, x, y);
    let Some((main, overlay, tpl, gap, dragging, mon)) = with(|s| {
        (index < s.cfg.templates.len()).then(|| {
            let mon = match on {
                Some(m) if m < mons.len() => m,
                _ => win::target_monitor(&s.cfg.templates[index], here, mons.len()),
            };
            s.active.insert(mon, index);
            if s.drag.is_none() {
                s.overlay_visible = true;
            }
            (
                s.main,
                s.overlay,
                s.cfg.templates[index].clone(),
                s.cfg.gap,
                s.drag.is_some(),
                mon,
            )
        })
    }) else {
        return;
    };
    tray(NIM_MODIFY, None);
    if dragging {
        return; // 드래그 중이면 다음 틱에서 새 템플릿으로 그려진다.
    }
    let work = mons[mon].work;
    overlay::show(
        overlay,
        &work,
        &win::zone_rects(&work, &tpl.zones, gap),
        labels(&tpl),
        None,
    );
    unsafe { SetTimer(hwnd(main), TIMER_FLASH, 900, None) };
}

/// 오버레이에 번호와 함께 보여줄 영역별 앱 이름.
fn labels(tpl: &Template) -> Vec<String> {
    tpl.zones
        .iter()
        .map(|z| match &z.app {
            Some(a) => a
                .title
                .clone()
                .unwrap_or_else(|| a.path.rsplit(['\\', '/']).next().unwrap_or("").to_string()),
            None => String::new(),
        })
        .collect()
}

// ───────────────────────── 드래그 배치 ─────────────────────────

fn key_down(vk: i32) -> bool {
    unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 }
}

/// 설정된 드래그 조건 키가 지금 모두 눌려 있는지.
fn drag_keys_down(mode: DragMode) -> bool {
    match mode {
        DragMode::Off => false,
        DragMode::Always => true,
        DragMode::Keys(mask) => {
            (mask & DRAG_SHIFT == 0 || key_down(0x10))
                && (mask & DRAG_CTRL == 0 || key_down(0x11))
                && (mask & DRAG_ALT == 0 || key_down(0x12))
        }
    }
}

/// 안내 문구에 쓰는 드래그 방법(예: "Shift+드래그", "Ctrl+Shift+드래그"). 사용 안 함이면 None.
fn drag_hint(modifier: &str) -> Option<String> {
    match DragMode::parse(modifier) {
        DragMode::Off => None,
        DragMode::Always => Some(M::DragPlain.text().to_string()),
        DragMode::Keys(_) => DragMode::parse(modifier)
            .keys_label()
            .map(|label| M::DragWith.with(&[&label])),
    }
}

unsafe extern "system" fn on_win_event(
    hook: HWINEVENTHOOK,
    event: u32,
    h: HWND,
    object: i32,
    child: i32,
    thread: u32,
    time: u32,
) {
    guarded((), || {
        handle_win_event(hook, event, h, object, child, thread, time)
    })
}

unsafe fn handle_win_event(
    _: HWINEVENTHOOK,
    event: u32,
    h: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if object != 0 {
        return; // OBJID_WINDOW만
    }
    let target = h as H;
    if event == EVENT_SYSTEM_MOVESIZESTART {
        if with(|s| DragMode::parse(&s.cfg.drag_modifier)) == DragMode::Off {
            return;
        }
        if !win::is_snappable(target) || is_resizing(h) {
            return;
        }
        let mons = monitors();
        let origin = win::window_rect(target);
        let main = with(|s| {
            s.drag = Some(DragStart { target, origin });
            s.drag_mons = mons;
            s.drag_view = None;
            s.main
        });
        KillTimer(hwnd(main), TIMER_FLASH);
        if SetTimer(hwnd(main), TIMER_DRAG, 30, None) == 0 {
            end_drag(None);
        }
    } else if event == EVENT_SYSTEM_MOVESIZEEND {
        if let Some(r) = end_drag(Some(target)) {
            place_or_warn(target, &r);
        }
    }
}

fn refresh_drag_monitors() {
    let mons = monitors();
    with(|s| {
        if s.drag.is_some() {
            s.drag_mons = mons;
            s.drag_view = None;
        }
    });
}

fn drag_view_at(s: &mut State, handle: isize) -> Option<&mut DragView> {
    let count = s.drag_mons.len();
    if count == 0 {
        return None;
    }
    let mon = win::monitor_index(&s.drag_mons, handle);
    let tpl = s.template_on(mon, count);
    if s.drag_view
        .as_ref()
        .is_none_or(|v| (v.mon, v.tpl) != (mon, tpl))
    {
        let (t, work) = (&s.cfg.templates[tpl], s.drag_mons[mon].work);
        s.drag_view = Some(DragView {
            mon,
            tpl,
            work,
            rects: win::zone_rects(&work, &t.zones, s.cfg.gap),
            hit: win::zone_rects(&work, &t.zones, 0),
            labels: labels(t),
            shown: None,
        });
    }
    s.drag_view.as_mut()
}

// A missing end event cancels. A real drop uses the current cursor and key, even before the first tick.
fn end_drag(target: Option<H>) -> Option<R> {
    let (start, mode) = with(|s| {
        let start = s.drag?;
        if target.is_some_and(|h| h != start.target) {
            return None;
        }
        Some((start, DragMode::parse(&s.cfg.drag_modifier)))
    })?;
    let drop_at = (target.is_some()
        && !key_down(0x1B)
        && drag_keys_down(mode)
        && unsafe {
            IsWindowVisible(hwnd(start.target)) != 0 && IsIconic(hwnd(start.target)) == 0
        }
        && win::window_rect(start.target) != start.origin)
        .then(|| {
            let (x, y) = win::cursor();
            (x, y, win::monitor_handle_at(x, y))
        });
    let (main, overlay, hot) = with(|s| {
        let hot = drop_at.and_then(|(x, y, handle)| {
            let view = drag_view_at(s, handle)?;
            win::hit_index(&view.hit, x, y).map(|i| view.rects[i])
        });
        s.drag = None;
        s.drag_view = None;
        s.drag_mons.clear();
        (
            s.main,
            std::mem::take(&mut s.overlay_visible).then_some(s.overlay),
            hot,
        )
    });
    unsafe { KillTimer(hwnd(main), TIMER_DRAG) };
    if let Some(overlay) = overlay {
        overlay::hide(overlay);
    }
    hot
}

/// 이동이 아니라 테두리를 잡고 크기를 바꾸는 중인지.
unsafe fn is_resizing(h: HWND) -> bool {
    let (x, y) = win::cursor();
    let pos = ((y as u16 as isize) << 16) | (x as u16 as isize);
    let mut hit = 0usize;
    let ok = SendMessageTimeoutW(h, WM_NCHITTEST, 0, pos, SMTO_ABORTIFHUNG, 100, &mut hit);
    ok != 0 && (HTLEFT as usize..=HTBOTTOMRIGHT as usize).contains(&hit)
}

/// 30ms마다: 커서가 올라간 모니터의 템플릿을 보여준다. 모니터를 넘나들면 템플릿도 따라 바뀐다.
/// 영역 계산은 모니터·템플릿이 바뀔 때만 하고, 그려진 내용이 그대로면 오버레이에 다시 보내지 않는다.
fn on_drag_tick(drag: DragStart, mode: DragMode, visible: bool) {
    let h = hwnd(drag.target);
    let cancelled = unsafe {
        let mut gui: GUITHREADINFO = std::mem::zeroed();
        gui.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        let tid = GetWindowThreadProcessId(h, std::ptr::null_mut());
        tid == 0
            || IsWindowVisible(h) == 0
            || IsIconic(h) != 0
            || (GetGUIThreadInfo(tid, &mut gui) != 0 && gui.flags & GUI_INMOVESIZE == 0)
    };
    if cancelled || key_down(0x1B) || mode == DragMode::Off {
        end_drag(None);
        return;
    }
    if !drag_keys_down(mode) {
        if visible {
            let overlay = with(|s| {
                s.overlay_visible = false;
                if let Some(v) = &mut s.drag_view {
                    v.shown = None;
                }
                s.overlay
            });
            overlay::hide(overlay);
        }
        return;
    }
    let (x, y) = win::cursor();
    let handle = win::monitor_handle_at(x, y);
    let update = with(|s| {
        let overlay = s.overlay;
        let v = drag_view_at(s, handle)?;
        let hot = win::hit_index(&v.hit, x, y);
        if v.shown == Some(hot) {
            return None;
        }
        v.shown = Some(hot);
        let update = (overlay, v.work, v.rects.clone(), v.labels.clone(), hot);
        s.overlay_visible = true;
        Some(update)
    });
    if let Some((overlay, work, rects, labels, hot)) = update {
        overlay::show(overlay, &work, &rects, labels, hot);
        // Retry a failed upload on the next tick even when the pointer has not moved.
        if unsafe { IsWindowVisible(hwnd(overlay)) } == 0 {
            with(|s| {
                s.overlay_visible = false;
                s.drag_view = None;
            });
        }
    }
}

// ───────────────────────── 앱 묶음 ─────────────────────────

/// 커서가 있는 모니터의 템플릿에 지정된 앱 묶음을 실행한다.
fn launch_active() {
    let (mon, count) = cursor_monitor();
    launch(with(|s| s.template_on(mon, count)));
}

/// `mon`번 모니터에서 지금 각 영역에 놓여 있는 창을 찾아, 그 프로그램을 활성 템플릿의 해당 영역 앱으로 등록하고 저장한다.
/// (Shift+드래그나 단축키로 직접 배치해 둔 상태를 그대로 앱 묶음으로 만든다.) 창이 없는 영역의 기존 지정은 건드리지 않는다.
fn capture_layout(mon: usize) {
    // 설정 파일을 읽지 못한 채 돌던 중이면, 어느 템플릿에 넣을지 정하기 전에 파일의 설정을 먼저 받아들인다.
    let synced = sync_before_save();
    let mons = monitors();
    let Some(monitor) = mons.get(mon) else { return };
    let (index, tpl, gap) = with(|s| {
        let i = s.template_on(mon, mons.len());
        (i, s.cfg.templates[i].clone(), s.cfg.gap)
    });
    let rects = win::zone_rects(&monitor.work, &tpl.zones, gap);
    let mut used: Vec<H> = Vec::new();
    let mut found: Vec<(usize, String, Option<String>)> = Vec::new(); // (영역 번호, 실행 파일 경로, 그룹 이름)
    let windows = win::app_windows();
    let me = std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().to_lowercase());
    for (i, rect) in rects.iter().enumerate() {
        while let Some(h) = win::window_in_snapshot(&windows, rect, &used) {
            used.push(h);
            if let Some(path) = win::capture_path(h, me.as_deref()) {
                found.push((i, path, win::is_icon_dock(h).then(|| win::title(h))));
                break;
            }
        }
    }
    if found.is_empty() {
        // 안내는 설정된 드래그 방법대로(Shift가 아닐 수 있고, 꺼져 있을 수도 있다).
        let modifier = with(|s| s.cfg.drag_modifier.clone());
        match drag_hint(&modifier) {
            Some(how) => notify(&M::CaptureNone.with(&[&tpl.name, &how])),
            None => notify(&M::CaptureNoneNoDrag.with(&[&tpl.name])),
        }
        return;
    }
    // 위에서 이미 다시 읽어 보았으므로 그 결과로 저장한다(사이에 설정이 바뀌어 템플릿 번호가 어긋나지 않게).
    let saved = save_change(synced, |c| {
        for (i, path, group_title) in &found {
            // 같은 프로그램이 이미 지정돼 있으면 인수·제목 조건 같은 세부 설정을 지키기 위해 그대로 둔다.
            let zone = &mut c.templates[index].zones[*i];
            let same = zone
                .app
                .as_ref()
                .is_some_and(|a| a.path.eq_ignore_ascii_case(path));
            if !same {
                zone.app = Some(config::App {
                    path: path.clone(),
                    args: String::new(),
                    exe: None,
                    title: group_title.clone(),
                    reuse: true,
                });
            } else if group_title.is_some() {
                zone.app.as_mut().unwrap().title = group_title.clone();
            }
        }
    });
    match saved {
        Saved::Yes => {
            let names: Vec<String> = found
                .iter()
                .map(|(i, path, group_title)| {
                    let name = group_title
                        .as_deref()
                        .unwrap_or_else(|| path.rsplit(['\\', '/']).next().unwrap_or(path));
                    M::CaptureItem.with(&[&(i + 1).to_string(), name])
                })
                .collect();
            notify(&M::CaptureSaved.with(&[&tpl.name, &names.join(", ")]));
        }
        other => report(other),
    }
}

/// 프로그램이 켜질 때: 모니터마다 지금 적용된 템플릿의 앱 묶음을 차례로 실행한다(앱이 지정된 것만).
/// Windows 로그인 직후에는 모니터가 하나씩 늦게 잡히거나 배치가 바뀌는 중일 수 있어서, 구성이 잠시 그대로일 때 실행한다.
/// 지정한 모니터가 아직 없는 템플릿은 다른 모니터로 보내지 않고, 그 모니터가 나타날 때까지(한도 2분) 기다린다.
fn on_start_tick() {
    // 사용자가 실행한 앱 묶음이 도는 중이면 끝날 때까지 미룬다(같은 앱을 두 번 실행하지 않게).
    // 실행 권리는 여기서 잡아 두고, 실행할 것이 없으면 이 함수를 나가면서 풀린다.
    let Some(turn) = BundleTurn::take() else {
        return;
    };
    let mons = monitors();
    let layout: Vec<R> = mons.iter().map(|m| m.work).collect();
    let (jobs, skipped, finished) = {
        let mut guard = lock(&STARTUP);
        let Some(st) = guard.as_mut() else { return };
        st.ticks += 1;
        if st.layout == layout {
            st.stable += 1;
        } else {
            st.layout = layout;
            st.stable = 0;
        }
        let timed_out = st.ticks >= START_MAX_TICKS;
        if st.stable < START_STABLE_TICKS && !timed_out {
            return;
        }
        let (jobs, waiting) = with(|s| {
            let (jobs, waiting) = s.startup_jobs(mons.len(), &st.done);
            st.done
                .extend(jobs.iter().map(|(i, _)| s.cfg.templates[*i].name.clone()));
            (jobs, waiting)
        });
        let finished = waiting.is_empty() || timed_out;
        if finished {
            *guard = None;
        }
        (jobs, if timed_out { waiting } else { Vec::new() }, finished)
    };
    let (main, gap) = with(|s| (s.main, s.cfg.gap));
    if finished {
        unsafe { KillTimer(hwnd(main), TIMER_START) };
    }
    if !skipped.is_empty() {
        let names: Vec<String> = with(|s| {
            let named = skipped.iter().filter_map(|i| s.cfg.templates.get(*i));
            named
                .map(|t| {
                    M::MonitorMissingItem.with(&[&t.name, &t.monitor.unwrap_or(0).to_string()])
                })
                .collect()
        });
        notify(&M::MonitorMissing.with(&[&names.join(", ")]));
    }
    let jobs: Vec<(Template, R)> = with(|s| {
        let found = jobs
            .iter()
            .filter_map(|(i, m)| Some((s.cfg.templates.get(*i)?.clone(), mons.get(*m)?.work)));
        found.collect()
    });
    if jobs.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let (mut placed, mut failed) = (0, 0);
        for (tpl, work) in &jobs {
            let (p, f) = bundle::run(tpl, gap, work);
            placed += p;
            failed += f;
        }
        drop(turn);
        unsafe { PostMessageW(hwnd(main), WM_BUNDLE_DONE, placed, failed as isize) };
    });
}

/// `index`번 템플릿의 앱 묶음을 실행한다. 템플릿에 모니터가 지정되어 있으면 그 모니터에, 아니면 커서가 있는 모니터에 배치된다.
fn launch(index: usize) {
    launch_on(index, None);
}

/// `on`이 있으면 (템플릿에 모니터 지정이 없을 때) 커서 대신 그 모니터에 배치한다.
fn launch_on(index: usize, on: Option<usize>) {
    let mons = monitors();
    let (x, y) = win::cursor();
    let here = on
        .filter(|m| *m < mons.len())
        .unwrap_or_else(|| win::monitor_at(&mons, x, y));
    let Some((tpl, gap, main)) = with(|s| {
        s.cfg
            .templates
            .get(index)
            .map(|t| (t.clone(), s.cfg.gap, s.main))
    }) else {
        return;
    };
    let work = mons[win::target_monitor(&tpl, here, mons.len())].work;
    if tpl.zones.iter().any(|z| z.app.is_some()) {
        // 앞서 누른 묶음이 아직 도는 중이면(단축키를 두 번 눌렀거나 메뉴와 겹친 경우) 새 요청은 무시한다.
        let Some(turn) = BundleTurn::take() else {
            notify(M::BundleBusy.text());
            return;
        };
        std::thread::spawn(move || {
            let (placed, failed) = bundle::run(&tpl, gap, &work);
            drop(turn);
            unsafe { PostMessageW(hwnd(main), WM_BUNDLE_DONE, placed, failed as isize) };
        });
    } else {
        notify(&M::NoApps.with(&[&tpl.name]));
    }
}

// ───────────────────────── 템플릿 편집기 ─────────────────────────

/// 편집기를 별도 프로세스(같은 실행 파일의 --edit 모드)로 띄운다.
/// 편집기가 떠 있는 동안에도 전역 단축키는 그대로 동작한다(단축키 입력 칸에 포커스가 있을 때만 WM_HOTKEYS_PAUSE로 잠시 푼다).
/// 닫히면 설정을 다시 읽는다.
fn open_editor() {
    if EDITING.swap(true, Ordering::SeqCst) {
        // 이미 열려 있으면 그 창을 앞으로 가져온다. 편집기 창의 제목은 편집기가 뜰 때의 언어라서 모든 언어로 찾아본다.
        unsafe {
            let editor = M::EditorTitle
                .every()
                .iter()
                .map(|title| FindWindowW(std::ptr::null(), wide(title).as_ptr()))
                .find(|h| !h.is_null());
            if let Some(editor) = editor {
                if IsIconic(editor) != 0 {
                    ShowWindow(editor, SW_RESTORE);
                }
                SetForegroundWindow(editor);
            }
        }
        return;
    }
    let child = std::env::current_exe()
        .and_then(|exe| std::process::Command::new(exe).arg("--edit").spawn());
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            EDITING.store(false, Ordering::SeqCst);
            notify(&M::EditorFailed.with(&[&e.to_string()]));
            return;
        }
    };
    let main = with(|s| s.main);
    std::thread::spawn(move || {
        let _ = child.wait();
        PAUSED.store(false, Ordering::SeqCst); // 입력 칸에 포커스를 둔 채 닫혔어도 단축키가 꺼진 채 남지 않게.
        EDITING.store(false, Ordering::SeqCst);
        unsafe { PostMessageW(hwnd(main), WM_EDITOR_CLOSED, 0, 0) };
    });
}
#[cfg(test)]
mod tests {
    use super::*;

    /// 템플릿 4개: 0 "any"(지정 없음), 1 "m1"(모니터 1), 2 "m2"(모니터 2), 3 "any2"(지정 없음). 기본 템플릿은 "any2".
    fn state() -> State {
        let mut cfg = Config::default();
        let base = cfg.templates[0].clone();
        cfg.templates = [
            ("any", None),
            ("m1", Some(1)),
            ("m2", Some(2)),
            ("any2", None),
        ]
        .into_iter()
        .map(|(name, monitor)| Template {
            name: name.into(),
            monitor,
            hotkey: None,
            ..base.clone()
        })
        .collect();
        cfg.active = "any2".into();
        State::new(cfg, 0, 0)
    }

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn a_monitor_keeps_its_template_when_another_one_is_unplugged() {
        let mut s = state();
        s.sync_monitors(&ids(&[
            "\\\\.\\DISPLAY1",
            "\\\\.\\DISPLAY2",
            "\\\\.\\DISPLAY3",
        ]));
        s.active.insert(1, 0); // 모니터 2(DISPLAY2)에서 "any"
        s.active.insert(2, 3); // 모니터 3(DISPLAY3)에서 "any2"
                               // DISPLAY2를 빼면 DISPLAY3이 2번이 된다. 그 선택은 DISPLAY3을 따라가야 한다.
        s.sync_monitors(&ids(&["\\\\.\\DISPLAY1", "\\\\.\\DISPLAY3"]));
        assert_eq!(s.active, HashMap::from([(1, 3)]));
        // DISPLAY2를 다시 꽂으면 그 모니터에서 골랐던 템플릿이 돌아온다.
        s.sync_monitors(&ids(&[
            "\\\\.\\DISPLAY1",
            "\\\\.\\DISPLAY2",
            "\\\\.\\DISPLAY3",
        ]));
        assert_eq!(s.active, HashMap::from([(1, 0), (2, 3)]));
        // 목록이 그대로면 아무것도 바꾸지 않는다.
        s.active.insert(0, 3);
        s.sync_monitors(&ids(&[
            "\\\\.\\DISPLAY1",
            "\\\\.\\DISPLAY2",
            "\\\\.\\DISPLAY3",
        ]));
        assert_eq!(s.active.len(), 3);
    }

    #[test]
    fn a_parked_choice_is_found_by_name_after_the_templates_change() {
        let mut s = state();
        s.sync_monitors(&ids(&["A", "B"]));
        s.active.insert(1, 3); // B에서 "any2"
        s.sync_monitors(&ids(&["A"]));
        // 그동안 편집기에서 템플릿 순서가 바뀌었다.
        s.cfg.templates.swap(0, 3);
        s.sync_monitors(&ids(&["A", "B"]));
        assert_eq!(
            s.active.get(&1).map(|i| s.cfg.templates[*i].name.as_str()),
            Some("any2")
        );
    }

    #[test]
    fn the_admin_window_warning_is_not_repeated_for_the_same_window() {
        let mut s = state();
        assert!(s.note_placement(10, true));
        assert!(!s.note_placement(10, true)); // 같은 창을 연달아: 다시 알리지 않는다
        assert!(s.note_placement(20, true)); // 다른 창
        assert!(!s.note_placement(30, false)); // 성공하면 기록을 지운다
        assert!(s.note_placement(20, true));
    }

    #[test]
    fn autostart_is_repaired_only_when_the_registered_file_is_gone() {
        assert_eq!(
            run_target("\"C:\\Program Files\\WindowSplit\\winsplit.exe\""),
            "C:\\Program Files\\WindowSplit\\winsplit.exe"
        );
        assert_eq!(run_target(" \"C:\\a b\\x.exe\" --tray "), "C:\\a b\\x.exe");
        assert_eq!(
            run_target("C:\\Program Files\\W\\WindowSplit.EXE --tray"),
            "C:\\Program Files\\W\\WindowSplit.EXE"
        );
        assert_eq!(run_target("C:\\tools\\run"), "C:\\tools\\run");
        assert_eq!(run_target(""), "");
        let installed = "C:\\Program Files\\WindowSplit\\WindowSplit.exe";
        let exists = |p: &str| p == installed;
        // 예전 이름(winsplit.exe)이 지워지고 새 이름으로 설치됐다: 다시 등록한다.
        assert!(autostart_needs_repair(
            Some("\"C:\\Program Files\\WindowSplit\\winsplit.exe\""),
            exists
        ));
        // 등록된 파일이 있으면(개발용 빌드를 돌려도) 건드리지 않는다.
        assert!(!autostart_needs_repair(
            Some(&format!("\"{installed}\"")),
            exists
        ));
        // 자동 실행이 꺼져 있거나 값이 비어 있으면 켜지 않는다.
        assert!(!autostart_needs_repair(None, exists));
        assert!(!autostart_needs_repair(Some("  "), exists));
    }

    #[test]
    fn drag_modifier_decides_the_key_and_the_hint() {
        lang::set("en");
        assert_eq!(DragMode::parse("off"), DragMode::Off);
        assert_eq!(DragMode::parse("none"), DragMode::Always);
        assert_eq!(DragMode::parse(""), DragMode::Always);
        assert_eq!(DragMode::parse("Ctrl"), DragMode::Keys(DRAG_CTRL));
        assert_eq!(DragMode::parse("alt"), DragMode::Keys(DRAG_ALT));
        assert_eq!(DragMode::parse("shift"), DragMode::Keys(DRAG_SHIFT));
        assert_eq!(
            DragMode::parse("ctrl+shift"),
            DragMode::Keys(DRAG_CTRL | DRAG_SHIFT)
        );
        assert_eq!(DragMode::parse("weird"), DragMode::Keys(DRAG_SHIFT));
        assert_eq!(drag_hint("off"), None);
        assert_eq!(drag_hint("ctrl").as_deref(), Some("Ctrl+drag"));
        assert_eq!(drag_hint("ctrl+shift").as_deref(), Some("Ctrl+Shift+drag"));
        assert_eq!(drag_hint("none").as_deref(), Some("dragging"));
        assert!(M::CaptureNone
            .with(&["T", drag_hint("alt").as_deref().unwrap()])
            .contains("with Alt+drag or a hotkey"));
        assert!(M::CaptureNoneNoDrag.with(&["T"]).contains("with a hotkey"));
    }

    #[test]
    fn the_tray_menu_checks_the_drag_key_that_is_in_effect() {
        for value in [
            "off",
            "none",
            "shift",
            "ctrl",
            "alt",
            "ctrl+shift",
            "ctrl+alt",
            "alt+shift",
            "ctrl+alt+shift",
        ] {
            assert_eq!(DragMode::parse(value).as_config(), value);
        }
        assert_eq!(DragMode::parse(" CTRL + SHIFT ").as_config(), "ctrl+shift");
        assert_eq!(DragMode::parse("").as_config(), "none");
        assert_eq!(DragMode::parse("weird").as_config(), "shift");
        // 메뉴 이름은 README·설치 프로그램과 같은 문구다.
        assert_eq!(
            M::MenuDragKey.every(),
            [
                "드래그 배치 키",
                "Drag placement key",
                "拖动放置键",
                "ドラッグ配置キー"
            ]
        );
        assert_eq!(
            M::MenuDragAlwaysShort.every(),
            ["항상", "Always", "始终", "常に"]
        );
        assert_eq!(
            M::MenuDragOff.every(),
            ["사용 안 함", "Off", "关闭", "オフ"]
        );
    }

    #[test]
    fn only_one_app_bundle_runs_at_a_time() {
        let first = BundleTurn::take().expect("처음에는 실행할 수 있다");
        assert!(
            BundleTurn::take().is_none(),
            "실행 중에는 새 묶음을 시작하지 않는다"
        );
        drop(first);
        assert!(BundleTurn::take().is_some(), "끝나면 다시 실행할 수 있다");
    }

    #[test]
    fn error_log_lines_are_dated_and_keep_multiline_messages_together() {
        let line = log_line(1_700_000_000, "panic: panicked at src/main.rs:1:1:\nboom");
        assert!(line.starts_with("2023-11-14 22:13:20 UTC  v"), "{line}");
        assert!(
            line.ends_with("panic: panicked at src/main.rs:1:1:\n    boom\n"),
            "{line}"
        );
        assert_eq!(line.matches('\n').count(), 2);
    }

    #[test]
    fn a_poisoned_lock_is_still_usable() {
        static M: Mutex<u32> = Mutex::new(1);
        let _ = std::panic::catch_unwind(|| {
            let _g = M.lock().unwrap();
            panic!("잠금을 쥔 채 패닉");
        });
        assert!(M.is_poisoned());
        *lock(&M) += 1;
        assert_eq!(*lock(&M), 2);
        assert_eq!(guarded(7, || -> i32 { panic!("처리 중 패닉") }), 7);
    }

    /// 읽기 전용: 레지스트리 조회 결과가 reg.exe와 같은지만 본다(값을 바꾸지 않는다).
    #[test]
    fn autostart_state_matches_registry() {
        let reg = std::process::Command::new("reg")
            .args(["query", &format!("HKCU\\{RUN_KEY}"), "/v", RUN_VALUE])
            .output()
            .unwrap();
        assert_eq!(autostart_enabled(), reg.status.success());
    }

    #[test]
    fn title_filter_does_not_drop_the_program_filter() {
        let app = |path: &str, exe: Option<&str>, title: Option<&str>| config::App {
            path: path.into(),
            args: String::new(),
            exe: exe.map(Into::into),
            title: title.map(Into::into),
            reuse: true,
        };
        // 제목 조건이 있어도 실행 파일이면 프로세스 이름을 계속 따진다.
        assert_eq!(
            win::program_rule(&app("C:\\Windows\\explorer.exe", None, Some("윈도우"))).as_deref(),
            Some("explorer.exe")
        );
        assert_eq!(
            win::program_rule(&app("notepad.exe", None, None)).as_deref(),
            Some("notepad.exe")
        );
        assert_eq!(
            win::program_rule(&app("x.exe", Some("other"), Some("t"))).as_deref(),
            Some("other")
        );
        // 실행 파일이 아닌 대상 + 제목 조건: 제목으로만 찾는다.
        assert_eq!(
            win::program_rule(&app("shell:AppsFolder\\Some.App", None, Some("계산기"))),
            None
        );
    }

    #[test]
    fn titled_app_is_not_launched_as_a_bare_program() {
        let app = |path: &str, args: &str, title: Option<&str>| config::App {
            path: path.into(),
            args: args.into(),
            exe: None,
            title: title.map(Into::into),
            reuse: true,
        };
        let chrome = "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe";
        assert!(bundle::should_launch(&app(chrome, "", None)));
        assert!(!bundle::should_launch(&app(
            chrome,
            "",
            Some("YouTube Music")
        ))); // 빈 크롬 창만 뜬다
        assert!(bundle::should_launch(&app(
            chrome,
            "https://music.youtube.com",
            Some("YouTube Music")
        )));
        assert!(bundle::should_launch(&app(
            "shell:AppsFolder\\Some.App",
            "",
            Some("계산기")
        )));
        assert!(bundle::should_launch(&app(
            "C:\\Apps\\IconDock.exe",
            "",
            Some("작업")
        )));
        assert!(!bundle::should_launch(&app(
            "C:\\IconDock.exe\\Other.exe",
            "",
            Some("작업")
        )));
    }

    #[test]
    fn a_window_counts_as_placed_only_when_it_fills_the_zone() {
        let zone = win::R {
            l: 0,
            t: 0,
            r: 960,
            b: 540,
        };
        assert!(win::sits_in(
            &win::R {
                l: 4,
                t: 4,
                r: 956,
                b: 536
            },
            &zone,
            true
        )); // 간격만큼 안쪽
        assert!(!win::sits_in(
            &win::R {
                l: 0,
                t: 0,
                r: 700,
                b: 540
            },
            &zone,
            true
        )); // 영역 안에 있지만 채우지 않음
        assert!(!win::sits_in(
            &win::R {
                l: 300,
                t: 0,
                r: 1260,
                b: 540
            },
            &zone,
            true
        )); // 걸쳐 있음
            // 크기 고정 창: 영역 가운데에 있으면 배치된 것으로 본다.
        assert!(win::sits_in(
            &win::R {
                l: 380,
                t: 220,
                r: 580,
                b: 320
            },
            &zone,
            false
        ));
        assert!(!win::sits_in(
            &win::R {
                l: 0,
                t: 0,
                r: 200,
                b: 100
            },
            &zone,
            false
        ));
    }

    #[test]
    fn fixed_size_window_is_centered_in_zone_without_leaving_its_top_left() {
        let zone = win::R {
            l: 100,
            t: 50,
            r: 500,
            b: 250,
        };
        assert_eq!(win::fixed_origin(&zone, 200, 100), (200, 100)); // 가운데
        assert_eq!(win::fixed_origin(&zone, 400, 200), (100, 50)); // 딱 맞음
        assert_eq!(win::fixed_origin(&zone, 900, 700), (100, 50)); // 영역보다 큼 → 왼쪽 위
    }

    #[test]
    fn designated_template_only_applies_to_its_monitor() {
        let s = state();
        assert!(applies(&s.cfg.templates[1], 0, 2));
        assert!(!applies(&s.cfg.templates[1], 1, 2));
        assert!(applies(&s.cfg.templates[0], 0, 2) && applies(&s.cfg.templates[0], 1, 2));
    }

    #[test]
    fn disconnected_monitor_falls_back_to_anywhere() {
        let s = state();
        // 모니터가 하나뿐이면 "모니터 2" 템플릿도 그 모니터에서 쓸 수 있다.
        assert!(applies(&s.cfg.templates[2], 0, 1));
        assert_eq!(win::target_monitor(&s.cfg.templates[2], 0, 1), 0);
        assert_eq!(win::target_monitor(&s.cfg.templates[2], 0, 2), 1);
    }

    #[test]
    fn default_prefers_the_template_designated_for_each_monitor() {
        let s = state();
        assert_eq!(s.template_on(0, 2), 1);
        assert_eq!(s.template_on(1, 2), 2);
        // 지정된 템플릿이 없는 세 번째 모니터는 설정의 기본 템플릿을 쓴다.
        assert_eq!(s.template_on(2, 3), 3);
    }

    /// 템플릿 3개(모두 앱 지정 있음): 0 "m3"(모니터 3), 1 "m1"(모니터 1), 2 "any"(지정 없음). 기본 템플릿은 "m3".
    fn startup_state() -> State {
        let mut s = state();
        let base = Config::default().templates[2].clone();
        s.cfg.templates = [("m3", Some(3)), ("m1", Some(1)), ("any", None)]
            .into_iter()
            .map(|(name, monitor)| Template {
                name: name.into(),
                monitor,
                hotkey: None,
                ..base.clone()
            })
            .collect();
        s.cfg.active = "m3".into();
        s
    }

    #[test]
    fn template_for_an_absent_monitor_is_not_the_default_elsewhere() {
        let mut s = startup_state();
        // 모니터가 둘뿐일 때: "모니터 3" 템플릿은 기본 템플릿이어도 다른 모니터의 기본값이 되지 않는다.
        assert_eq!(s.template_on(0, 2), 1);
        assert_eq!(s.template_on(1, 2), 2);
        assert_eq!(s.template_on(2, 3), 0);
        // 사용자가 직접 고르면 쓸 수 있고, 달리 쓸 템플릿이 없을 때도 쓴다.
        s.active.insert(1, 0);
        assert_eq!(s.template_on(1, 2), 0);
        s.active.clear();
        s.cfg.templates.truncate(1);
        assert_eq!(s.template_on(0, 2), 0);
    }

    #[test]
    fn startup_only_runs_unscheduled_names_after_reorder() {
        let mut s = startup_state();
        s.cfg.templates.swap(0, 1);
        assert_eq!(
            s.startup_jobs(3, &HashSet::from(["m1".into()])),
            (vec![(2, 1), (1, 2)], vec![])
        );
    }

    #[test]
    fn tray_text_never_splits_a_surrogate_pair() {
        copy_into(&mut [], "empty");
        let mut a = [1u16; 3];
        copy_into(&mut a, "A😀B");
        assert_eq!(&a[..2], &[65, 0]);
        copy_into(&mut a, "😀B");
        assert_eq!(String::from_utf16(&a[..2]).unwrap(), "😀");
        assert_eq!(a[2], 0);
    }

    #[test]
    fn startup_bundle_waits_for_its_monitor_instead_of_moving_to_another() {
        let s = startup_state();
        // 로그인 직후 모니터가 하나만 잡힌 상태: "모니터 3" 묶음은 모니터 1로 가지 않고 기다린다.
        assert_eq!(s.startup_jobs(1, &HashSet::new()), (vec![(1, 0)], vec![0]));
        // 모니터 3이 나타나면 그때 그 자리에 실행한다. 이미 실행한 묶음은 다시 실행하지 않는다.
        assert_eq!(
            s.startup_jobs(3, &HashSet::from(["m1".into()])),
            (vec![(2, 1), (0, 2)], vec![])
        );
        assert_eq!(
            s.startup_jobs(3, &HashSet::from(["m1".into(), "any".into(), "m3".into()])),
            (vec![], vec![])
        );
        // 쓸 템플릿이 그것뿐이어도 켜질 때는 다른 모니터로 보내지 않는다.
        let mut only = startup_state();
        only.cfg.templates.truncate(1);
        assert_eq!(only.startup_jobs(2, &HashSet::new()), (vec![], vec![0]));
    }

    #[test]
    fn user_choice_wins_per_monitor_and_is_ignored_where_it_does_not_apply() {
        let mut s = state();
        s.active.insert(0, 0); // 모니터 1에서 "any"를 고름
        assert_eq!(s.template_on(0, 2), 0);
        assert_eq!(s.template_on(1, 2), 2); // 모니터 2는 그대로
        s.active.insert(1, 1); // 모니터 2에 "모니터 1 전용"이 남아 있어도 무시한다
        assert_eq!(s.template_on(1, 2), 2);
        s.active.insert(1, 99); // 지워진 템플릿 번호도 무시한다
        assert_eq!(s.template_on(1, 2), 2);
    }
}
