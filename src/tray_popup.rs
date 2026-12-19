//! 모던 Windows 11 Fluent 스타일 네이티브 트레이 팝오버 창.
//! WebView2 없이 32비트 DIB + SDF 안티앨리어싱 + ClearType GDI 텍스트 + DWM 둥근 모서리로
//! 즉시(<5ms) 열리고 유휴 메모리를 거의 쓰지 않는다.

use crate::config::{DragMode, DRAG_ALT, DRAG_CTRL, DRAG_SHIFT};
use crate::lang::M;
use crate::win::{hwnd, wide, H, R};
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject,
    DrawTextW, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, SelectObject,
    SetBkMode, SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY,
    DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    FW_MEDIUM, FW_NORMAL, FW_SEMIBOLD, HBITMAP, HDC, HFONT, HGDIOBJ, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IsWindow, IsWindowVisible, LoadCursorW,
    RegisterClassW, SetCursor, SetForegroundWindow, SetWindowPos, ShowWindow, CS_DROPSHADOW,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE,
    SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WNDCLASSW, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

const WM_MOUSELEAVE: u32 = 0x02A3;

const POPUP_CLASS: &str = "WinSplitTrayPopup";
const POPUP_WIDTH: i32 = 348;
const OUTER_PAD: i32 = 12;
const CARD_RADIUS: i32 = 10;
const PILL_RADIUS: i32 = 7;
const SECTION_GAP: i32 = 8;

/// 팝오버에 표시할 모니터별 템플릿 스냅샷.
#[derive(Clone, Debug)]
pub struct MonitorItem {
    pub active: usize,
    pub templates: Vec<(usize, String)>,
}

/// 팝오버 전체 렌더링에 필요한 상태 스냅샷.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub monitors: Vec<MonitorItem>,
    pub autostart: bool,
    pub launch_on_start: bool,
    pub drag_mode: DragMode,
    /// 설정된 언어 번호(lang::CODES 인덱스). "auto"(시스템 언어)면 None.
    pub chosen_language: Option<usize>,
    /// 현재 실제 적용된 표시 언어 번호(0=ko, 1=en, 2=zh, 3=ja).
    pub active_language: usize,
    pub dark: bool,
    pub version: &'static str,
}

/// 사용자가 팝오버에서 클릭한 동작.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    ToggleMonitor(usize),
    Activate(usize, String),
    Launch(usize),
    Capture(usize),
    SetDragMode(DragMode),
    ToggleAutostart,
    ToggleLaunchOnStart,
    SetLanguage(&'static str),
    EditTemplates,
    Exit,
}

type Provider = fn() -> Snapshot;
type Handler = fn(Action);

static HOOKS: OnceLock<(Provider, Handler)> = OnceLock::new();

struct PopupState {
    hwnd: H,
    visible: bool,
    dpi: u32,
    anchor: (i32, i32),
    work: R,
    /// 아래쪽 작업 표시줄 위에 떠 있는지(아코디언 펼침 시 아래 변을 고정).
    anchor_bottom: Option<i32>,
    expanded_monitor: Option<usize>,
    snapshot: Option<Snapshot>,
    layout: Layout,
    hover: Option<usize>,
    pressed: Option<usize>,
    tracking_mouse: bool,
    last_dismiss: Option<Instant>,
    canvas: Option<Canvas>,
}

impl Default for PopupState {
    fn default() -> Self {
        Self {
            hwnd: 0,
            visible: false,
            dpi: 96,
            anchor: (0, 0),
            work: R {
                l: 0,
                t: 0,
                r: 1920,
                b: 1040,
            },
            anchor_bottom: None,
            expanded_monitor: None,
            snapshot: None,
            layout: Layout::default(),
            hover: None,
            pressed: None,
            tracking_mouse: false,
            last_dismiss: None,
            canvas: None,
        }
    }
}

thread_local! {
    static POPUP: RefCell<PopupState> = RefCell::new(PopupState::default());
}

/// 팝오버 창을 미리 숨겨진 상태로 만들고 콜백을 등록한다.
pub fn init(inst: HINSTANCE, provider: Provider, handler: Handler) {
    let _ = HOOKS.set((provider, handler));
    let class = wide(POPUP_CLASS);
    let h = unsafe {
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.style = CS_DROPSHADOW;
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = inst;
        wc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            inst,
            std::ptr::null(),
        ) as H
    };
    POPUP.with(|cell| {
        cell.borrow_mut().hwnd = h;
    });
}

/// 트레이 아이콘 클릭 시 팝오버를 토글한다.
pub fn toggle(anchor: (i32, i32)) {
    let should_show = POPUP.with(|cell| {
        let mut st = cell.borrow_mut();
        if st.hwnd == 0 {
            return false;
        }
        if st.visible || unsafe { IsWindowVisible(hwnd(st.hwnd)) } != 0 {
            drop(st);
            hide();
            return false;
        }
        // 방금 팝오버 바깥(트레이 아이콘)을 눌러 닫힌 직후면 다시 열지 않는다.
        if st
            .last_dismiss
            .is_some_and(|t| t.elapsed() < Duration::from_millis(220))
        {
            st.last_dismiss = None;
            return false;
        }
        true
    });
    if should_show {
        open(anchor);
    }
}

/// 팝오버가 열려 있으면 최신 설정·테마·모니터 상태로 즉시 다시 그린다.
pub fn refresh_if_open() {
    let open_now = POPUP.with(|cell| cell.borrow().visible);
    if !open_now {
        return;
    }
    let Some((provider, _)) = HOOKS.get() else {
        return;
    };
    let snap = provider();
    apply_snapshot(snap, false);
}

pub fn hide() {
    let h = POPUP.with(|cell| {
        let mut st = cell.borrow_mut();
        st.visible = false;
        st.hover = None;
        st.pressed = None;
        st.tracking_mouse = false;
        st.last_dismiss = Some(Instant::now());
        // 숨긴 동안 비트맵 버퍼를 비워 유휴 메모리를 0으로 유지한다.
        st.canvas = None;
        st.hwnd
    });
    if h != 0 && unsafe { IsWindow(hwnd(h)) } != 0 {
        unsafe { ShowWindow(hwnd(h), SW_HIDE) };
    }
}

pub fn destroy() {
    let h = POPUP.with(|cell| {
        let mut st = cell.borrow_mut();
        st.visible = false;
        st.canvas = None;
        std::mem::take(&mut st.hwnd)
    });
    if h != 0 && unsafe { IsWindow(hwnd(h)) } != 0 {
        unsafe { DestroyWindow(hwnd(h)) };
    }
}

fn open(anchor: (i32, i32)) {
    let Some((provider, _)) = HOOKS.get() else {
        return;
    };
    let snap = provider();
    let (work, dpi) = monitor_work_and_dpi(anchor);
    POPUP.with(|cell| {
        let mut st = cell.borrow_mut();
        st.anchor = anchor;
        st.work = work;
        st.dpi = dpi;
        st.anchor_bottom = None;
        st.expanded_monitor = None;
        st.hover = None;
        st.pressed = None;
        st.tracking_mouse = false;
    });
    apply_snapshot(snap, true);
}

fn apply_snapshot(snap: Snapshot, initial_open: bool) {
    let (h, rect, dark) = POPUP.with(|cell| {
        let mut st = cell.borrow_mut();
        if st.hwnd == 0 {
            return (
                0,
                R {
                    l: 0,
                    t: 0,
                    r: 0,
                    b: 0,
                },
                snap.dark,
            );
        }
        if st
            .expanded_monitor
            .is_some_and(|m| m >= snap.monitors.len())
        {
            st.expanded_monitor = None;
        }
        let dpi = st.dpi;
        let layout = compute_layout(&snap, st.expanded_monitor, dpi);
        let margin = sc(8, dpi);
        let w = layout.width;
        let h_px = layout.height;
        let work = st.work;
        let (ax, ay) = st.anchor;
        let max_l = (work.r - w - margin).max(work.l + margin);
        let l = (ax - w / 2).clamp(work.l + margin, max_l);
        let max_t = (work.b - h_px - margin).max(work.t + margin);
        let t = if let Some(bottom) = st.anchor_bottom {
            (bottom - h_px).clamp(work.t + margin, max_t)
        } else {
            let prefer_above = ay > (work.t + work.b) / 2;
            let raw_t = if prefer_above {
                ay - h_px - sc(10, dpi)
            } else {
                ay + sc(10, dpi)
            };
            let clamped = raw_t.clamp(work.t + margin, max_t);
            if prefer_above {
                st.anchor_bottom = Some(clamped + h_px);
            }
            clamped
        };
        let dark = snap.dark;
        st.snapshot = Some(snap);
        st.layout = layout;
        st.hover = None;
        st.pressed = None;
        st.visible = true;
        render_into_state(&mut st);
        (
            st.hwnd,
            R {
                l,
                t,
                r: l + w,
                b: t + h_px,
            },
            dark,
        )
    });
    if h == 0 {
        return;
    }
    unsafe {
        apply_dwm_chrome(hwnd(h), dark);
        let flags = if initial_open {
            SWP_SHOWWINDOW
        } else {
            SWP_NOACTIVATE | SWP_NOZORDER
        };
        SetWindowPos(
            hwnd(h),
            HWND_TOPMOST,
            rect.l,
            rect.t,
            rect.w(),
            rect.h(),
            flags,
        );
        if initial_open {
            ShowWindow(hwnd(h), SW_SHOW);
            SetForegroundWindow(hwnd(h));
        }
        InvalidateRect(hwnd(h), std::ptr::null(), 0);
    }
}

unsafe fn apply_dwm_chrome(h: HWND, dark: bool) {
    let pref = DWMWCP_ROUND;
    DwmSetWindowAttribute(
        h,
        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
        &pref as *const i32 as *const c_void,
        4,
    );
    let dark_val: i32 = i32::from(dark);
    DwmSetWindowAttribute(
        h,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        &dark_val as *const i32 as *const c_void,
        4,
    );
    // DWMWA_BORDER_COLOR는 COLORREF(0x00BBGGRR) 형식.
    let border_rgb = if dark {
        [0x3E, 0x42, 0x4E]
    } else {
        [0xD4, 0xD8, 0xE2]
    };
    let colorref =
        (border_rgb[2] as u32) << 16 | (border_rgb[1] as u32) << 8 | (border_rgb[0] as u32);
    DwmSetWindowAttribute(
        h,
        DWMWA_BORDER_COLOR as u32,
        &colorref as *const u32 as *const c_void,
        4,
    );
}

fn monitor_work_and_dpi((x, y): (i32, i32)) -> (R, u32) {
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let work = if GetMonitorInfoW(mon, &mut mi) != 0 {
            mi.rcWork.into()
        } else {
            R {
                l: 0,
                t: 0,
                r: 1920,
                b: 1040,
            }
        };
        let (mut dpi, mut unused) = (0u32, 0u32);
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused) != 0 || dpi == 0 {
            dpi = 96;
        }
        (work, dpi)
    }
}

// ───────────────────────── 창 메시지 처리 ─────────────────────────

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    crate::guarded(0, || handle_message(h, msg, wp, lp))
}

unsafe fn handle_message(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            POPUP.with(|cell| {
                let st = cell.borrow();
                if let Some(canvas) = &st.canvas {
                    BitBlt(dc, 0, 0, canvas.w, canvas.h, canvas.dc, 0, 0, SRCCOPY);
                }
            });
            EndPaint(h, &ps);
            0
        }
        WM_ACTIVATE => {
            if (wp & 0xFFFF) as u32 == WA_INACTIVE {
                hide();
            }
            0
        }
        WM_KEYDOWN => {
            if wp == VK_ESCAPE as usize {
                hide();
            }
            0
        }
        WM_MOUSEMOVE => {
            let x = (lp as i32) << 16 >> 16;
            let y = (lp as i32) >> 16;
            let (changed, need_track) = POPUP.with(|cell| {
                let mut st = cell.borrow_mut();
                let need_track = !st.tracking_mouse;
                st.tracking_mouse = true;
                let next = st.layout.hit_test(x, y);
                if next != st.hover {
                    st.hover = next;
                    render_into_state(&mut st);
                    (true, need_track)
                } else {
                    (false, need_track)
                }
            });
            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
            }
            if changed {
                InvalidateRect(h, std::ptr::null(), 0);
            }
            0
        }
        WM_MOUSELEAVE => {
            let changed = POPUP.with(|cell| {
                let mut st = cell.borrow_mut();
                st.tracking_mouse = false;
                if st.hover.is_some() || st.pressed.is_some() {
                    st.hover = None;
                    st.pressed = None;
                    render_into_state(&mut st);
                    true
                } else {
                    false
                }
            });
            if changed {
                InvalidateRect(h, std::ptr::null(), 0);
            }
            0
        }
        WM_SETCURSOR => {
            let clickable = POPUP.with(|cell| cell.borrow().hover.is_some());
            SetCursor(LoadCursorW(
                std::ptr::null_mut(),
                if clickable { IDC_HAND } else { IDC_ARROW },
            ));
            1
        }
        WM_LBUTTONDOWN => {
            let x = (lp as i32) << 16 >> 16;
            let y = (lp as i32) >> 16;
            let changed = POPUP.with(|cell| {
                let mut st = cell.borrow_mut();
                let next = st.layout.hit_test(x, y);
                if next != st.pressed {
                    st.pressed = next;
                    render_into_state(&mut st);
                    true
                } else {
                    false
                }
            });
            if changed {
                InvalidateRect(h, std::ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            let x = (lp as i32) << 16 >> 16;
            let y = (lp as i32) >> 16;
            let clicked = POPUP.with(|cell| {
                let mut st = cell.borrow_mut();
                let target = st.layout.hit_test(x, y);
                let action = match (st.pressed.take(), target) {
                    (Some(p), Some(t)) if p == t => {
                        st.layout.items.get(t).map(|i| i.action.clone())
                    }
                    _ => None,
                };
                st.hover = target;
                render_into_state(&mut st);
                action
            });
            InvalidateRect(h, std::ptr::null(), 0);
            if let Some(action) = clicked {
                dispatch_action(action);
            }
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

fn dispatch_action(action: Action) {
    if let Action::ToggleMonitor(m) = action {
        let snap = POPUP.with(|cell| {
            let mut st = cell.borrow_mut();
            st.expanded_monitor = if st.expanded_monitor == Some(m) {
                None
            } else {
                Some(m)
            };
            st.snapshot.clone()
        });
        if let Some(snap) = snap {
            apply_snapshot(snap, false);
        }
        return;
    }

    let closes = matches!(
        action,
        Action::Launch(_) | Action::Capture(_) | Action::EditTemplates | Action::Exit
    );
    if closes {
        hide();
    }
    if let Some((provider, handler)) = HOOKS.get() {
        handler(action);
        if !closes {
            let still_open = POPUP.with(|cell| cell.borrow().visible);
            if still_open {
                apply_snapshot(provider(), false);
            }
        }
    }
}

// ───────────────────────── 레이아웃 계산 ─────────────────────────

#[derive(Clone, Debug)]
enum ItemKind {
    MonitorHeader {
        index: usize,
        active_name: String,
        expanded: bool,
    },
    TemplateRow {
        name: String,
        active: bool,
    },
    QuickButton {
        label: String,
        icon: QuickIcon,
    },
    DragPill {
        label: String,
        style: PillStyle,
        active: bool,
    },
    ToggleRow {
        label: String,
        on: bool,
    },
    LangSegment {
        label: String,
        active: bool,
    },
    PrimaryButton {
        label: String,
    },
    DangerButton {
        label: String,
    },
}

#[derive(Clone, Copy, Debug)]
enum QuickIcon {
    Launch,
    Capture,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PillStyle {
    Off,
    Always,
    Key,
}

#[derive(Clone, Debug)]
struct HitItem {
    rect: R,
    action: Action,
    kind: ItemKind,
}

#[derive(Default, Clone, Debug)]
struct Layout {
    width: i32,
    height: i32,
    header_rect: R,
    monitors_card: R,
    expanded_tray: Option<R>,
    drag_card: R,
    drag_header: R,
    drag_sep_x: i32,
    drag_sep_y: (i32, i32),
    drag_hint: R,
    options_card: R,
    options_div_y: i32,
    lang_card: R,
    lang_label: R,
    lang_track: R,
    dividers: Vec<(i32, i32, i32)>, // (l, r, y)
    items: Vec<HitItem>,
}

impl Layout {
    fn hit_test(&self, x: i32, y: i32) -> Option<usize> {
        self.items.iter().position(|i| i.rect.contains(x, y))
    }
}

fn sc(px: i32, dpi: u32) -> i32 {
    (px * dpi as i32 + 48) / 96
}

fn compute_layout(snap: &Snapshot, expanded_monitor: Option<usize>, dpi: u32) -> Layout {
    let s = |v: i32| sc(v, dpi);
    let width = s(POPUP_WIDTH);
    let pad = s(OUTER_PAD);
    let card_l = pad;
    let card_r = width - pad;
    let card_w = card_r - card_l;
    let gap = s(SECTION_GAP);
    let mut items = Vec::with_capacity(28);
    let mut dividers = Vec::new();
    let mut y = pad;

    // 1. 헤더
    let header_rect = R {
        l: card_l,
        t: y,
        r: card_r,
        b: y + s(28),
    };
    y = header_rect.b + gap;

    // 2. 모니터 & 템플릿 카드
    let mon_card_t = y;
    let mut cy = mon_card_t + s(6);
    let inner_l = card_l + s(6);
    let inner_r = card_r - s(6);
    let mut expanded_tray = None;

    if snap.monitors.len() <= 1 {
        if let Some(mon) = snap.monitors.first() {
            for (idx, name) in &mon.templates {
                let row = R {
                    l: inner_l,
                    t: cy,
                    r: inner_r,
                    b: cy + s(32),
                };
                items.push(HitItem {
                    rect: row,
                    action: Action::Activate(0, name.clone()),
                    kind: ItemKind::TemplateRow {
                        name: name.clone(),
                        active: *idx == mon.active,
                    },
                });
                cy = row.b + s(2);
            }
            cy += s(4);
            dividers.push((inner_l + s(4), inner_r - s(4), cy));
            cy += s(7);
            let btn_gap = s(6);
            let half = (inner_r - inner_l - btn_gap) / 2;
            let left_btn = R {
                l: inner_l,
                t: cy,
                r: inner_l + half,
                b: cy + s(30),
            };
            let right_btn = R {
                l: left_btn.r + btn_gap,
                t: cy,
                r: inner_r,
                b: cy + s(30),
            };
            items.push(HitItem {
                rect: left_btn,
                action: Action::Launch(0),
                kind: ItemKind::QuickButton {
                    label: M::MenuLaunchShort.text().into(),
                    icon: QuickIcon::Launch,
                },
            });
            items.push(HitItem {
                rect: right_btn,
                action: Action::Capture(0),
                kind: ItemKind::QuickButton {
                    label: M::MenuCaptureShort.text().into(),
                    icon: QuickIcon::Capture,
                },
            });
            cy = left_btn.b;
        }
    } else {
        for (m, mon) in snap.monitors.iter().enumerate() {
            if m > 0 {
                dividers.push((inner_l + s(6), inner_r - s(6), cy + s(2)));
                cy += s(5);
            }
            let active_name = mon
                .templates
                .iter()
                .find(|(i, _)| *i == mon.active)
                .map(|(_, n)| n.clone())
                .unwrap_or_default();
            let expanded = expanded_monitor == Some(m);
            let row = R {
                l: inner_l,
                t: cy,
                r: inner_r,
                b: cy + s(36),
            };
            items.push(HitItem {
                rect: row,
                action: Action::ToggleMonitor(m),
                kind: ItemKind::MonitorHeader {
                    index: m,
                    active_name,
                    expanded,
                },
            });
            cy = row.b;

            if expanded {
                cy += s(4);
                let tray_t = cy;
                let tray_l = inner_l + s(2);
                let tray_r = inner_r - s(2);
                let mut ty = tray_t + s(5);
                let tpl_l = tray_l + s(5);
                let tpl_r = tray_r - s(5);
                for (idx, name) in &mon.templates {
                    let trow = R {
                        l: tpl_l,
                        t: ty,
                        r: tpl_r,
                        b: ty + s(29),
                    };
                    items.push(HitItem {
                        rect: trow,
                        action: Action::Activate(m, name.clone()),
                        kind: ItemKind::TemplateRow {
                            name: name.clone(),
                            active: *idx == mon.active,
                        },
                    });
                    ty = trow.b + s(2);
                }
                ty += s(3);
                let btn_gap = s(6);
                let half = (tpl_r - tpl_l - btn_gap) / 2;
                let left_btn = R {
                    l: tpl_l,
                    t: ty,
                    r: tpl_l + half,
                    b: ty + s(28),
                };
                let right_btn = R {
                    l: left_btn.r + btn_gap,
                    t: ty,
                    r: tpl_r,
                    b: ty + s(28),
                };
                items.push(HitItem {
                    rect: left_btn,
                    action: Action::Launch(m),
                    kind: ItemKind::QuickButton {
                        label: M::MenuLaunchShort.text().into(),
                        icon: QuickIcon::Launch,
                    },
                });
                items.push(HitItem {
                    rect: right_btn,
                    action: Action::Capture(m),
                    kind: ItemKind::QuickButton {
                        label: M::MenuCaptureShort.text().into(),
                        icon: QuickIcon::Capture,
                    },
                });
                let tray_b = left_btn.b + s(6);
                expanded_tray = Some(R {
                    l: tray_l,
                    t: tray_t,
                    r: tray_r,
                    b: tray_b,
                });
                cy = tray_b + s(2);
            }
        }
    }
    let monitors_card = R {
        l: card_l,
        t: mon_card_t,
        r: card_r,
        b: cy + s(6),
    };
    y = monitors_card.b + gap;

    // 3. 드래그 배치 키 카드 (사용 안 함 | 항상 | Shift + Ctrl + Alt 조합)
    let drag_t = y;
    let drag_in_l = card_l + s(10);
    let drag_in_r = card_r - s(10);
    let drag_header = R {
        l: drag_in_l,
        t: drag_t + s(9),
        r: drag_in_r,
        b: drag_t + s(30),
    };
    let pill_t = drag_header.b + s(7);
    let pill_b = pill_t + s(30);
    let avail = drag_in_r - drag_in_l;
    let p_gap = s(4);
    let sep_pad = s(11);
    let usable = avail - p_gap * 3 - sep_pad;
    let w_off = usable * 23 / 100;
    let w_always = usable * 20 / 100;
    let w_shift = usable * 20 / 100;
    let w_ctrl = usable * 19 / 100;

    let r_off = R {
        l: drag_in_l,
        t: pill_t,
        r: drag_in_l + w_off,
        b: pill_b,
    };
    let r_always = R {
        l: r_off.r + p_gap,
        t: pill_t,
        r: r_off.r + p_gap + w_always,
        b: pill_b,
    };
    let drag_sep_x = r_always.r + sep_pad / 2;
    let drag_sep_y = (pill_t + s(5), pill_b - s(5));
    let keys_start = r_always.r + sep_pad;
    let r_shift = R {
        l: keys_start,
        t: pill_t,
        r: keys_start + w_shift,
        b: pill_b,
    };
    let r_ctrl = R {
        l: r_shift.r + p_gap,
        t: pill_t,
        r: r_shift.r + p_gap + w_ctrl,
        b: pill_b,
    };
    let r_alt = R {
        l: r_ctrl.r + p_gap,
        t: pill_t,
        r: drag_in_r,
        b: pill_b,
    };
    let dm = snap.drag_mode;
    items.push(HitItem {
        rect: r_off,
        action: Action::SetDragMode(DragMode::Off),
        kind: ItemKind::DragPill {
            label: M::MenuDragOff.text().into(),
            style: PillStyle::Off,
            active: dm == DragMode::Off,
        },
    });
    items.push(HitItem {
        rect: r_always,
        action: Action::SetDragMode(DragMode::Always),
        kind: ItemKind::DragPill {
            label: M::MenuDragAlwaysShort.text().into(),
            style: PillStyle::Always,
            active: dm == DragMode::Always,
        },
    });
    for (rect, label, bit) in [
        (r_shift, "Shift", DRAG_SHIFT),
        (r_ctrl, "Ctrl", DRAG_CTRL),
        (r_alt, "Alt", DRAG_ALT),
    ] {
        items.push(HitItem {
            rect,
            action: Action::SetDragMode(dm.toggle_key(bit)),
            kind: ItemKind::DragPill {
                label: label.into(),
                style: PillStyle::Key,
                active: dm.has_key(bit),
            },
        });
    }
    let drag_hint = R {
        l: drag_in_l,
        t: pill_b + s(6),
        r: drag_in_r,
        b: pill_b + s(22),
    };
    let drag_card = R {
        l: card_l,
        t: drag_t,
        r: card_r,
        b: drag_hint.b + s(8),
    };
    y = drag_card.b + gap;

    // 4. 시작 옵션 토글 카드
    let opt_t = y;
    let row1 = R {
        l: inner_l,
        t: opt_t + s(5),
        r: inner_r,
        b: opt_t + s(41),
    };
    let options_div_y = row1.b + s(2);
    let row2 = R {
        l: inner_l,
        t: options_div_y + s(3),
        r: inner_r,
        b: options_div_y + s(39),
    };
    items.push(HitItem {
        rect: row1,
        action: Action::ToggleAutostart,
        kind: ItemKind::ToggleRow {
            label: M::MenuAutostart.text().into(),
            on: snap.autostart,
        },
    });
    items.push(HitItem {
        rect: row2,
        action: Action::ToggleLaunchOnStart,
        kind: ItemKind::ToggleRow {
            label: M::MenuLaunchOnStart.text().into(),
            on: snap.launch_on_start,
        },
    });
    let options_card = R {
        l: card_l,
        t: opt_t,
        r: card_r,
        b: row2.b + s(5),
    };
    y = options_card.b + gap;

    // 5. 언어 선택 카드 (5분할 세그먼트)
    let lang_t = y;
    let lang_label = R {
        l: drag_in_l,
        t: lang_t + s(8),
        r: drag_in_r,
        b: lang_t + s(24),
    };
    let lang_track = R {
        l: drag_in_l,
        t: lang_label.b + s(6),
        r: drag_in_r,
        b: lang_label.b + s(36),
    };
    let seg_pad = s(3);
    let seg_gap = s(2);
    let seg_inner_w = lang_track.w() - seg_pad * 2 - seg_gap * 4;
    let weights = [18, 22, 19, 18, 23]; // 자동, 한국어, English(EN), 中文, 日本語
    let labels = [
        M::MenuLanguageAutoShort.text(),
        "한국어",
        "EN",
        "中文",
        "日本語",
    ];
    let codes = ["auto", "ko", "en", "zh", "ja"];
    let mut sx = lang_track.l + seg_pad;
    for i in 0..5 {
        let w = if i == 4 {
            lang_track.r - seg_pad - sx
        } else {
            seg_inner_w * weights[i] / 100
        };
        let active = match i {
            0 => snap.chosen_language.is_none(),
            k => snap.chosen_language == Some(k - 1),
        };
        items.push(HitItem {
            rect: R {
                l: sx,
                t: lang_track.t + seg_pad,
                r: sx + w,
                b: lang_track.b - seg_pad,
            },
            action: Action::SetLanguage(codes[i]),
            kind: ItemKind::LangSegment {
                label: labels[i].into(),
                active,
            },
        });
        sx += w + seg_gap;
    }
    let lang_card = R {
        l: card_l,
        t: lang_t,
        r: card_r,
        b: lang_track.b + s(9),
    };
    y = lang_card.b + s(10);

    // 6. 하단 액션 바 (템플릿 편집 + 종료)
    let foot_gap = s(8);
    let exit_w = s(84).min(card_w / 3);
    let edit_rect = R {
        l: card_l,
        t: y,
        r: card_r - exit_w - foot_gap,
        b: y + s(36),
    };
    let exit_rect = R {
        l: edit_rect.r + foot_gap,
        t: y,
        r: card_r,
        b: y + s(36),
    };
    items.push(HitItem {
        rect: edit_rect,
        action: Action::EditTemplates,
        kind: ItemKind::PrimaryButton {
            label: M::MenuEditShort.text().into(),
        },
    });
    items.push(HitItem {
        rect: exit_rect,
        action: Action::Exit,
        kind: ItemKind::DangerButton {
            label: M::MenuExit.text().into(),
        },
    });
    let height = edit_rect.b + pad;

    Layout {
        width,
        height,
        header_rect,
        monitors_card,
        expanded_tray,
        drag_card,
        drag_header,
        drag_sep_x,
        drag_sep_y,
        drag_hint,
        options_card,
        options_div_y,
        lang_card,
        lang_label,
        lang_track,
        dividers,
        items,
    }
}

// ───────────────────────── 팔레트 및 DIB 렌더링 ─────────────────────────

#[derive(Clone, Copy)]
struct Palette {
    bg: [u8; 3],
    win_border: [u8; 3],
    card: [u8; 3],
    card_border: [u8; 3],
    nested: [u8; 3],
    nested_border: [u8; 3],
    hover: [u8; 3],
    pressed: [u8; 3],
    divider: [u8; 3],
    text: [u8; 3],
    sub: [u8; 3],
    mute: [u8; 3],
    accent: [u8; 3],
    accent_hover: [u8; 3],
    accent_press: [u8; 3],
    on_accent: [u8; 3],
    accent_soft: [u8; 3],
    accent_soft_border: [u8; 3],
    accent_text: [u8; 3],
    pill_bg: [u8; 3],
    pill_hover: [u8; 3],
    pill_border: [u8; 3],
    off_active: [u8; 3],
    off_active_text: [u8; 3],
    ok: [u8; 3],
    ok_soft: [u8; 3],
    ok_text: [u8; 3],
    on_ok: [u8; 3],
    seg_track: [u8; 3],
    seg_on: [u8; 3],
    seg_on_border: [u8; 3],
    toggle_off: [u8; 3],
    toggle_knob_on: [u8; 3],
    toggle_knob_off: [u8; 3],
    danger_text: [u8; 3],
    danger_hover_bg: [u8; 3],
    danger_hover_border: [u8; 3],
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            bg: [0x1B, 0x1C, 0x21],
            win_border: [0x38, 0x3C, 0x47],
            card: [0x24, 0x26, 0x2C],
            card_border: [0x33, 0x36, 0x40],
            nested: [0x1D, 0x1F, 0x25],
            nested_border: [0x30, 0x34, 0x3E],
            hover: [0x2D, 0x30, 0x39],
            pressed: [0x35, 0x39, 0x44],
            divider: [0x30, 0x33, 0x3D],
            text: [0xEC, 0xEE, 0xF2],
            sub: [0xB4, 0xBA, 0xC6],
            mute: [0x8D, 0x95, 0xA4],
            accent: [0x5B, 0x9B, 0xFF],
            accent_hover: [0x74, 0xAC, 0xFF],
            accent_press: [0x4A, 0x8B, 0xF0],
            on_accent: [0x0B, 0x12, 0x20],
            accent_soft: [0x1E, 0x30, 0x4D],
            accent_soft_border: [0x2E, 0x4C, 0x78],
            accent_text: [0x82, 0xB4, 0xFF],
            pill_bg: [0x2C, 0x2F, 0x37],
            pill_hover: [0x36, 0x3A, 0x45],
            pill_border: [0x3D, 0x41, 0x4D],
            off_active: [0x4B, 0x52, 0x63],
            off_active_text: [0xF4, 0xF6, 0xFA],
            ok: [0x3F, 0xB5, 0x74],
            ok_soft: [0x1A, 0x33, 0x26],
            ok_text: [0x63, 0xD2, 0x93],
            on_ok: [0x09, 0x18, 0x10],
            seg_track: [0x1A, 0x1B, 0x20],
            seg_on: [0x2F, 0x32, 0x3C],
            seg_on_border: [0x45, 0x4A, 0x58],
            toggle_off: [0x47, 0x4B, 0x58],
            toggle_knob_on: [0x0B, 0x12, 0x20],
            toggle_knob_off: [0xDB, 0xDF, 0xE8],
            danger_text: [0xFF, 0x7A, 0x72],
            danger_hover_bg: [0x3A, 0x22, 0x24],
            danger_hover_border: [0x6E, 0x34, 0x38],
        }
    } else {
        Palette {
            bg: [0xF3, 0xF4, 0xF7],
            win_border: [0xD4, 0xD8, 0xE2],
            card: [0xFF, 0xFF, 0xFF],
            card_border: [0xE3, 0xE6, 0xEC],
            nested: [0xF6, 0xF7, 0xFA],
            nested_border: [0xE5, 0xE8, 0xEF],
            hover: [0xF0, 0xF2, 0xF7],
            pressed: [0xE5, 0xE8, 0xF0],
            divider: [0xEA, 0xED, 0xF3],
            text: [0x1A, 0x1D, 0x24],
            sub: [0x4F, 0x57, 0x66],
            mute: [0x64, 0x6B, 0x7B],
            accent: [0x1A, 0x6F, 0xE0],
            accent_hover: [0x15, 0x5F, 0xC4],
            accent_press: [0x11, 0x50, 0xA8],
            on_accent: [0xFF, 0xFF, 0xFF],
            accent_soft: [0xE8, 0xF1, 0xFD],
            accent_soft_border: [0xC2, 0xDA, 0xFA],
            accent_text: [0x0F, 0x62, 0xD0],
            pill_bg: [0xF0, 0xF2, 0xF6],
            pill_hover: [0xE4, 0xE8, 0xF0],
            pill_border: [0xDC, 0xE0, 0xE9],
            off_active: [0x48, 0x50, 0x61],
            off_active_text: [0xFF, 0xFF, 0xFF],
            ok: [0x15, 0x73, 0x3E],
            ok_soft: [0xE6, 0xF4, 0xEC],
            ok_text: [0x12, 0x65, 0x36],
            on_ok: [0xFF, 0xFF, 0xFF],
            seg_track: [0xEC, 0xEE, 0xF3],
            seg_on: [0xFF, 0xFF, 0xFF],
            seg_on_border: [0xD6, 0xDB, 0xE5],
            toggle_off: [0xC5, 0xCB, 0xD7],
            toggle_knob_on: [0xFF, 0xFF, 0xFF],
            toggle_knob_off: [0xFF, 0xFF, 0xFF],
            danger_text: [0xB8, 0x32, 0x2B],
            danger_hover_bg: [0xFC, 0xED, 0xEC],
            danger_hover_border: [0xF1, 0xC2, 0xBF],
        }
    }
}

struct Canvas {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl Canvas {
    unsafe fn new(w: i32, h: i32) -> Option<Self> {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            },
            bmiColors: [std::mem::zeroed()],
        };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(
            dc,
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        if bmp.is_null() || bits.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bmp);
        Some(Self {
            dc,
            bmp,
            old,
            bits: bits as *mut u32,
            w,
            h,
        })
    }

    fn pixels(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) }
    }

    fn clear(&mut self, rgb: [u8; 3]) {
        self.pixels().fill(pack_rgb(rgb));
    }

    fn blend_px(&mut self, x: i32, y: i32, rgb: [u8; 3], cov: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || cov <= 0.001 {
            return;
        }
        let idx = (y * self.w + x) as usize;
        let pix = self.pixels();
        if cov >= 0.999 {
            pix[idx] = pack_rgb(rgb);
            return;
        }
        let dst = pix[idx];
        let dr = ((dst >> 16) & 0xFF) as f32;
        let dg = ((dst >> 8) & 0xFF) as f32;
        let db = (dst & 0xFF) as f32;
        let inv = 1.0 - cov;
        let r = (rgb[0] as f32 * cov + dr * inv + 0.5) as u8;
        let g = (rgb[1] as f32 * cov + dg * inv + 0.5) as u8;
        let b = (rgb[2] as f32 * cov + db * inv + 0.5) as u8;
        pix[idx] = pack_rgb([r, g, b]);
    }

    fn fill_rect(&mut self, r: R, rgb: [u8; 3]) {
        let l = r.l.clamp(0, self.w);
        let t = r.t.clamp(0, self.h);
        let ri = r.r.clamp(0, self.w);
        let b = r.b.clamp(0, self.h);
        let c = pack_rgb(rgb);
        let w = self.w;
        let pix = self.pixels();
        for y in t..b {
            let row = (y * w) as usize;
            pix[row + l as usize..row + ri as usize].fill(c);
        }
    }

    fn fill_round_rect(&mut self, r: R, radius: i32, fill: [u8; 3], border: Option<[u8; 3]>) {
        if r.w() <= 0 || r.h() <= 0 {
            return;
        }
        let rad = (radius as f32)
            .min(r.w() as f32 * 0.5)
            .min(r.h() as f32 * 0.5);
        let cx = (r.l + r.r) as f32 * 0.5;
        let cy = (r.t + r.b) as f32 * 0.5;
        let hx = r.w() as f32 * 0.5 - rad;
        let hy = r.h() as f32 * 0.5 - rad;
        let l = (r.l - 1).clamp(0, self.w);
        let t = (r.t - 1).clamp(0, self.h);
        let ri = (r.r + 1).clamp(0, self.w);
        let b = (r.b + 1).clamp(0, self.h);
        for y in t..b {
            let py = y as f32 + 0.5 - cy;
            let qy = py.abs() - hy;
            for x in l..ri {
                let px = x as f32 + 0.5 - cx;
                let qx = px.abs() - hx;
                let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
                let inside = qx.max(qy).min(0.0);
                let dist = outside + inside - rad;
                let outer_cov = (0.5 - dist).clamp(0.0, 1.0);
                if outer_cov <= 0.001 {
                    continue;
                }
                if let Some(bc) = border {
                    let inner_cov = (-0.5 - dist).clamp(0.0, 1.0);
                    if inner_cov >= 0.999 {
                        self.blend_px(x, y, fill, 1.0);
                    } else {
                        // 외곽 테두리(1px)와 내부 채움을 부드럽게 합성.
                        let border_cov = (outer_cov - inner_cov).clamp(0.0, 1.0);
                        if inner_cov > 0.001 {
                            self.blend_px(x, y, fill, inner_cov);
                        }
                        if border_cov > 0.001 {
                            self.blend_px(x, y, bc, border_cov);
                        }
                    }
                } else {
                    self.blend_px(x, y, fill, outer_cov);
                }
            }
        }
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, rgb: [u8; 3]) {
        let l = ((cx - radius - 1.5).floor() as i32).clamp(0, self.w);
        let t = ((cy - radius - 1.5).floor() as i32).clamp(0, self.h);
        let ri = ((cx + radius + 1.5).ceil() as i32).clamp(0, self.w);
        let b = ((cy + radius + 1.5).ceil() as i32).clamp(0, self.h);
        for y in t..b {
            let dy = y as f32 + 0.5 - cy;
            for x in l..ri {
                let dx = x as f32 + 0.5 - cx;
                let dist = (dx * dx + dy * dy).sqrt() - radius;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.001 {
                    self.blend_px(x, y, rgb, cov);
                }
            }
        }
    }

    fn draw_segment(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, rgb: [u8; 3]) {
        let half = width * 0.5;
        let pad = half + 1.5;
        let l = (x0.min(x1) - pad).floor().max(0.0) as i32;
        let t = (y0.min(y1) - pad).floor().max(0.0) as i32;
        let ri = (x0.max(x1) + pad).ceil().min(self.w as f32) as i32;
        let b = (y0.max(y1) + pad).ceil().min(self.h as f32) as i32;
        let vx = x1 - x0;
        let vy = y1 - y0;
        let len2 = (vx * vx + vy * vy).max(1e-6);
        for y in t..b {
            let py = y as f32 + 0.5 - y0;
            for x in l..ri {
                let px = x as f32 + 0.5 - x0;
                let t_proj = ((px * vx + py * vy) / len2).clamp(0.0, 1.0);
                let dx = px - vx * t_proj;
                let dy = py - vy * t_proj;
                let dist = (dx * dx + dy * dy).sqrt() - half;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.001 {
                    self.blend_px(x, y, rgb, cov);
                }
            }
        }
    }

    fn draw_ring(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        thickness: f32,
        rgb: [u8; 3],
        gap_top: bool,
    ) {
        let half = thickness * 0.5;
        let pad = radius + half + 1.5;
        let l = (cx - pad).floor().max(0.0) as i32;
        let t = (cy - pad).floor().max(0.0) as i32;
        let ri = (cx + pad).ceil().min(self.w as f32) as i32;
        let b = (cy + pad).ceil().min(self.h as f32) as i32;
        for y in t..b {
            let dy = y as f32 + 0.5 - cy;
            for x in l..ri {
                let dx = x as f32 + 0.5 - cx;
                if gap_top && dy < 0.0 && dx.abs() < radius * 0.58 {
                    continue;
                }
                let dist = ((dx * dx + dy * dy).sqrt() - radius).abs() - half;
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.001 {
                    self.blend_px(x, y, rgb, cov);
                }
            }
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

fn pack_rgb([r, g, b]: [u8; 3]) -> u32 {
    0xFF00_0000 | (r as u32) << 16 | (g as u32) << 8 | (b as u32)
}

struct Font(HFONT);

impl Font {
    unsafe fn new(px: i32, weight: i32, lang_idx: usize) -> Self {
        let face = match lang_idx {
            2 => wide("Microsoft YaHei UI"),
            3 => wide("Yu Gothic UI"),
            _ => wide("Segoe UI Variable Text"),
        };
        let h = CreateFontW(
            -px,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            1,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            face.as_ptr(),
        );
        Self(h)
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { DeleteObject(self.0) };
        }
    }
}

struct Fonts {
    brand: Font,
    body: Font,
    body_semi: Font,
    small: Font,
    small_semi: Font,
    micro: Font,
    micro_semi: Font,
}

impl Fonts {
    unsafe fn new(dpi: u32, lang_idx: usize) -> Self {
        Self {
            brand: Font::new(sc(14, dpi), FW_SEMIBOLD as i32, lang_idx),
            body: Font::new(sc(13, dpi), FW_NORMAL as i32, lang_idx),
            body_semi: Font::new(sc(13, dpi), FW_SEMIBOLD as i32, lang_idx),
            small: Font::new(sc(12, dpi), FW_MEDIUM as i32, lang_idx),
            small_semi: Font::new(sc(12, dpi), FW_SEMIBOLD as i32, lang_idx),
            micro: Font::new(sc(11, dpi), FW_NORMAL as i32, lang_idx),
            micro_semi: Font::new(sc(11, dpi), FW_SEMIBOLD as i32, lang_idx),
        }
    }
}

unsafe fn draw_text(dc: HDC, font: &Font, text: &str, r: R, rgb: [u8; 3], flags: u32) {
    if r.w() <= 0 || r.h() <= 0 || text.is_empty() {
        return;
    }
    let old = SelectObject(dc, font.0);
    SetBkMode(dc, TRANSPARENT as i32);
    let colorref = (rgb[2] as u32) << 16 | (rgb[1] as u32) << 8 | (rgb[0] as u32);
    SetTextColor(dc, colorref);
    let mut rc = RECT {
        left: r.l,
        top: r.t,
        right: r.r,
        bottom: r.b,
    };
    let mut w = wide(text);
    // 마지막 NUL 제외
    let len = w.len().saturating_sub(1) as i32;
    DrawTextW(
        dc,
        w.as_mut_ptr(),
        len,
        &mut rc,
        flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(dc, old);
}

unsafe fn measure_text_w(dc: HDC, font: &Font, text: &str) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let old = SelectObject(dc, font.0);
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut w = wide(text);
    let len = w.len().saturating_sub(1) as i32;
    // DT_CALCRECT = 0x400
    DrawTextW(
        dc,
        w.as_mut_ptr(),
        len,
        &mut rc,
        0x400 | DT_SINGLELINE | DT_NOPREFIX,
    );
    SelectObject(dc, old);
    rc.right - rc.left
}

fn render_into_state(st: &mut PopupState) {
    let Some(snap) = &st.snapshot else {
        return;
    };
    let (w, h) = (st.layout.width, st.layout.height);
    if w <= 0 || h <= 0 {
        return;
    }
    let need_new = st.canvas.as_ref().is_none_or(|c| c.w != w || c.h != h);
    if need_new {
        st.canvas = unsafe { Canvas::new(w, h) };
    }
    if let Some(canvas) = &mut st.canvas {
        render_canvas(canvas, snap, &st.layout, st.dpi, st.hover, st.pressed);
    }
}

fn render_canvas(
    c: &mut Canvas,
    snap: &Snapshot,
    layout: &Layout,
    dpi: u32,
    hover: Option<usize>,
    pressed: Option<usize>,
) {
    let p = palette(snap.dark);
    let s = |v: i32| sc(v, dpi);
    let fonts = unsafe { Fonts::new(dpi, snap.active_language) };

    c.clear(p.bg);
    // Win10 호환 및 세련된 1px 외곽 윤곽선
    c.fill_rect(
        R {
            l: 0,
            t: 0,
            r: c.w,
            b: 1,
        },
        p.win_border,
    );
    c.fill_rect(
        R {
            l: 0,
            t: c.h - 1,
            r: c.w,
            b: c.h,
        },
        p.win_border,
    );
    c.fill_rect(
        R {
            l: 0,
            t: 0,
            r: 1,
            b: c.h,
        },
        p.win_border,
    );
    c.fill_rect(
        R {
            l: c.w - 1,
            t: 0,
            r: c.w,
            b: c.h,
        },
        p.win_border,
    );

    // 1. 헤더 (3분할 브랜드 아이콘 + WindowSplit + 버전 배지)
    draw_brand_mark(
        c,
        layout.header_rect.l + s(2),
        layout.header_rect.t + s(4),
        s(20),
        dpi,
    );
    unsafe {
        draw_text(
            c.dc,
            &fonts.brand,
            M::AppName.text(),
            R {
                l: layout.header_rect.l + s(29),
                t: layout.header_rect.t,
                r: layout.header_rect.r - s(64),
                b: layout.header_rect.b,
            },
            p.text,
            DT_LEFT,
        );
    }
    let ver = format!("v{}", snap.version);
    let ver_w = unsafe { measure_text_w(c.dc, &fonts.micro_semi, &ver) } + s(14);
    let ver_rect = R {
        l: layout.header_rect.r - ver_w,
        t: layout.header_rect.t + s(4),
        r: layout.header_rect.r,
        b: layout.header_rect.b - s(4),
    };
    c.fill_round_rect(ver_rect, s(10), p.pill_bg, Some(p.card_border));
    unsafe {
        draw_text(c.dc, &fonts.micro_semi, &ver, ver_rect, p.mute, DT_CENTER);
    }

    // 2. 카드 바탕들
    let card_r = s(CARD_RADIUS);
    c.fill_round_rect(layout.monitors_card, card_r, p.card, Some(p.card_border));
    if let Some(tray) = layout.expanded_tray {
        c.fill_round_rect(tray, s(8), p.nested, Some(p.nested_border));
    }
    c.fill_round_rect(layout.drag_card, card_r, p.card, Some(p.card_border));
    c.fill_round_rect(layout.options_card, card_r, p.card, Some(p.card_border));
    c.fill_round_rect(layout.lang_card, card_r, p.card, Some(p.card_border));

    // 구분선
    for &(l, r, y) in &layout.dividers {
        c.fill_rect(
            R {
                l,
                t: y,
                r,
                b: y + 1,
            },
            p.divider,
        );
    }
    c.fill_rect(
        R {
            l: layout.options_card.l + s(12),
            t: layout.options_div_y,
            r: layout.options_card.r - s(12),
            b: layout.options_div_y + 1,
        },
        p.divider,
    );

    // 3. 드래그 배치 키 카드 헤더 + 현재 상태 배지 + 수직 구분선 + 안내
    let (badge_text, badge_bg, badge_border, badge_fg) = match snap.drag_mode {
        DragMode::Off => (
            M::MenuDragOff.text().to_string(),
            p.pill_bg,
            p.pill_border,
            p.mute,
        ),
        DragMode::Always => (
            M::MenuDragAlwaysShort.text().to_string(),
            p.ok_soft,
            p.ok_soft,
            p.ok_text,
        ),
        DragMode::Keys(_) => (
            snap.drag_mode
                .keys_label()
                .unwrap_or_default()
                .replace('+', " + "),
            p.accent_soft,
            p.accent_soft_border,
            p.accent_text,
        ),
    };
    let badge_w = (unsafe { measure_text_w(c.dc, &fonts.micro_semi, &badge_text) } + s(14))
        .min(layout.drag_header.w() / 2);
    let badge_rect = R {
        l: layout.drag_header.r - badge_w,
        t: layout.drag_header.t,
        r: layout.drag_header.r,
        b: layout.drag_header.b,
    };
    c.fill_round_rect(badge_rect, s(10), badge_bg, Some(badge_border));
    unsafe {
        draw_text(
            c.dc,
            &fonts.small_semi,
            M::MenuDragKey.text(),
            R {
                l: layout.drag_header.l,
                t: layout.drag_header.t,
                r: badge_rect.l - s(8),
                b: layout.drag_header.b,
            },
            p.text,
            DT_LEFT,
        );
        draw_text(
            c.dc,
            &fonts.micro_semi,
            &badge_text,
            badge_rect,
            badge_fg,
            DT_CENTER,
        );
    }
    c.fill_rect(
        R {
            l: layout.drag_sep_x,
            t: layout.drag_sep_y.0,
            r: layout.drag_sep_x + 1,
            b: layout.drag_sep_y.1,
        },
        p.divider,
    );
    unsafe {
        draw_text(
            c.dc,
            &fonts.micro,
            M::MenuDragComboHint.text(),
            layout.drag_hint,
            p.mute,
            DT_LEFT,
        );
    }

    // 4. 언어 카드 헤더 + 세그먼트 트랙
    unsafe {
        draw_text(
            c.dc,
            &fonts.small_semi,
            M::MenuLanguageShort.text(),
            layout.lang_label,
            p.sub,
            DT_LEFT,
        );
    }
    c.fill_round_rect(layout.lang_track, s(8), p.seg_track, None);

    // 5. 인터랙티브 요소 렌더링
    let stroke = (dpi as f32 / 96.0 * 1.65).max(1.3);
    for (idx, item) in layout.items.iter().enumerate() {
        let is_hover = hover == Some(idx);
        let is_press = pressed == Some(idx);
        let r = item.rect;

        match &item.kind {
            ItemKind::MonitorHeader {
                index,
                active_name,
                expanded,
            } => {
                if is_press {
                    c.fill_round_rect(r, s(7), p.pressed, None);
                } else if is_hover {
                    c.fill_round_rect(r, s(7), p.hover, None);
                }
                // 모니터 번호 칩
                let num_sz = s(20);
                let num_r = R {
                    l: r.l + s(6),
                    t: r.t + (r.h() - num_sz) / 2,
                    r: r.l + s(6) + num_sz,
                    b: r.t + (r.h() + num_sz) / 2,
                };
                let (num_bg, num_fg) = if *expanded {
                    (p.accent, p.on_accent)
                } else {
                    (p.accent_soft, p.accent_text)
                };
                c.fill_round_rect(num_r, s(6), num_bg, None);
                let num_str = (index + 1).to_string();
                unsafe {
                    draw_text(c.dc, &fonts.micro_semi, &num_str, num_r, num_fg, DT_CENTER);
                }
                let mon_label = M::MenuMonitorShort.with(&[&num_str]);
                let chev_x = r.r - s(14);
                let chev_y = (r.t + r.b) as f32 * 0.5;
                draw_chevron(
                    c,
                    chev_x as f32,
                    chev_y,
                    s(4) as f32,
                    *expanded,
                    stroke,
                    p.mute,
                );

                // 활성 템플릿 배지(오른쪽 정렬)
                let max_pill_w = s(156);
                let pill_w = (unsafe { measure_text_w(c.dc, &fonts.small, active_name) } + s(16))
                    .clamp(s(48), max_pill_w);
                let pill_r = R {
                    l: chev_x - s(10) - pill_w,
                    t: r.t + s(7),
                    r: chev_x - s(10),
                    b: r.b - s(7),
                };
                c.fill_round_rect(pill_r, s(6), p.accent_soft, Some(p.accent_soft_border));
                unsafe {
                    draw_text(
                        c.dc,
                        &fonts.body_semi,
                        &mon_label,
                        R {
                            l: num_r.r + s(8),
                            t: r.t,
                            r: pill_r.l - s(6),
                            b: r.b,
                        },
                        p.text,
                        DT_LEFT,
                    );
                    draw_text(
                        c.dc,
                        &fonts.small,
                        active_name,
                        R {
                            l: pill_r.l + s(7),
                            t: pill_r.t,
                            r: pill_r.r - s(7),
                            b: pill_r.b,
                        },
                        p.accent_text,
                        DT_CENTER,
                    );
                }
            }
            ItemKind::TemplateRow { name, active } => {
                if *active {
                    let bg = if is_press { p.pressed } else { p.accent_soft };
                    c.fill_round_rect(r, s(6), bg, Some(p.accent_soft_border));
                } else if is_press {
                    c.fill_round_rect(r, s(6), p.pressed, None);
                } else if is_hover {
                    c.fill_round_rect(r, s(6), p.hover, None);
                }
                let cy = (r.t + r.b) as f32 * 0.5;
                if *active {
                    draw_check(
                        c,
                        (r.l + s(13)) as f32,
                        cy,
                        s(4) as f32,
                        stroke,
                        p.accent_text,
                    );
                } else {
                    c.fill_circle((r.l + s(13)) as f32, cy, s(2) as f32, p.pill_border);
                }
                unsafe {
                    draw_text(
                        c.dc,
                        if *active {
                            &fonts.body_semi
                        } else {
                            &fonts.body
                        },
                        name,
                        R {
                            l: r.l + s(26),
                            t: r.t,
                            r: r.r - s(8),
                            b: r.b,
                        },
                        if *active { p.accent_text } else { p.text },
                        DT_LEFT,
                    );
                }
            }
            ItemKind::QuickButton { label, icon } => {
                let bg = if is_press {
                    p.pressed
                } else if is_hover {
                    p.pill_hover
                } else {
                    p.pill_bg
                };
                c.fill_round_rect(r, s(6), bg, Some(p.pill_border));
                let tw = unsafe { measure_text_w(c.dc, &fonts.small, label) };
                let icon_w = s(12);
                let total = (icon_w + s(5) + tw).min(r.w() - s(10));
                let start_x = r.l + (r.w() - total) / 2;
                let cy = (r.t + r.b) as f32 * 0.5;
                match icon {
                    QuickIcon::Launch => draw_play(
                        c,
                        start_x as f32 + s(3) as f32,
                        cy,
                        s(4) as f32,
                        p.accent_text,
                    ),
                    QuickIcon::Capture => draw_capture(
                        c,
                        start_x as f32 + s(5) as f32,
                        cy,
                        s(4) as f32,
                        stroke * 0.9,
                        p.sub,
                    ),
                }
                unsafe {
                    draw_text(
                        c.dc,
                        &fonts.small,
                        label,
                        R {
                            l: start_x + icon_w + s(4),
                            t: r.t,
                            r: r.r - s(5),
                            b: r.b,
                        },
                        p.text,
                        DT_LEFT,
                    );
                }
            }
            ItemKind::DragPill {
                label,
                style,
                active,
            } => {
                let (bg, border, fg) = if *active {
                    match style {
                        PillStyle::Off => (p.off_active, None, p.off_active_text),
                        PillStyle::Always => (p.ok, None, p.on_ok),
                        PillStyle::Key => (
                            if is_press {
                                p.accent_press
                            } else if is_hover {
                                p.accent_hover
                            } else {
                                p.accent
                            },
                            None,
                            p.on_accent,
                        ),
                    }
                } else {
                    let bg = if is_press {
                        p.pressed
                    } else if is_hover {
                        p.pill_hover
                    } else {
                        p.pill_bg
                    };
                    (bg, Some(p.pill_border), p.text)
                };
                c.fill_round_rect(r, s(PILL_RADIUS), bg, border);
                unsafe {
                    draw_text(
                        c.dc,
                        if *active {
                            &fonts.small_semi
                        } else {
                            &fonts.small
                        },
                        label,
                        R {
                            l: r.l + s(2),
                            t: r.t,
                            r: r.r - s(2),
                            b: r.b,
                        },
                        fg,
                        DT_CENTER,
                    );
                }
            }
            ItemKind::ToggleRow { label, on } => {
                if is_press {
                    c.fill_round_rect(r, s(7), p.pressed, None);
                } else if is_hover {
                    c.fill_round_rect(r, s(7), p.hover, None);
                }
                let sw_w = s(36);
                let sw_h = s(20);
                let sw = R {
                    l: r.r - s(6) - sw_w,
                    t: r.t + (r.h() - sw_h) / 2,
                    r: r.r - s(6),
                    b: r.t + (r.h() + sw_h) / 2,
                };
                c.fill_round_rect(
                    sw,
                    sw_h / 2,
                    if *on { p.accent } else { p.toggle_off },
                    None,
                );
                let knob_r = (sw_h as f32 - s(6) as f32) * 0.5;
                let knob_cx = if *on {
                    sw.r as f32 - sw_h as f32 * 0.5
                } else {
                    sw.l as f32 + sw_h as f32 * 0.5
                };
                let knob_cy = (sw.t + sw.b) as f32 * 0.5;
                c.fill_circle(
                    knob_cx,
                    knob_cy,
                    knob_r,
                    if *on {
                        p.toggle_knob_on
                    } else {
                        p.toggle_knob_off
                    },
                );
                unsafe {
                    draw_text(
                        c.dc,
                        &fonts.body,
                        label,
                        R {
                            l: r.l + s(6),
                            t: r.t,
                            r: sw.l - s(8),
                            b: r.b,
                        },
                        p.text,
                        DT_LEFT,
                    );
                }
            }
            ItemKind::LangSegment { label, active } => {
                if *active {
                    c.fill_round_rect(r, s(6), p.seg_on, Some(p.seg_on_border));
                } else if is_press {
                    c.fill_round_rect(r, s(6), p.pressed, None);
                } else if is_hover {
                    c.fill_round_rect(r, s(6), p.hover, None);
                }
                unsafe {
                    draw_text(
                        c.dc,
                        if *active {
                            &fonts.small_semi
                        } else {
                            &fonts.small
                        },
                        label,
                        r,
                        if *active { p.accent_text } else { p.sub },
                        DT_CENTER,
                    );
                }
            }
            ItemKind::PrimaryButton { label } => {
                let bg = if is_press {
                    p.accent_press
                } else if is_hover {
                    p.accent_hover
                } else {
                    p.accent
                };
                c.fill_round_rect(r, s(8), bg, None);
                let tw = unsafe { measure_text_w(c.dc, &fonts.body_semi, label) };
                let icon_w = s(14);
                let total = (icon_w + s(7) + tw).min(r.w() - s(16));
                let start_x = r.l + (r.w() - total) / 2;
                let iy = r.t + (r.h() - s(12)) / 2;
                draw_edit_grid(c, start_x, iy, s(14), s(12), p.on_accent);
                unsafe {
                    draw_text(
                        c.dc,
                        &fonts.body_semi,
                        label,
                        R {
                            l: start_x + icon_w + s(7),
                            t: r.t,
                            r: r.r - s(8),
                            b: r.b,
                        },
                        p.on_accent,
                        DT_LEFT,
                    );
                }
            }
            ItemKind::DangerButton { label } => {
                let (bg, border, fg) = if is_press || is_hover {
                    (p.danger_hover_bg, p.danger_hover_border, p.danger_text)
                } else {
                    (p.card, p.card_border, p.sub)
                };
                c.fill_round_rect(r, s(8), bg, Some(border));
                let tw = unsafe { measure_text_w(c.dc, &fonts.body_semi, label) };
                let icon_w = s(12);
                let total = (icon_w + s(6) + tw).min(r.w() - s(12));
                let start_x = r.l + (r.w() - total) / 2;
                let cy = (r.t + r.b) as f32 * 0.5;
                draw_power(
                    c,
                    start_x as f32 + s(5) as f32,
                    cy + s(1) as f32,
                    s(4) as f32,
                    stroke * 0.9,
                    fg,
                );
                unsafe {
                    draw_text(
                        c.dc,
                        &fonts.body_semi,
                        label,
                        R {
                            l: start_x + icon_w + s(5),
                            t: r.t,
                            r: r.r - s(6),
                            b: r.b,
                        },
                        fg,
                        DT_LEFT,
                    );
                }
            }
        }
    }
}

// ───────────────────────── 벡터 아이콘 프리미티브 ─────────────────────────

fn draw_brand_mark(c: &mut Canvas, x: i32, y: i32, size: i32, dpi: u32) {
    let gap = sc(2, dpi).max(1);
    let left_w = (size - gap) * 54 / 100;
    let right_x = x + left_w + gap;
    let right_w = size - left_w - gap;
    let top_h = (size - gap) / 2;
    let bot_y = y + top_h + gap;
    let bot_h = size - top_h - gap;
    let rad = sc(3, dpi).max(2);
    c.fill_round_rect(
        R {
            l: x,
            t: y,
            r: x + left_w,
            b: y + size,
        },
        rad,
        [0x1A, 0x6F, 0xE0],
        None,
    );
    c.fill_round_rect(
        R {
            l: right_x,
            t: y,
            r: right_x + right_w,
            b: y + top_h,
        },
        sc(2, dpi).max(1),
        [0x4E, 0x9B, 0xFF],
        None,
    );
    c.fill_round_rect(
        R {
            l: right_x,
            t: bot_y,
            r: right_x + right_w,
            b: bot_y + bot_h,
        },
        sc(2, dpi).max(1),
        [0xF2, 0x8C, 0x28],
        None,
    );
}

fn draw_chevron(c: &mut Canvas, cx: f32, cy: f32, r: f32, down: bool, stroke: f32, rgb: [u8; 3]) {
    if down {
        c.draw_segment(cx - r, cy - r * 0.45, cx, cy + r * 0.55, stroke, rgb);
        c.draw_segment(cx, cy + r * 0.55, cx + r, cy - r * 0.45, stroke, rgb);
    } else {
        c.draw_segment(cx - r * 0.45, cy - r, cx + r * 0.55, cy, stroke, rgb);
        c.draw_segment(cx + r * 0.55, cy, cx - r * 0.45, cy + r, stroke, rgb);
    }
}

fn draw_check(c: &mut Canvas, cx: f32, cy: f32, r: f32, stroke: f32, rgb: [u8; 3]) {
    c.draw_segment(
        cx - r * 0.9,
        cy + r * 0.05,
        cx - r * 0.2,
        cy + r * 0.75,
        stroke,
        rgb,
    );
    c.draw_segment(
        cx - r * 0.2,
        cy + r * 0.75,
        cx + r * 1.0,
        cy - r * 0.75,
        stroke,
        rgb,
    );
}

fn draw_play(c: &mut Canvas, x: f32, cy: f32, r: f32, rgb: [u8; 3]) {
    // 채워진 작은 재생 삼각형
    let x0 = x;
    let x1 = x + r * 1.65;
    let y0 = cy - r;
    let y1 = cy + r;
    let l = (x0 - 1.0).floor() as i32;
    let ri = (x1 + 1.0).ceil() as i32;
    let t = (y0 - 1.0).floor() as i32;
    let b = (y1 + 1.0).ceil() as i32;
    for py in t..=b {
        let fy = py as f32 + 0.5;
        let dy = (fy - cy).abs();
        if dy > r + 0.7 {
            continue;
        }
        let max_x = x0 + (1.0 - dy / r) * (x1 - x0);
        for px in l..=ri {
            let fx = px as f32 + 0.5;
            let cov_l = (fx - x0 + 0.5).clamp(0.0, 1.0);
            let cov_r = (max_x - fx + 0.5).clamp(0.0, 1.0);
            let cov_y = (r - dy + 0.5).clamp(0.0, 1.0);
            let cov = cov_l.min(cov_r).min(cov_y);
            if cov > 0.001 {
                c.blend_px(px, py, rgb, cov);
            }
        }
    }
}

fn draw_capture(c: &mut Canvas, cx: f32, cy: f32, r: f32, stroke: f32, rgb: [u8; 3]) {
    // 아래 화살표 + 받침대
    c.draw_segment(cx, cy - r, cx, cy + r * 0.35, stroke, rgb);
    c.draw_segment(cx - r * 0.65, cy - r * 0.15, cx, cy + r * 0.45, stroke, rgb);
    c.draw_segment(cx + r * 0.65, cy - r * 0.15, cx, cy + r * 0.45, stroke, rgb);
    c.draw_segment(
        cx - r * 0.95,
        cy + r * 0.95,
        cx + r * 0.95,
        cy + r * 0.95,
        stroke,
        rgb,
    );
}

fn draw_edit_grid(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, rgb: [u8; 3]) {
    let gap = (w / 7).max(2);
    let left_w = (w - gap) / 2;
    let right_x = x + left_w + gap;
    let right_w = w - left_w - gap;
    let top_h = (h - gap) / 2;
    let bot_y = y + top_h + gap;
    let bot_h = h - top_h - gap;
    c.fill_round_rect(
        R {
            l: x,
            t: y,
            r: x + left_w,
            b: y + h,
        },
        2,
        rgb,
        None,
    );
    c.fill_round_rect(
        R {
            l: right_x,
            t: y,
            r: right_x + right_w,
            b: y + top_h,
        },
        2,
        rgb,
        None,
    );
    c.fill_round_rect(
        R {
            l: right_x,
            t: bot_y,
            r: right_x + right_w,
            b: bot_y + bot_h,
        },
        2,
        rgb,
        None,
    );
}

fn draw_power(c: &mut Canvas, cx: f32, cy: f32, r: f32, stroke: f32, rgb: [u8; 3]) {
    c.draw_ring(cx, cy, r, stroke, rgb, true);
    c.draw_segment(cx, cy - r * 1.25, cx, cy - r * 0.1, stroke, rgb);
}

// ───────────────────────── 테스트 및 시각 검증 덤프 ─────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang;

    fn sample_snapshot(dark: bool, drag_mode: DragMode, mon_count: usize) -> Snapshot {
        let tpls = vec![
            (0, "좌우 2분할".into()),
            (1, "3분할 (넓은 가운데)".into()),
            (2, "작업 묶음 (예시)".into()),
        ];
        let monitors = (0..mon_count)
            .map(|i| MonitorItem {
                active: i % tpls.len(),
                templates: tpls.clone(),
            })
            .collect();
        Snapshot {
            monitors,
            autostart: true,
            launch_on_start: false,
            drag_mode,
            chosen_language: Some(0),
            active_language: 0,
            dark,
            version: env!("CARGO_PKG_VERSION"),
        }
    }

    fn write_bmp(path: &std::path::Path, c: &Canvas) {
        let row_bytes = (c.w * 3 + 3) & !3;
        let img_size = (row_bytes * c.h) as u32;
        let file_size = 54 + img_size;
        let mut out = Vec::with_capacity(file_size as usize);
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&file_size.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&c.w.to_le_bytes());
        out.extend_from_slice(&c.h.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&24u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&img_size.to_le_bytes());
        out.extend_from_slice(&[0u8; 16]);
        let pix = unsafe { std::slice::from_raw_parts(c.bits, (c.w * c.h) as usize) };
        let pad = (row_bytes - c.w * 3) as usize;
        for y in (0..c.h).rev() {
            let row = (y * c.w) as usize;
            for x in 0..c.w as usize {
                let p = pix[row + x];
                out.push((p & 0xFF) as u8);
                out.push(((p >> 8) & 0xFF) as u8);
                out.push(((p >> 16) & 0xFF) as u8);
            }
            out.extend(std::iter::repeat_n(0u8, pad));
        }
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn layout_places_all_controls_without_overlap_and_supports_combo_drag_pills() {
        lang::set("ko");
        let snap = sample_snapshot(false, DragMode::Keys(DRAG_CTRL | DRAG_SHIFT), 3);
        let layout = compute_layout(&snap, Some(0), 144);
        assert!(layout.width > 0 && layout.height > 0);
        // 모든 히트 영역이 창 안에 있고 서로 겹치지 않는다.
        for (i, a) in layout.items.iter().enumerate() {
            assert!(a.rect.l >= 0 && a.rect.t >= 0);
            assert!(a.rect.r <= layout.width && a.rect.b <= layout.height);
            assert!(a.rect.w() > 0 && a.rect.h() > 0);
            for (j, b) in layout.items.iter().enumerate().skip(i + 1) {
                let overlap = a.rect.l < b.rect.r
                    && a.rect.r > b.rect.l
                    && a.rect.t < b.rect.b
                    && a.rect.b > b.rect.t;
                assert!(
                    !overlap,
                    "items {i} and {j} overlap: {:?} vs {:?}",
                    a.rect, b.rect
                );
            }
        }
        // 드래그 키 5개(사용 안 함, 항상, Shift, Ctrl, Alt)가 모두 존재하며, 조합 클릭 액션이 정확하다.
        let drag_actions: Vec<&Action> = layout
            .items
            .iter()
            .filter_map(|i| matches!(i.action, Action::SetDragMode(_)).then_some(&i.action))
            .collect();
        assert_eq!(
            drag_actions,
            vec![
                &Action::SetDragMode(DragMode::Off),
                &Action::SetDragMode(DragMode::Always),
                // 현재 Ctrl+Shift에서 Shift를 누르면 Ctrl만 남고, Ctrl을 누르면 Shift만 남고, Alt를 누르면 3키 조합!
                &Action::SetDragMode(DragMode::Keys(DRAG_CTRL)),
                &Action::SetDragMode(DragMode::Keys(DRAG_SHIFT)),
                &Action::SetDragMode(DragMode::Keys(DRAG_CTRL | DRAG_ALT | DRAG_SHIFT)),
            ]
        );
    }

    #[test]
    fn offscreen_render_succeeds_across_themes_and_optional_dump() {
        let dump_dir = std::env::var("WINSPLIT_TRAY_DUMP")
            .ok()
            .map(std::path::PathBuf::from);
        if let Some(dir) = &dump_dir {
            let _ = std::fs::create_dir_all(dir);
        }
        let cases = [
            (
                "tray-light-3mon-combo.bmp",
                "ko",
                false,
                DragMode::Keys(DRAG_CTRL | DRAG_SHIFT),
                3,
                None,
                144,
            ),
            (
                "tray-light-3mon-expanded.bmp",
                "ko",
                false,
                DragMode::Keys(DRAG_SHIFT),
                3,
                Some(0),
                144,
            ),
            (
                "tray-dark-3mon-off.bmp",
                "ko",
                true,
                DragMode::Off,
                3,
                Some(1),
                144,
            ),
            (
                "tray-dark-1mon-always-en.bmp",
                "en",
                true,
                DragMode::Always,
                1,
                None,
                144,
            ),
        ];
        for (name, lang_code, dark, mode, mons, expanded, dpi) in cases {
            lang::set(lang_code);
            let mut snap = sample_snapshot(dark, mode, mons);
            snap.active_language = lang::current();
            snap.chosen_language = Some(lang::current());
            let layout = compute_layout(&snap, expanded, dpi);
            let mut canvas = unsafe { Canvas::new(layout.width, layout.height) }.expect("canvas");
            render_canvas(&mut canvas, &snap, &layout, dpi, Some(0), None);
            assert!(canvas
                .pixels()
                .iter()
                .any(|&px| px != pack_rgb(palette(dark).bg)));
            if let Some(dir) = &dump_dir {
                write_bmp(&dir.join(name), &canvas);
            }
        }
    }
}
