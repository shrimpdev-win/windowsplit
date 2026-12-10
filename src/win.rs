//! 창 열거·식별·배치를 위한 Win32 도우미.

use crate::config::{App, Template, Zone};
use std::ffi::c_void;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// 스레드 간에 넘길 수 있도록 정수로 보관하는 창 핸들.
pub type H = isize;

pub fn hwnd(h: H) -> HWND {
    h as HWND
}

#[derive(Clone, Copy, PartialEq, Debug)]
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

fn class(h: H) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd(h), buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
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
    unsafe { GetPropW(hwnd(h), wide("IconDock.ZoneWindow.v1").as_ptr()) as usize == 1 }
}

fn auto_sized_icon_dock(h: H) -> bool {
    is_icon_dock(h)
        && unsafe { GetPropW(hwnd(h), wide("IconDock.AutoSize.v1").as_ptr()) as usize == 1 }
}

pub fn is_icon_dock_path(path: &str) -> bool {
    path.trim_matches('"')
        .rsplit(['\\', '/'])
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("IconDock.exe"))
}

/// 일반 앱 창 또는 영역 배치에 참여한 IconDock 그룹인지.
pub fn is_app_window(h: H) -> bool {
    unsafe {
        if IsWindowVisible(hwnd(h)) == 0 || cloaked(h) {
            return false;
        }
        if GetWindowLongW(hwnd(h), GWL_STYLE) as u32 & WS_CHILD != 0 {
            return false;
        }
        if !is_icon_dock(h) {
            if !GetWindow(hwnd(h), GW_OWNER).is_null() {
                return false;
            }
            if GetWindowLongW(hwnd(h), GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 {
                return false;
            }
        }
    }
    if title(h).is_empty() {
        return false;
    }
    !matches!(
        class(h).as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    )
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
        let list = &mut *(l as *mut Vec<H>);
        if is_app_window(h as H) {
            list.push(h as H);
        }
        1
    }
    let mut list: Vec<H> = Vec::new();
    unsafe { EnumWindows(Some(cb), &mut list as *mut Vec<H> as LPARAM) };
    list
}

fn strip_exe(s: &str) -> String {
    let s = s.to_lowercase();
    s.strip_suffix(".exe").map(str::to_string).unwrap_or(s)
}

/// 창을 가려낼 프로세스 이름. `match`가 있으면 그것, 없으면 path의 파일 이름.
/// 단, path가 실행 파일이 아니고(문서, URL, 스토어 앱) 제목 조건이 따로 있으면 프로세스는 따지지 않는다(None).
pub fn program_rule(app: &App) -> Option<String> {
    if let Some(e) = &app.exe {
        return Some(e.clone());
    }
    let file = app
        .path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim_matches('"')
        .to_string();
    if app.title.is_some() && !file.to_lowercase().ends_with(".exe") {
        return None;
    }
    Some(file)
}

/// 실행 별칭과 실제 창 프로세스가 다른 프로그램(별칭, 창 프로세스). `wt.exe`로 띄운 Windows 터미널의 창은
/// `WindowsTerminal.exe`가 갖는다. 이 짝이 없으면 앱 묶음이 창을 못 찾아 "창을 찾지 못함"으로 끝난다.
const EXE_ALIASES: [(&str, &str); 1] = [("wt", "windowsterminal")];

/// 창 프로세스 이름 `actual`이 지정한 프로세스 `rule`과 같은 프로그램인지(대소문자·".exe" 무시, 별칭 포함).
pub fn same_program(actual: &str, rule: &str) -> bool {
    let (a, r) = (strip_exe(actual), strip_exe(rule));
    a == r
        || EXE_ALIASES
            .iter()
            .any(|&(alias, real)| r == alias && a == real)
}

/// 창의 프로세스가 앱 지정과 맞는지(프로세스 조건이 없으면 항상 참).
pub fn program_ok(h: H, app: &App) -> bool {
    match program_rule(app) {
        Some(e) => exe_name(h).is_some_and(|actual| same_program(&actual, &e)),
        None => true,
    }
}

/// 창 제목에 지정한 글자가 들어 있는지(제목 조건이 없으면 항상 참).
pub fn title_ok(h: H, app: &App) -> bool {
    match &app.title {
        // 그룹 이름은 정확히 비교한다. "작업"이 "작업 자료" 그룹까지 잡으면 안 된다.
        Some(t) if is_icon_dock(h) => title(h).to_lowercase() == t.to_lowercase(),
        Some(t) => title(h).to_lowercase().contains(&t.to_lowercase()),
        None => true,
    }
}

/// 이미 떠 있는 창이 앱 지정과 일치하는지: 프로세스와 제목 조건을 모두 만족해야 한다.
/// (제목만 보고 고르면 같은 글자가 들어간 엉뚱한 프로그램 창을 집어 오게 된다.)
pub fn matches(h: H, app: &App) -> bool {
    program_ok(h, app) && title_ok(h, app)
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
        let m = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST) };
        list.push(Monitor {
            handle: m as isize,
            name: String::new(),
            work: work_area(m),
            bounds: work_area(m),
            primary: true,
        });
    }
    list.sort_by_key(|m| (!m.primary, m.bounds.l, m.bounds.t));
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
    let gap = gap.max(0);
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

/// 창(`frame`)이 영역에 "배치되어 있다"고 볼 수 있는지. 크기 조절이 되는 창은 네 변이 모두 영역과 거의 같아야 하고,
/// 크기가 고정된 창은 `place`가 놓는 자리(영역 가운데)에 있어야 한다.
pub fn sits_in(frame: &R, zone: &R, resizable: bool) -> bool {
    const TOLERANCE: i32 = 24;
    let near = |a: i32, b: i32| (a - b).abs() <= TOLERANCE;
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
    const TOLERANCE: i32 = 24;
    (frame.l - zone.l).abs() <= TOLERANCE
        && (frame.t - zone.t).abs() <= TOLERANCE
        && frame.r <= zone.r + TOLERANCE
        && frame.b <= zone.b + TOLERANCE
}

/// 지금 이 영역에 배치되어 있는 창(가장 위에 있는 것). `skip`에 든 창은 건너뛴다.
pub fn window_in_zone(zone: &R, skip: &[H]) -> Option<H> {
    app_windows().into_iter().find(|h| {
        let frame = frame_rect(*h).unwrap_or_else(|| window_rect(*h));
        !skip.contains(h)
            && unsafe { IsIconic(hwnd(*h)) } == 0
            && if auto_sized_icon_dock(*h) {
                dock_sits_in(&frame, zone)
            } else {
                sits_in(&frame, zone, is_resizable(*h))
            }
    })
}

fn window_rect(h: H) -> R {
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

/// 창의 "보이는" 테두리가 `target`에 정확히 맞도록 배치한다.
/// Windows가 이동을 거부하면 그 오류 코드를 돌려준다(관리자 권한으로 뜬 창은 ERROR_ACCESS_DENIED).
pub fn place(h: H, target: &R, raise: bool) -> Result<(), u32> {
    if target.w() <= 0 || target.h() <= 0 {
        return Ok(());
    }
    let set_pos = |x: i32, y: i32, w: i32, height: i32, flags| unsafe {
        if SetWindowPos(hwnd(h), HWND_TOP, x, y, w, height, flags) == 0 {
            Err(GetLastError())
        } else {
            Ok(())
        }
    };
    unsafe {
        if is_icon_dock(h) {
            // 새 IconDock은 내용 전체를 비율 축소한 뒤 위치만 배치한다. 자동 크기를 해제하지 않는다.
            // 이전 버전과의 호환 메시지는 해당 버전에서만 사용한다.
            let automatic = auto_sized_icon_dock(h);
            let message = RegisterWindowMessageW(
                wide(if automatic {
                    "IconDock.FitZone.v1"
                } else {
                    "IconDock.PrepareZone.v1"
                })
                .as_ptr(),
            );
            let (width, height) = if automatic {
                (target.w() as usize, target.h() as isize)
            } else {
                (0, 0)
            };
            let mut ready = 0usize;
            if message == 0
                || SendMessageTimeoutW(
                    hwnd(h),
                    message,
                    width,
                    height,
                    SMTO_ABORTIFHUNG,
                    500,
                    &mut ready,
                ) == 0
                || ready != 1
            {
                return Ok(());
            }
        }
        if IsIconic(hwnd(h)) != 0 || IsZoomed(hwnd(h)) != 0 {
            ShowWindow(hwnd(h), SW_RESTORE);
        }
        let flags = SWP_NOACTIVATE | if raise { 0 } else { SWP_NOZORDER };
        if !is_resizable(h) {
            // 크기가 고정된 창: 크기는 그대로 두고 영역 안으로 위치만 옮긴다.
            // 다른 배율의 모니터로 넘어가면 창이 스스로 크기를 바꾸므로 한 번 더 맞춘다.
            for _ in 0..2 {
                let wr = window_rect(h);
                let fr = frame_rect(h).unwrap_or(wr);
                let (x, y) = if auto_sized_icon_dock(h) {
                    (target.l, target.t)
                } else {
                    fixed_origin(target, fr.w(), fr.h())
                };
                if (fr.l, fr.t) == (x, y) {
                    break;
                }
                set_pos(
                    x - (fr.l - wr.l),
                    y - (fr.t - wr.t),
                    0,
                    0,
                    flags | SWP_NOSIZE,
                )?;
            }
            return Ok(());
        }
        // 모니터마다 배율이 다르면 이동 후 테두리 두께가 바뀌므로 한 번 더 맞춘다.
        for _ in 0..2 {
            let wr = window_rect(h);
            let fr = frame_rect(h).unwrap_or(wr);
            if fr == *target {
                break;
            }
            let (ml, mt, mr, mb) = (fr.l - wr.l, fr.t - wr.t, wr.r - fr.r, wr.b - fr.b);
            set_pos(
                target.l - ml,
                target.t - mt,
                target.w() + ml + mr,
                target.h() + mt + mb,
                flags,
            )?;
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
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    if os_build() < 18362 {
        return;
    }
    unsafe {
        let lib = LoadLibraryW(wide("uxtheme.dll").as_ptr());
        if lib.is_null() {
            return;
        }
        let ordinal = |n: usize| GetProcAddress(lib, n as *const u8);
        if let (Some(set_mode), Some(flush)) = (ordinal(135), ordinal(136)) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            set_mode(1); // AllowDark: 시스템이 다크 모드일 때만 어둡게
            flush();
        }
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
