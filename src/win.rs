//! 창 열거·식별·배치를 위한 Win32 도우미.

use crate::config::{App, Template, Zone};
use std::ffi::c_void;
use std::sync::OnceLock;
use windows_sys::w;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Foundation::{
    SetLastError, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, ERROR_TIMEOUT,
};
use windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// 스레드 간에 넘길 수 있도록 정수로 보관하는 창 핸들.
pub type H = isize;

pub fn hwnd(h: H) -> HWND {
    h as HWND
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct R {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl R {
    pub fn w(&self) -> i32 {
        self.r - self.l
    }
    pub fn h(&self) -> i32 {
        self.b - self.t
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
}

impl From<RECT> for R {
    fn from(r: RECT) -> Self {
        R {
            l: r.left,
            t: r.top,
            r: r.right,
            b: r.bottom,
        }
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn title(h: H) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd(h), buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn excluded_class(h: H) -> bool {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd(h), buf.as_mut_ptr(), buf.len() as i32) };
    let name = &buf[..n.max(0) as usize];
    [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "Windows.UI.Core.CoreWindow",
    ]
    .iter()
    .any(|class| class.len() == name.len() && class.encode_utf16().eq(name.iter().copied()))
}

/// 창을 소유한 프로세스의 실행 파일 이름(소문자, 확장자 포함).
pub fn exe_name(h: H) -> Option<String> {
    exe_path(h)?
        .rsplit(['\\', '/'])
        .next()
        .map(|s| s.to_lowercase())
}

/// 창을 소유한 프로세스의 실행 파일 전체 경로.
pub fn exe_path(h: H) -> Option<String> {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd(h), &mut pid);
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if proc.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(proc);
        if ok == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn cloaked(h: H) -> bool {
    let mut v = 0i32;
    unsafe { DwmGetWindowAttribute(hwnd(h), 14, &mut v as *mut i32 as *mut c_void, 4) };
    v != 0
}

/// IconDock 그룹이 명시적으로 게시하는 배치 지원 표식. 팝업/메뉴/대화 상자에는 없다.
pub fn is_icon_dock(h: H) -> bool {
    unsafe { GetPropW(hwnd(h), w!("IconDock.ZoneWindow.v1")) as usize == 1 }
}

fn auto_sized_icon_dock(h: H) -> bool {
    is_icon_dock(h) && unsafe { GetPropW(hwnd(h), w!("IconDock.AutoSize.v1")) as usize == 1 }
}

pub fn is_icon_dock_path(path: &str) -> bool {
    path.trim()
        .trim_matches('"')
        .rsplit(['\\', '/'])
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("IconDock.exe"))
}

/// 일반 앱 창 또는 영역 배치에 참여한 IconDock 그룹인지.
pub fn is_app_window(h: H) -> bool {
    unsafe {
        if IsWindowVisible(hwnd(h)) == 0
            || GetWindowLongW(hwnd(h), GWL_STYLE) as u32 & WS_CHILD != 0
        {
            return false;
        }
        let ex = GetWindowLongW(hwnd(h), GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW != 0
            || (ex & WS_EX_APPWINDOW == 0 && !GetWindow(hwnd(h), GW_OWNER).is_null()))
            && !is_icon_dock(h)
        {
            return false;
        }
        GetWindowTextLengthW(hwnd(h)) > 0 && !excluded_class(h) && !cloaked(h)
    }
}

/// 영역에 배치할 수 있는 창인지. 크기를 바꿀 수 없는 창(미니 모드 창 등)도 포함한다 — `place`가 위치만 옮긴다.
pub fn is_snappable(h: H) -> bool {
    h != 0 && is_app_window(h)
}

/// 크기 조절 테두리가 있어 영역 크기에 맞출 수 있는 창인지.
fn is_resizable(h: H) -> bool {
    if auto_sized_icon_dock(h) {
        return false;
    }
    is_icon_dock(h) || unsafe { GetWindowLongW(hwnd(h), GWL_STYLE) as u32 & WS_THICKFRAME != 0 }
}

/// 크기가 고정된 창(`w`×`h`)을 영역 안에 놓을 왼쪽 위 좌표. 가운데에 두되, 창이 영역보다 크면 영역의 왼쪽 위에 맞춘다.
pub fn fixed_origin(target: &R, w: i32, h: i32) -> (i32, i32) {
    (
        target.l + ((target.w() - w) / 2).max(0),
        target.t + ((target.h() - h) / 2).max(0),
    )
}

pub fn app_windows() -> Vec<H> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> i32 {
        crate::guarded(0, || {
            if is_app_window(h as H) {
                (*(l as *mut Vec<H>)).push(h as H);
            }
            1
        })
    }
    let mut list: Vec<H> = Vec::new();
    unsafe { EnumWindows(Some(cb), &mut list as *mut Vec<H> as LPARAM) };
    list
}

fn strip_exe(s: &str) -> &str {
    let split = s.len().saturating_sub(4);
    if s.get(split..)
        .is_some_and(|ext| ext.eq_ignore_ascii_case(".exe"))
    {
        &s[..split]
    } else {
        s
    }
}

/// 창을 가려낼 프로세스 이름. `match`가 있으면 그것, 없으면 path의 파일 이름.
/// 단, path가 실행 파일이 아니고(문서, URL, 스토어 앱) 제목 조건이 따로 있으면 프로세스는 따지지 않는다(None).
pub fn program_rule(app: &App) -> Option<String> {
    let explicit = app.exe.as_deref().map(str::trim).filter(|v| !v.is_empty());
    let raw = explicit.unwrap_or(&app.path);
    let path = crate::bundle::expand_env_string(raw.trim().trim_matches('"'));
    let file = path
        .trim_matches('"')
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("");
    if explicit.is_none() && app.title.is_some() && !file.to_ascii_lowercase().ends_with(".exe") {
        return None;
    }
    Some(file.to_owned())
}

/// 실행 별칭과 실제 창 프로세스가 다른 프로그램(별칭, 창 프로세스). `wt.exe`로 띄운 Windows 터미널의 창은
/// `WindowsTerminal.exe`가 갖는다. 이 짝이 없으면 앱 묶음이 창을 못 찾아 "창을 찾지 못함"으로 끝난다.
const EXE_ALIASES: [(&str, &str); 1] = [("wt", "windowsterminal")];

/// 창 프로세스 이름 `actual`이 지정한 프로세스 `rule`과 같은 프로그램인지(대소문자·".exe" 무시, 별칭 포함).
pub fn same_program(actual: &str, rule: &str) -> bool {
    let (a, r) = (strip_exe(actual), strip_exe(rule));
    a.eq_ignore_ascii_case(r)
        || ((!a.is_ascii() || !r.is_ascii()) && a.to_lowercase() == r.to_lowercase())
        || EXE_ALIASES
            .iter()
            .any(|&(alias, real)| r.eq_ignore_ascii_case(alias) && a.eq_ignore_ascii_case(real))
}

/// One snapshot per candidate and polling tick, independent of the number of rules.
pub struct WindowInfo {
    pub exe: Option<String>,
    pub title: String,
    pub dock: bool,
}

impl WindowInfo {
    pub fn read(h: H) -> Self {
        Self {
            exe: exe_name(h),
            title: title(h).to_lowercase(),
            dock: is_icon_dock(h),
        }
    }
}

pub struct WindowRule {
    program: Option<String>,
    title: Option<String>,
}

impl WindowRule {
    pub fn new(app: &App) -> Self {
        Self {
            program: program_rule(app),
            title: app.title.as_ref().map(|t| t.to_lowercase()),
        }
    }

    pub fn matches(&self, window: &WindowInfo) -> bool {
        let title_ok = match &self.title {
            Some(t) if window.dock => &window.title == t,
            Some(t) => window.title.contains(t),
            None => true,
        };
        title_ok
            && self.program.as_ref().is_none_or(|rule| {
                window
                    .exe
                    .as_ref()
                    .is_some_and(|actual| same_program(actual, rule))
            })
    }
}

#[cfg(test)]
fn matches(h: H, app: &App) -> bool {
    WindowRule::new(app).matches(&WindowInfo::read(h))
}

pub fn cursor() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

fn work_area(mon: HMONITOR) -> R {
    let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    unsafe { GetMonitorInfoW(mon, &mut mi) };
    mi.rcWork.into()
}

#[derive(Clone)]
pub struct Monitor {
    handle: isize,
    /// 장치 이름(예: \\.\DISPLAY2). 다른 모니터를 꽂거나 빼서 번호가 바뀌어도 같은 모니터를 알아보는 데 쓴다.
    pub name: String,
    /// 작업 표시줄을 뺀 영역.
    pub work: R,
    bounds: R,
    pub primary: bool,
}

/// 연결된 모니터 목록. 번호가 흔들리지 않도록 주 모니터를 1번으로, 나머지는 왼쪽→오른쪽, 위→아래 순으로 둔다.
/// (Windows 설정의 번호와는 다를 수 있다.) 항상 하나 이상을 돌려준다.
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> i32 {
        crate::guarded(0, || {
            let list = &mut *(l as *mut Vec<Monitor>);
            let mut mi: MONITORINFOEXW = std::mem::zeroed();
            mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(m, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO) != 0 {
                let len = mi
                    .szDevice
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(mi.szDevice.len());
                let info = &mi.monitorInfo;
                list.push(Monitor {
                    handle: m as isize,
                    name: String::from_utf16_lossy(&mi.szDevice[..len]),
                    work: info.rcWork.into(),
                    bounds: info.rcMonitor.into(),
                    primary: info.dwFlags & 1 != 0,
                });
            }
            1
        })
    }
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(cb),
            &mut list as *mut Vec<Monitor> as LPARAM,
        )
    };
    if list.is_empty() {
        let m = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
        let area = work_area(m);
        list.push(Monitor {
            handle: m as isize,
            name: String::new(),
            work: area,
            bounds: area,
            primary: true,
        });
    }
    list.sort_by(|a, b| {
        (!a.primary, a.bounds.l, a.bounds.t, &a.name)
            .cmp(&(!b.primary, b.bounds.l, b.bounds.t, &b.name))
    });
    list
}

fn index_of(list: &[Monitor], m: HMONITOR) -> usize {
    list.iter()
        .position(|x| x.handle == m as isize)
        .unwrap_or(0)
}

/// 해당 좌표가 있는 모니터의 핸들. `monitor_index`와 함께 쓰면 목록을 다시 구하지 않고 번호를 찾을 수 있다.
pub fn monitor_handle_at(x: i32, y: i32) -> isize {
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) as isize }
}

/// `monitor_handle_at`으로 얻은 핸들의 `list` 안 번호(0부터). 없으면 0.
pub fn monitor_index(list: &[Monitor], handle: isize) -> usize {
    index_of(list, handle as HMONITOR)
}

/// 해당 좌표가 있는 모니터의 `monitors()` 안 번호(0부터).
pub fn monitor_at(list: &[Monitor], x: i32, y: i32) -> usize {
    monitor_index(list, monitor_handle_at(x, y))
}

/// 창이 놓인 모니터의 번호(0부터).
pub fn monitor_of(list: &[Monitor], h: H) -> usize {
    index_of(list, unsafe {
        MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONEAREST)
    })
}

/// 템플릿이 적용될 모니터 번호(0부터). 지정한 모니터가 지금 연결되어 있으면 그곳, 아니면 `fallback`.
pub fn target_monitor(tpl: &Template, fallback: usize, count: usize) -> usize {
    match tpl.monitor {
        Some(n) if n >= 1 && n as usize <= count => n as usize - 1,
        _ => fallback,
    }
}

/// 비율 영역을 화면 좌표로 바꾼다. 바깥 여백과 영역 사이 간격이 모두 정확히 `gap`이 된다(홀수여도).
/// 비율 경계 f의 기준점을 `work.l + round(f × (너비 - gap))`로 두고, 영역은 앞 경계의 기준점 + gap에서 시작해
/// 뒤 경계의 기준점에서 끝난다. 그래서 왼쪽 여백 = gap, 오른쪽 여백 = 너비 - (너비 - gap) = gap, 사이 간격 = gap이다.
pub fn zone_rects(work: &R, zones: &[Zone], gap: i32) -> Vec<R> {
    // Keep space for even the narrowest zone on small work areas.
    let mut gap = gap.clamp(0, crate::config::MAX_GAP);
    for z in zones {
        for (len, fraction) in [(work.w(), z.w), (work.h(), z.h)] {
            let limit = ((len as f64 * fraction - 1.0) / (1.0 + fraction)).floor() as i32;
            gap = gap.min(limit.max(0));
        }
    }
    let (aw, ah) = ((work.w() - gap) as f64, (work.h() - gap) as f64);
    let x = |f: f64| work.l + (f * aw).round() as i32;
    let y = |f: f64| work.t + (f * ah).round() as i32;
    zones
        .iter()
        .map(|z| R {
            l: x(z.x) + gap,
            t: y(z.y) + gap,
            r: x(z.x + z.w),
            b: y(z.y + z.h),
        })
        .collect()
}

/// 커서가 올라간 영역. 겹치면 더 작은 영역을 고른다.
/// 간격 위에서도 잡히도록 `rects`에는 간격 없는 영역(`zone_rects(work, zones, 0)`)을 넘긴다.
pub fn hit_index(rects: &[R], x: i32, y: i32) -> Option<usize> {
    rects
        .iter()
        .enumerate()
        .filter(|(_, r)| r.contains(x, y))
        .min_by_key(|(_, r)| r.w() as i64 * r.h() as i64)
        .map(|(i, _)| i)
}

fn tolerance(zone: &R) -> i32 {
    let mon = monitor_handle_at(zone.l + zone.w() / 2, zone.t + zone.h() / 2);
    let (mut dpi, mut y) = (0, 0);
    if unsafe { GetDpiForMonitor(mon as HMONITOR, MDT_EFFECTIVE_DPI, &mut dpi, &mut y) } != 0
        || dpi == 0
    {
        return 24;
    }
    ((24 * dpi + 48) / 96) as i32
}

/// 창(`frame`)이 영역에 "배치되어 있다"고 볼 수 있는지. 크기 조절이 되는 창은 네 변이 모두 영역과 거의 같아야 하고,
/// 크기가 고정된 창은 `place`가 놓는 자리(영역 가운데)에 있어야 한다.
pub fn sits_in(frame: &R, zone: &R, resizable: bool) -> bool {
    let tol = tolerance(zone);
    let near = |a: i32, b: i32| (a - b).abs() <= tol;
    if resizable {
        near(frame.l, zone.l)
            && near(frame.t, zone.t)
            && near(frame.r, zone.r)
            && near(frame.b, zone.b)
    } else {
        let (x, y) = fixed_origin(zone, frame.w(), frame.h());
        near(frame.l, x) && near(frame.t, y)
    }
}

/// 자동 크기 IconDock은 영역의 왼쪽 위를 기준으로 배치하고 내용에 맞춰 크기만 바뀐다.
fn dock_sits_in(frame: &R, zone: &R) -> bool {
    let tol = tolerance(zone);
    (frame.l - zone.l).abs() <= tol
        && (frame.t - zone.t).abs() <= tol
        && frame.r <= zone.r + tol
        && frame.b <= zone.b + tol
}

/// 지금 이 영역에 배치되어 있는 창(가장 위에 있는 것). `skip`에 든 창은 건너뛴다.
#[cfg(test)]
pub fn window_in_zone(zone: &R, skip: &[H]) -> Option<H> {
    window_in_snapshot(&app_windows(), zone, skip)
}

pub fn window_in_snapshot(windows: &[H], zone: &R, skip: &[H]) -> Option<H> {
    windows.iter().copied().find(|&h| {
        if skip.contains(&h) || unsafe { IsIconic(hwnd(h)) } != 0 {
            return false;
        }
        let frame = visible_frame(h).1;
        if auto_sized_icon_dock(h) {
            dock_sits_in(&frame, zone)
        } else {
            sits_in(&frame, zone, is_resizable(h))
        }
    })
}

pub fn capture_path(h: H, me: Option<&str>) -> Option<String> {
    let path = exe_path(h)?;
    let key = path.to_lowercase();
    if key.ends_with("\\applicationframehost.exe") || me == Some(&key) {
        return None;
    }
    Some(stable_store_path(path, &key))
}

fn stable_store_path(path: String, key: &str) -> String {
    if key.contains("\\windowsapps\\microsoft.windowsterminal")
        && key.ends_with("\\windowsterminal.exe")
    {
        if let Some(alias) = std::env::var_os("LOCALAPPDATA")
            .map(|d| std::path::PathBuf::from(d).join("Microsoft\\WindowsApps\\wt.exe"))
            .filter(|p| p.exists())
        {
            return alias.to_string_lossy().into_owned();
        }
    }
    path
}

pub fn window_rect(h: H) -> R {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetWindowRect(hwnd(h), &mut r) };
    r.into()
}

/// 실제로 보이는 프레임. 창 rect에는 보이지 않는 크기 조절 테두리가 포함되어 있다.
fn frame_rect(h: H) -> Option<R> {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd(h),
            9,
            &mut r as *mut RECT as *mut c_void,
            std::mem::size_of::<RECT>() as u32,
        )
    };
    (hr == 0).then(|| r.into())
}

// DWM can return a frame from before a restore or a monitor transition.
fn checked_frame(wr: R, fr: R) -> R {
    let margins = [
        fr.l.saturating_sub(wr.l),
        fr.t.saturating_sub(wr.t),
        wr.r.saturating_sub(fr.r),
        wr.b.saturating_sub(fr.b),
    ];
    if fr.l < fr.r && fr.t < fr.b && margins.into_iter().all(|v| (0..=64).contains(&v)) {
        fr
    } else {
        wr
    }
}

fn visible_frame(h: H) -> (R, R) {
    let wr = window_rect(h);
    (wr, frame_rect(h).map_or(wr, |fr| checked_frame(wr, fr)))
}

unsafe fn restore_for_placement(h: HWND) -> Result<(), u32> {
    if IsHungAppWindow(h) != 0 {
        return Err(ERROR_TIMEOUT);
    }
    let restored = || IsIconic(h) == 0 && IsZoomed(h) == 0;
    if restored() {
        return Ok(());
    }
    let mut placement: WINDOWPLACEMENT = std::mem::zeroed();
    placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
    if GetWindowPlacement(h, &mut placement) == 0 {
        return Err(GetLastError());
    }
    placement.showCmd = SW_SHOWNOACTIVATE as u32;
    placement.flags = WPF_ASYNCWINDOWPLACEMENT;
    if SetWindowPlacement(h, &placement) == 0 {
        return Err(GetLastError());
    }
    // The restore may have been posted to another GUI queue. Never resize a minimized rect.
    for _ in 0..10 {
        if restored() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    if restored() {
        Ok(())
    } else {
        Err(ERROR_TIMEOUT)
    }
}

unsafe fn prepare_dock(h: HWND, target: &R, automatic: bool) -> Result<(), u32> {
    static FIT: OnceLock<u32> = OnceLock::new();
    static PREPARE: OnceLock<u32> = OnceLock::new();
    let (message, width, height) = if automatic {
        (
            *FIT.get_or_init(|| RegisterWindowMessageW(w!("IconDock.FitZone.v1"))),
            target.w() as usize,
            target.h() as isize,
        )
    } else {
        (
            *PREPARE.get_or_init(|| RegisterWindowMessageW(w!("IconDock.PrepareZone.v1"))),
            0,
            0,
        )
    };
    if message == 0 {
        return Err(ERROR_NOT_SUPPORTED);
    }
    let mut ready = 0;
    SetLastError(0);
    if SendMessageTimeoutW(h, message, width, height, SMTO_ABORTIFHUNG, 500, &mut ready) == 0 {
        return Err(match GetLastError() {
            ERROR_ACCESS_DENIED => ERROR_ACCESS_DENIED,
            0 => ERROR_TIMEOUT,
            err => err,
        });
    }
    if ready != 1 {
        return Err(ERROR_NOT_SUPPORTED);
    }
    Ok(())
}

/// Move the visible frame without activating a background window.
pub fn place(h: H, target: &R, raise: bool) -> Result<(), u32> {
    if target.w() <= 0 || target.h() <= 0 {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let flags = SWP_NOACTIVATE | if raise { 0 } else { SWP_NOZORDER };
    let set_pos = |x, y, w, height, flags| unsafe {
        if SetWindowPos(hwnd(h), HWND_TOP, x, y, w, height, flags) == 0 {
            Err(GetLastError())
        } else {
            Ok(())
        }
    };
    unsafe {
        let dock = is_icon_dock(h);
        let automatic = dock && auto_sized_icon_dock(h);
        if dock {
            // Verify the marker before moving even an auto-sized tool window.
            prepare_dock(hwnd(h), target, automatic)?;
        }
        restore_for_placement(hwnd(h))?;
        let resize = is_resizable(h);
        for _ in 0..2 {
            let (wr, fr) = visible_frame(h);
            let (ml, mt) = (fr.l - wr.l, fr.t - wr.t);
            if resize {
                if fr == *target {
                    break;
                }
                let (mr, mb) = (wr.r - fr.r, wr.b - fr.b);
                set_pos(
                    target.l - ml,
                    target.t - mt,
                    target.w() + ml + mr,
                    target.h() + mt + mb,
                    flags,
                )?;
            } else {
                let (x, y) = if automatic {
                    (target.l, target.t)
                } else {
                    fixed_origin(target, fr.w(), fr.h())
                };
                if (fr.l, fr.t) == (x, y) {
                    break;
                }
                let dpi = GetDpiForWindow(hwnd(h));
                set_pos(x - ml, y - mt, 0, 0, flags | SWP_NOSIZE)?;
                if automatic && dpi != GetDpiForWindow(hwnd(h)) {
                    prepare_dock(hwnd(h), target, true)?;
                }
            }
        }
    }
    Ok(())
}

/// HKCU/HKLM 아래 DWORD 값. 없으면 None.
fn reg_dword(
    root: windows_sys::Win32::System::Registry::HKEY,
    key: &str,
    value: &str,
) -> Option<u32> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_DWORD};
    let (k, v) = (wide(key), wide(value));
    let mut data = 0u32;
    let mut size = 4u32;
    let rc = unsafe {
        RegGetValueW(
            root,
            k.as_ptr(),
            v.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut data as *mut u32 as *mut c_void,
            &mut size,
        )
    };
    (rc == 0).then_some(data)
}

/// Windows 설정의 "앱 모드"가 밝은 테마인지. 값이 없으면(옛 Windows) 밝은 테마로 본다.
pub fn apps_use_light_theme() -> bool {
    use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;
    reg_dword(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    )
    .is_none_or(|v| v != 0)
}

/// Windows 빌드 번호(예: 22631). 매니페스트가 없어도 정확하도록 레지스트리에서 읽는다. 모르면 0.
fn os_build() -> u32 {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let (k, v) = (
        wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
        wide("CurrentBuildNumber"),
    );
    let mut buf = [0u16; 32];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            k.as_ptr(),
            v.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut c_void,
            &mut size,
        )
    };
    if rc != 0 {
        return 0;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
        .trim()
        .parse()
        .unwrap_or(0)
}

/// 트레이 팝업 메뉴가 Windows 다크 모드를 따르게 한다(uxtheme의 이름 없는 함수:
/// 135 = SetPreferredAppMode(AllowDark), 136 = FlushMenuThemes). Windows 10 1903(18362) 이상에서만 부른다 —
/// 그보다 옛 버전에서는 같은 번호가 다른 함수라 부르면 안 된다. 함수가 없으면 조용히 넘어간다(밝은 메뉴 그대로).
pub fn allow_dark_menus() {
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };
    type Flush = unsafe extern "system" fn();
    static FLUSH: OnceLock<Option<Flush>> = OnceLock::new();
    let flush = FLUSH.get_or_init(|| unsafe {
        if os_build() < 18362 {
            return None;
        }
        // Keep this module loaded for the lifetime of the function pointer.
        let lib = LoadLibraryExW(
            w!("uxtheme.dll"),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if lib.is_null() {
            return None;
        }
        let ordinal = |n: usize| GetProcAddress(lib, n as *const u8);
        let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(ordinal(135)?);
        let flush: Flush = std::mem::transmute(ordinal(136)?);
        set_mode(1);
        Some(flush)
    });
    if let Some(flush) = flush {
        unsafe { flush() };
    }
}

/// 창 모서리를 Windows 11 기본처럼 둥글게 한다(Windows 10에서는 아무 일도 없다).
pub fn round_corners(h: H) {
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    };
    let pref = DWMWCP_ROUND;
    unsafe {
        DwmSetWindowAttribute(
            hwnd(h),
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &pref as *const i32 as *const c_void,
            4,
        )
    };
}

/// 창 위쪽 크기 조절 띠의 두께(물리 픽셀). tao가 테두리 없는 창의 위쪽 가장자리를 HTTOP으로 판정하는 폭과 같다.
pub fn top_resize_border(h: H) -> u32 {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    unsafe { GetSystemMetricsForDpi(SM_CYFRAME, GetDpiForWindow(hwnd(h))).max(1) as u32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(x: f64, y: f64, w: f64, h: f64) -> Zone {
        Zone {
            x,
            y,
            w,
            h,
            app: None,
        }
    }

    #[test]
    fn stale_dwm_rects_are_ignored() {
        let wr = R {
            l: -50,
            t: -600,
            r: 500,
            b: 100,
        };
        let fr = R {
            l: -42,
            t: -600,
            r: 492,
            b: 92,
        };
        assert_eq!(checked_frame(wr, fr), fr);
        for invalid in [
            R { l: -51, ..fr },
            R { t: -535, ..fr },
            R { r: 501, ..fr },
            R { b: i32::MIN, ..fr },
            R { r: -42, ..fr },
        ] {
            assert_eq!(checked_frame(wr, invalid), wr);
        }
    }

    #[test]
    fn excessive_gaps_never_invert_small_zones() {
        let work = R {
            l: -200,
            t: 5,
            r: -100,
            b: 75,
        };
        let rects = zone_rects(
            &work,
            &[zone(0.0, 0.0, 0.1, 0.5), zone(0.1, 0.0, 0.9, 1.0)],
            i32::MAX,
        );
        assert!(rects
            .iter()
            .all(|r| r.w() > 0 && r.h() > 0 && r.l >= work.l && r.r <= work.r));
    }

    #[test]
    fn blank_override_and_expanded_executables_use_the_file_name() {
        let mut app = App {
            path: "%ComSpec%".into(),
            args: String::new(),
            exe: Some("   ".into()),
            title: Some("test".into()),
            reuse: true,
        };
        let expected = std::env::var("ComSpec").unwrap();
        let name = expected.rsplit('\\').next().unwrap();
        assert_eq!(program_rule(&app).as_deref(), Some(name));
        app.exe = Some(r"C:\folder\alt.exe".into());
        assert_eq!(program_rule(&app).as_deref(), Some("alt.exe"));
    }

    #[test]
    fn terminal_alias_matches_its_window_process() {
        // wt.exe로 지정해도 실제 창(WindowsTerminal.exe)을 찾는다. 반대 방향이나 남의 프로그램은 아니다.
        assert!(same_program("WindowsTerminal.exe", "wt.exe"));
        assert!(same_program("windowsterminal.exe", "WT"));
        assert!(same_program("Code.exe", "code"));
        assert!(!same_program("wt.exe", "WindowsTerminal.exe"));
        assert!(!same_program("cmd.exe", "wt.exe"));
    }

    #[test]
    fn outer_margin_and_spacing_are_exactly_the_gap_even_when_odd() {
        let work = R {
            l: 100,
            t: 50,
            r: 1100,
            b: 650,
        };
        let zones = [
            zone(0.0, 0.0, 0.5, 1.0),
            zone(0.5, 0.0, 0.5, 0.5),
            zone(0.5, 0.5, 0.5, 0.5),
        ];
        for gap in [0, 1, 7, 8, 9, 15] {
            let r = zone_rects(&work, &zones, gap);
            assert_eq!(
                (r[0].l - work.l, r[0].t - work.t, work.b - r[0].b),
                (gap, gap, gap),
                "gap {gap}"
            );
            assert_eq!(
                (
                    work.r - r[1].r,
                    r[1].t - work.t,
                    work.r - r[2].r,
                    work.b - r[2].b
                ),
                (gap, gap, gap, gap),
                "gap {gap}"
            );
            assert_eq!(r[1].l - r[0].r, gap, "가로 사이 gap {gap}");
            assert_eq!(r[2].t - r[1].b, gap, "세로 사이 gap {gap}");
        }
        // 짝수 간격은 예전 계산과 같은 결과다.
        assert_eq!(
            zone_rects(&work, &zones[..1], 8),
            [R {
                l: 108,
                t: 58,
                r: 596,
                b: 642
            }]
        );
        // 음수 간격은 0으로 본다.
        assert_eq!(
            zone_rects(&work, &zones[..1], -3),
            [R {
                l: 100,
                t: 50,
                r: 600,
                b: 650
            }]
        );
    }

    #[test]
    fn three_columns_with_an_odd_gap_have_equal_spacing() {
        let work = R {
            l: 0,
            t: 0,
            r: 1920,
            b: 1040,
        };
        let zones = [
            zone(0.0, 0.0, 0.25, 1.0),
            zone(0.25, 0.0, 0.5, 1.0),
            zone(0.75, 0.0, 0.25, 1.0),
        ];
        let r = zone_rects(&work, &zones, 5);
        assert_eq!(
            (r[0].l, r[1].l - r[0].r, r[2].l - r[1].r, work.r - r[2].r),
            (5, 5, 5, 5)
        );
    }

    #[test]
    fn windows_build_number_is_read_without_a_manifest() {
        // GetVersionEx와 달리 매니페스트 없이도 실제 빌드가 나와야 다크 메뉴 판단(18362 이상)이 맞다.
        assert!(os_build() >= 10240, "{}", os_build());
    }

    #[test]
    fn the_smaller_of_overlapping_zones_is_hit() {
        let rects = [
            R {
                l: 0,
                t: 0,
                r: 100,
                b: 100,
            },
            R {
                l: 50,
                t: 50,
                r: 100,
                b: 100,
            },
        ];
        assert_eq!(hit_index(&rects, 10, 10), Some(0));
        assert_eq!(hit_index(&rects, 60, 60), Some(1));
        assert_eq!(hit_index(&rects, 100, 100), None);
    }
}

#[cfg(test)]
#[path = "icondock_tests.rs"]
mod icondock_tests;
