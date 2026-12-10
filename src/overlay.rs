//! 템플릿 영역을 화면에 그려 보여주는 반투명 오버레이 창. 클릭은 통과시킨다.
//! 픽셀마다 알파를 주는 레이어드 창(UpdateLayeredWindow)이라, 영역 바탕만 반투명하고
//! 번호·앱 이름·테두리는 불투명하게 보인다. 다 그린 뒤 한 번에 바꿔 끼우므로 깜빡이지 않는다.
//! 보이는 동안은 그린 그림을 들고 있다가, 드래그 중 강조 영역만 바뀌면 바뀐 부분만 다시 그린다.

use crate::win::{hwnd, wide, H, R};
use std::cell::RefCell;
use std::sync::{Mutex, MutexGuard};
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// 영역 색 (R, G, B). 영역 i(0부터) → COLORS[i % 8]. 편집기(ui/editor.js)의 라이트 8색과 같은 값이어야 한다
/// (테스트가 확인한다). 오버레이는 어떤 테마에서든 이 값을 쓴다.
const COLORS: [[u8; 3]; 8] = [
    [0x2F, 0x6F, 0xEB],
    [0x0F, 0x9D, 0x8C],
    [0xE2, 0x80, 0x1B],
    [0x7D, 0x55, 0xE6],
    [0xD0, 0x40, 0x7A],
    [0x0A, 0x8F, 0xC2],
    [0x6E, 0x8B, 0x1F],
    [0xB5, 0x56, 0x2E],
];
/// 채움 불투명도: 일반은 뒤 창이 비쳐 보이게 옅게, 강조는 한눈에 구분되게 진하게.
const FILL_ALPHA: u8 = 70;
const FILL_ALPHA_HOT: u8 = 130;
/// 테두리 두께(96 DPI 기준 px). 일반은 영역 색, 강조는 흰색, 둘 다 불투명.
const BORDER_PX: i32 = 2;
const BORDER_HOT_PX: i32 = 3;
/// 강조 영역 흰 테두리 바깥에 두르는 영역 색 실선 두께.
const HOT_RING_PX: i32 = 1;
const WHITE: u32 = 0xFFFF_FFFF;
/// 영역을 각 변에서 안으로 들여 그리는 폭. 설정 간격이 0이어도 영역 사이에 8px 틈이 보인다(맞춤 판정은 main.rs, 그대로).
const GUTTER: i32 = 4;
/// 모서리 반경. Win11 창 모서리(8px)와 맞춘다.
const RADIUS: i32 = 8;
/// 번호·앱 이름 뒤 받침 칩: 반투명 어두운 색. 밝은 창 위에서도 흰 글자가 읽힌다.
const CHIP: [u8; 3] = [16, 20, 28];
const CHIP_ALPHA: u8 = 200;
const CHIP_RADIUS: i32 = 10;
/// 칩 안쪽 여백(가로, 세로). 작은 영역에서는 줄어든다.
const CHIP_PAD: (i32, i32) = (20, 14);
/// 칩을 그릴 자리도 없는 아주 작은 영역에서만 글자 둘레에 두르는 어두운 색.
const OUTLINE: [u8; 3] = [16, 24, 40];

#[derive(Clone, PartialEq)]
struct View {
    work: R,
    zones: Vec<R>, // 오버레이 창 기준 좌표
    labels: Vec<String>,
    hot: Option<usize>,
}

static VIEW: Mutex<Option<View>> = Mutex::new(None);

/// 지금 보이는 내용. 다른 곳에서 패닉이 나 잠금이 중독돼도 계속 쓴다(값은 늘 온전한 View다).
fn view() -> MutexGuard<'static, Option<View>> {
    VIEW.lock().unwrap_or_else(|e| e.into_inner())
}

/// 지금 창에 올라가 있는 그림. 숨길 때 버린다(모니터 크기 비트맵을 계속 들고 있지 않게).
struct Painted {
    view: View,
    dpi: u32,
    frame: Frame,
}

thread_local! {
    // 오버레이는 주 스레드(창 메시지·이벤트 훅)에서만 다룬다.
    static PAINTED: RefCell<Option<Painted>> = const { RefCell::new(None) };
}

pub fn create(inst: HINSTANCE) -> H {
    unsafe {
        let class = wide("WinSplitOverlay");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        // 내용은 UpdateLayeredWindow로만 바꾸므로 WM_PAINT가 필요 없다. 처리기가 Rust 코드가 아니라서
        // 이 창의 메시지 처리에서 패닉이 extern "system" 밖으로 나갈 일도 없다.
        wc.lpfnWndProc = Some(DefWindowProcW);
        wc.hInstance = inst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            inst,
            std::ptr::null(),
        ) as H
    }
}

/// 오버레이를 `work` 위에 띄우고 영역을 그린다. 내용이 같으면 아무것도 하지 않는다.
pub fn show(h: H, work: &R, zones: &[R], labels: Vec<String>, hot: Option<usize>) {
    let view = View {
        work: *work,
        zones: zones
            .iter()
            .map(|z| R {
                l: z.l - work.l,
                t: z.t - work.t,
                r: z.r - work.l,
                b: z.b - work.t,
            })
            .collect(),
        labels,
        hot,
    };
    {
        let mut cur = self::view();
        if cur.as_ref() == Some(&view) {
            return;
        }
        *cur = Some(view.clone());
    }
    let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        present(hwnd(h), &view)
    }));
    if let Err(panic) = drawn {
        // 그리다 만 상태가 "이미 보이는 내용"으로 남아 다음 그리기를 막지 않게 모두 비우고 숨긴 뒤 다시 던진다
        // (주 창 처리기가 받아서 기록한다).
        hide(h);
        std::panic::resume_unwind(panic);
    }
}

pub fn hide(h: H) {
    view().take();
    // "보이는 내용"이 비어 있어도 늘 숨긴다. 그리는 도중 다시 불리는 등으로 상태와 창이 어긋났어도 창이 남지 않게
    // (이미 숨은 창이면 비용이 거의 없다).
    unsafe { ShowWindow(hwnd(h), SW_HIDE) };
    // 그리는 도중 다시 불린 경우(창 메시지 재진입)에는 버리지 않는다. 남은 그림은 창에 올라간 내용과 같으므로 다음 show에 그대로 써도 맞다.
    PAINTED.with(|p| p.try_borrow_mut().map(|mut p| p.take()).ok());
}

/// 메모리에 다 그린 뒤 창 내용·위치·크기를 한 번에 바꾸고 보여준다(이전 그림이 잠깐 보이는 일이 없다).
unsafe fn present(h: HWND, v: &View) {
    let dpi = monitor_dpi(&v.work);
    PAINTED.with(|cell| {
        // 재진입으로 이미 그리는 중이면 이번 요청은 건너뛴다(RefCell 이중 대여 패닉 방지).
        let Ok(mut cell) = cell.try_borrow_mut() else {
            return;
        };
        let Some(dirty) = repaint(&mut cell, v, dpi) else {
            return;
        };
        let Some(p) = cell.as_ref() else { return };
        if !upload(h, p, &dirty) {
            // 창이 그림을 받지 않았다(메모리 부족 등). 예전 그림을 보이지 않게 숨기고 상태를 비워,
            // 다음 show가 "같은 내용"으로 건너뛰지 않고 처음부터 그리게 한다.
            *cell = None;
            view().take();
            ShowWindow(h, SW_HIDE);
            return;
        }
        // 그리는 사이에 hide가 불렸으면(재진입) 다시 보이게 하지 않는다.
        if view().is_some() {
            SetWindowPos(
                h,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    });
}

/// 그림의 `dirty` 범위를 레이어드 창에 올린다(창 위치·크기도 함께 맞춘다). 창을 보이게 하지는 않는다.
unsafe fn upload(h: HWND, p: &Painted, dirty: &R) -> bool {
    let pos = POINT {
        x: p.view.work.l,
        y: p.view.work.t,
    };
    let size = SIZE {
        cx: p.frame.w,
        cy: p.frame.h,
    };
    let src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let dirty = RECT {
        left: dirty.l,
        top: dirty.t,
        right: dirty.r,
        bottom: dirty.b,
    };
    let info = UPDATELAYEREDWINDOWINFO {
        cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
        hdcDst: std::ptr::null_mut(),
        pptDst: &pos,
        psize: &size,
        hdcSrc: p.frame.dc,
        pptSrc: &src,
        crKey: 0,
        pblend: &blend,
        dwFlags: ULW_ALPHA,
        prcDirty: &dirty,
    };
    UpdateLayeredWindowIndirect(h, &info) != 0
}

/// `cell`의 그림을 `v`에 맞게 고치고, 다시 그린 범위를 돌려준다.
/// 자리·영역·이름·배율이 그대로고 강조만 바뀌었으면 바뀐 두 영역 범위만 다시 그린다.
unsafe fn repaint(cell: &mut Option<Painted>, v: &View, dpi: u32) -> Option<R> {
    let same = |p: &Painted| {
        p.dpi == dpi
            && p.view.work == v.work
            && p.view.zones == v.zones
            && p.view.labels == v.labels
    };
    let dirty = match cell.as_mut() {
        Some(p) if same(p) => {
            let old = p.view.hot;
            p.view.hot = v.hot;
            [old, v.hot]
                .into_iter()
                .filter(|_| old != v.hot)
                .flatten()
                .filter_map(|i| v.zones.get(i))
                .map(|z| clip(z, p.frame.w, p.frame.h))
                .reduce(|a, b| R {
                    l: a.l.min(b.l),
                    t: a.t.min(b.t),
                    r: a.r.max(b.r),
                    b: a.b.max(b.b),
                })?
        }
        _ => {
            let (w, h) = (v.work.w(), v.work.h());
            // 크기가 같으면 비트맵을 다시 만들지 않고 지워서 쓴다.
            let frame = match cell.take() {
                Some(mut p) if p.frame.w == w && p.frame.h == h => {
                    p.frame.pixels().fill(0);
                    p.frame
                }
                _ => Frame::new(w, h)?,
            };
            *cell = Some(Painted {
                view: v.clone(),
                dpi,
                frame,
            });
            R {
                l: 0,
                t: 0,
                r: w,
                b: h,
            }
        }
    };
    let p = cell.as_mut()?;
    draw(&mut p.frame, v, dpi, &dirty);
    Some(dirty)
}

/// `work`가 있는 모니터의 배율(DPI). 창을 옮기기 전에 그리므로 창이 아니라 모니터에서 읽는다.
unsafe fn monitor_dpi(work: &R) -> u32 {
    let r = RECT {
        left: work.l,
        top: work.t,
        right: work.r,
        bottom: work.b,
    };
    let mon = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST);
    let (mut x, mut y) = (0u32, 0u32);
    if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut x, &mut y) == 0 && x > 0 {
        x
    } else {
        96
    }
}

// ───────────────────────── 그리기 ─────────────────────────

/// 32비트 DIB를 고른 메모리 DC. 픽셀은 위→아래, 알파를 미리 곱한 BGRA.
struct Frame {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl Frame {
    unsafe fn new(w: i32, h: i32) -> Option<Frame> {
        if w <= 0 || h <= 0 {
            return None;
        }
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h; // 위→아래
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return None;
        }
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(dc);
            return None;
        }
        // 새 DIB는 0(완전 투명)으로 채워져 있다.
        let old = SelectObject(dc, bmp);
        Some(Frame {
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
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

fn scale(px: i32, dpi: u32) -> i32 {
    px * dpi as i32 / 96
}

/// 알파를 미리 곱한 BGRA 픽셀.
fn premul([r, g, b]: [u8; 3], a: u8) -> u32 {
    let m = |c: u8| (c as u32 * a as u32 + 127) / 255;
    (a as u32) << 24 | m(r) << 16 | m(g) << 8 | m(b)
}

/// 비트맵 안으로 자른 사각형.
fn clip(r: &R, w: i32, h: i32) -> R {
    R {
        l: r.l.clamp(0, w),
        t: r.t.clamp(0, h),
        r: r.r.clamp(0, w),
        b: r.b.clamp(0, h),
    }
}

fn inset(r: &R, d: i32) -> R {
    R {
        l: r.l + d,
        t: r.t + d,
        r: r.r - d,
        b: r.b - d,
    }
}

/// 영역 안 번호·앱 이름·받침 칩의 크기와 자리.
#[derive(Debug, PartialEq)]
struct Layout {
    num_px: i32,
    /// 번호 한 줄 칸(줄 높이). 숫자는 이 칸의 위 3/8 아래에서 시작한다.
    num: R,
    /// (글자 크기, 자리). 영역이 너무 작으면 앱 이름은 빼고 번호만 보인다.
    label: Option<(i32, R)>,
    /// 받침 칩이 차지할 수 있는 가장 큰 자리. 그릴 때 글자 너비에 맞춰 가로로 줄인다.
    /// 칩을 둘 자리가 없을 만큼 작은 영역이면 없음(글자에 어두운 둘레를 두른다).
    chip: Option<R>,
    /// 칩의 가로 안쪽 여백.
    pad_x: i32,
}

/// 글자 크기 `px`인 Segoe UI 한 줄의 높이(약 1.33배).
fn line(px: i32) -> i32 {
    px * 4 / 3
}

/// 한 줄 칸 안에서 숫자가 실제로 차지하는 위·아래(Segoe UI: 위 ≈0.38em, 기준선 ≈1.08em).
fn digit_top(px: i32) -> i32 {
    px * 3 / 8
}
fn digit_bottom(px: i32) -> i32 {
    px * 27 / 25
}
/// 앱 이름 줄에서 글자가 보이는 높이(대문자·한글 윗선 ~ 아랫내림, ≈0.3em~1.3em). 위 여백은 번호와의 간격에 셈한다.
fn label_bottom(px: i32) -> i32 {
    px * 13 / 10
}

/// 번호(기본 64px)와 앱 이름(기본 18px)을 칩에 담아 영역 가운데에 놓는다.
/// 배율(DPI)만큼 키우되, 작은 영역에서는 넘치지 않게 글자와 칩 여백을 줄인다.
fn layout(z: &R, dpi: u32, has_label: bool) -> Layout {
    // 보이는 영역(GUTTER만큼 들임) 안에서 테두리와 조금 더 띄운 자리.
    let area = inset(z, scale(GUTTER + 4, dpi));
    let (aw, ah) = (area.w().max(0), area.h().max(0));
    let gap = scale(4, dpi);
    // 너비 w, 높이 h 안에 들어가는 (번호 크기, 앱 이름 크기).
    let fit = |w: i32, h: i32| {
        let label_px = scale(18, dpi).min(h / 4);
        let show_label = has_label && label_px >= scale(10, dpi) && w >= label_px * 3;
        let label_h = if show_label {
            gap + label_bottom(label_px)
        } else {
            0
        };
        // 두 자리 번호도 너비에 들어가게(숫자 하나 ≈ 0.58em), 숫자 높이(≈0.7em)가 남은 높이에 들어가게.
        let num_px = scale(64, dpi)
            .min(w * 3 / 4)
            .min((h - label_h).max(0) * 7 / 5)
            .max(1);
        (num_px, show_label.then_some(label_px))
    };
    let pad = (
        scale(CHIP_PAD.0, dpi).min(aw / 8),
        scale(CHIP_PAD.1, dpi).min(ah / 8),
    );
    let with_chip = fit(aw - 2 * pad.0, ah - 2 * pad.1);
    // 칩 안에 넣으면 번호가 너무 작아질 만큼 작은 영역은 칩 없이 글자만(둘레를 둘러) 그린다.
    let chip = with_chip.0 >= scale(16, dpi);
    let ((num_px, label_px), pad) = if chip {
        (with_chip, pad)
    } else {
        (fit(aw, ah), (0, 0))
    };

    // 보이는 글자 덩어리(숫자 윗선 ~ 앱 이름 아랫선)가 영역 한가운데 오게 놓는다.
    let body =
        digit_bottom(num_px) - digit_top(num_px) + label_px.map_or(0, |l| gap + label_bottom(l));
    let body_t = area.t + (ah - body) / 2;
    let nt = body_t - digit_top(num_px);
    let (l, r) = (area.l + pad.0, area.r - pad.0);
    let num = R {
        l,
        t: nt,
        r,
        b: nt + line(num_px),
    };
    let label = label_px.map(|px| {
        let t = nt + digit_bottom(num_px) + gap;
        (
            px,
            R {
                l,
                t,
                r,
                b: t + line(px),
            },
        )
    });
    let chip = chip.then_some(R {
        l: area.l,
        t: body_t - pad.1,
        r: area.r,
        b: body_t + body + pad.1,
    });
    Layout {
        num_px,
        num,
        label,
        chip,
        pad_x: pad.0,
    }
}

unsafe fn font(px: i32, weight: i32) -> HFONT {
    let face = wide("Segoe UI");
    // 4 = ANTIALIASED_QUALITY(회색조). ClearType는 색 번짐이 생기고, 글자 덮임 정도를 한 채널로 읽을 수 없다.
    CreateFontW(-px, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 4, 0, face.as_ptr())
}

/// 글자 한 줄의 너비(px).
unsafe fn text_width(dc: HDC, font: HFONT, s: &str) -> i32 {
    let old = SelectObject(dc, font);
    let s: Vec<u16> = s.encode_utf16().collect();
    let mut size = SIZE { cx: 0, cy: 0 };
    GetTextExtentPoint32W(dc, s.as_ptr(), s.len() as i32, &mut size);
    SelectObject(dc, old);
    size.cx
}

/// `r` 안을 한 색으로 채운다.
fn paint(px: &mut [u32], stride: i32, r: &R, color: u32) {
    if empty(r) {
        return;
    }
    for y in r.t..r.b {
        let row = (y * stride) as usize;
        px[row + r.l as usize..row + r.r as usize].fill(color);
    }
}

/// 두 사각형이 겹치는 부분(없으면 너비나 높이가 0 이하).
fn and(a: &R, b: &R) -> R {
    R {
        l: a.l.max(b.l),
        t: a.t.max(b.t),
        r: a.r.min(b.r),
        b: a.b.min(b.b),
    }
}

fn empty(r: &R) -> bool {
    r.w() <= 0 || r.h() <= 0
}

/// 미리 곱한 픽셀 `src`를 `dst` 위에 얹는다(source-over).
fn over(dst: u32, src: u32) -> u32 {
    let k = 255 - (src >> 24);
    let ch = |s: u32| ((src >> s & 0xFF) + ((dst >> s & 0xFF) * k + 127) / 255) << s;
    ch(24) | ch(16) | ch(8) | ch(0)
}

/// 미리 곱한 세 픽셀을 무게(합 255)대로 섞는다. 각 픽셀이 "채널 ≤ 알파"면 결과도 그렇다.
fn mix(a: u32, wa: u32, b: u32, wb: u32, c: u32, wc: u32) -> u32 {
    let ch = |s: u32| {
        (((a >> s & 0xFF) * wa + (b >> s & 0xFF) * wb + (c >> s & 0xFF) * wc + 127) / 255) << s
    };
    ch(24) | ch(16) | ch(8) | ch(0)
}

/// 둥근 사각형 `r`(반경 `rad`)이 픽셀 (x, y)를 덮는 정도(0~255). 모서리 호는 픽셀 가운데와 원의 거리로 매끄럽게 한다.
fn cover(r: &R, rad: i32, x: i32, y: i32) -> u32 {
    if x < r.l || x >= r.r || y < r.t || y >= r.b {
        return 0;
    }
    let rad = rad.min(r.w() / 2).min(r.h() / 2).max(0) as f32;
    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
    let dx = fx - fx.clamp(r.l as f32 + rad, r.r as f32 - rad);
    let dy = fy - fy.clamp(r.t as f32 + rad, r.b as f32 - rad);
    if dx == 0.0 || dy == 0.0 {
        return 255;
    }
    let d = (dx * dx + dy * dy).sqrt();
    ((rad - d + 0.5).clamp(0.0, 1.0) * 255.0).round() as u32
}

/// 테두리 `bw`를 두른 둥근 사각형 `r`을 `clip` 안에서만 그린다. 픽셀마다 `put(바탕, 바깥 덮임, 안쪽 덮임)`으로
/// 새 값을 정한다(테두리 = 바깥 − 안쪽). 모서리 네 칸만 하나씩 계산하고 나머지 줄은 같은 값이 이어진다.
fn rrect(
    px: &mut [u32],
    stride: i32,
    clip: &R,
    r: &R,
    rad: i32,
    bw: i32,
    put: impl Fn(u32, u32, u32) -> u32,
) {
    let area = and(clip, r);
    if empty(&area) {
        return;
    }
    let rad = rad.min(r.w() / 2).min(r.h() / 2).max(0);
    let bw = bw.max(0);
    let inner = inset(r, bw);
    let inner_rad = (rad - bw).max(0);
    // 모서리 칸의 크기: 바깥 호와 안쪽 호(안쪽 사각형 모서리에서 inner_rad)를 모두 덮는다.
    let k = rad.max(bw);
    for y in area.t..area.b {
        let band = y < r.t + k || y >= r.b - k;
        let row_in = y >= inner.t && y < inner.b;
        let row = (y * stride) as usize;
        for x in area.l..area.r {
            let (co, ci) = if band && (x < r.l + k || x >= r.r - k) {
                (cover(r, rad, x, y), cover(&inner, inner_rad, x, y))
            } else {
                (
                    255,
                    if row_in && x >= inner.l && x < inner.r {
                        255
                    } else {
                        0
                    },
                )
            };
            let p = &mut px[row + x as usize];
            *p = put(*p, co, ci.min(co));
        }
    }
}

/// `dirty` 범위 안만 다시 그린다. 그 범위를 비운 뒤 앞 번호부터 차례로 쌓으므로 전체를 그린 것과 같다.
unsafe fn draw(f: &mut Frame, v: &View, dpi: u32, dirty: &R) {
    let w = f.w;
    let dirty = clip(dirty, w, f.h);
    if empty(&dirty) {
        return;
    }
    paint(f.pixels(), w, &dirty, 0);
    for (i, zone) in v.zones.iter().enumerate() {
        let shape = inset(zone, scale(GUTTER, dpi));
        let area = and(&shape, &dirty);
        if empty(&area) {
            continue;
        }
        let color = COLORS[i % COLORS.len()];
        let hot = v.hot == Some(i);
        if hot {
            // 흰 테두리가 밝은 창 위에서도 보이게 바깥에 영역 색 실선을 한 겹 두른다(GUTTER 안쪽이라 영역 밖은 그대로).
            let ring = scale(HOT_RING_PX, dpi).max(1);
            let outer = inset(&shape, -ring);
            rrect(
                f.pixels(),
                w,
                &and(&outer, &dirty),
                &outer,
                scale(RADIUS, dpi) + ring,
                ring,
                |d, co, ci| mix(premul(color, 255), co - ci, d, 255 - co + ci, 0, 0),
            );
        }
        let (fill, border, bw) = if hot {
            (
                premul(color, FILL_ALPHA_HOT),
                WHITE,
                scale(BORDER_HOT_PX, dpi).max(1),
            )
        } else {
            (
                premul(color, FILL_ALPHA),
                premul(color, 255),
                scale(BORDER_PX, dpi).max(1),
            )
        };
        // 영역끼리 겹치면 뒤 영역이 앞 영역을 가린다(덮인 만큼만, 모서리는 매끄럽게).
        rrect(
            f.pixels(),
            w,
            &area,
            &shape,
            scale(RADIUS, dpi),
            bw,
            |d, co, ci| mix(border, co - ci, fill, ci, d, 255 - co),
        );
        let label = v
            .labels
            .get(i)
            .map(String::as_str)
            .filter(|l| !l.is_empty());
        caption(
            f,
            &layout(zone, dpi, label.is_some()),
            &(i + 1).to_string(),
            label,
            &area,
            dpi,
        );
    }
}

/// 번호와 앱 이름(있으면)을 받침 칩 위에 쓴다. `clip`(영역 ∩ 다시 그릴 범위) 밖은 건드리지 않는다.
/// GDI 글자는 알파를 다루지 못하므로 따로 만든 검은 비트맵에 흰 글자로 써서 덮임 정도만 얻고, 그것으로 섞는다.
unsafe fn caption(f: &mut Frame, lay: &Layout, num: &str, label: Option<&str>, clip: &R, dpi: u32) {
    let fw = f.w;
    let num_font = font(lay.num_px, 700);
    let label = label.zip(lay.label);
    let label_font = label.map(|(_, (px, _))| font(px, 600));
    let chip = lay.chip.map(|c| {
        // 칩은 글자 너비에 맞춘다(긴 이름은 말줄임표로 끝나므로 칸 너비가 최대).
        let mut tw = text_width(f.dc, num_font, num);
        if let (Some((s, _)), Some(lf)) = (label, label_font) {
            tw = tw.max(text_width(f.dc, lf, s));
        }
        let cw = tw.min(lay.num.w()) + 2 * lay.pad_x;
        let l = c.l + (c.w() - cw) / 2;
        R { l, r: l + cw, ..c }
    });
    if let Some(c) = chip {
        let rad = scale(CHIP_RADIUS, dpi);
        rrect(f.pixels(), fw, clip, &c, rad, 0, |d, co, _| {
            over(
                d,
                premul(CHIP, ((CHIP_ALPHA as u32 * co + 127) / 255) as u8),
            )
        });
    }

    // 칩이 없으면 어두운 둘레(빨강 채널)를 먼저 쓰고, 흰 글자(초록 채널)를 그 위에 쓴다.
    let halo = if chip.is_none() {
        (lay.num_px / 16).max(1)
    } else {
        0
    };
    let text_r = R {
        b: label.map_or(lay.num.b, |(_, (_, r))| r.b),
        ..lay.num
    };
    let mr = inset(&text_r, -halo);
    let target = and(&mr, clip);
    if !empty(&target) {
        if let Some(mut mask) = Frame::new(mr.w(), mr.h()) {
            let dc = mask.dc;
            SetBkMode(dc, 1); // TRANSPARENT
            let single = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
            let write = |s: &str, font: HFONT, r: &R, flags: u32| {
                let old = SelectObject(dc, font);
                let s = wide(s);
                let offs: &[(i32, i32)] = if halo > 0 {
                    &[
                        (-halo, -halo),
                        (halo, -halo),
                        (-halo, halo),
                        (halo, halo),
                        (0, 0),
                    ]
                } else {
                    &[(0, 0)]
                };
                for (n, (dx, dy)) in offs.iter().enumerate() {
                    // 마지막(제자리)만 흰색, 나머지는 둘레(빨강).
                    SetTextColor(
                        dc,
                        if n + 1 == offs.len() {
                            0x00FF_FFFF
                        } else {
                            0x0000_00FF
                        },
                    );
                    let mut rc = RECT {
                        left: r.l - mr.l + dx,
                        top: r.t - mr.t + dy,
                        right: r.r - mr.l + dx,
                        bottom: r.b - mr.t + dy,
                    };
                    DrawTextW(dc, s.as_ptr(), -1, &mut rc, flags);
                }
                SelectObject(dc, old);
            };
            write(num, num_font, &lay.num, single);
            if let (Some((s, (_, r))), Some(lf)) = (label, label_font) {
                write(s, lf, &r, single | DT_END_ELLIPSIS);
            }
            GdiFlush(); // 픽셀을 읽기 전에 밀린 GDI 그리기를 끝낸다.
            let mw = mask.w;
            let m = mask.pixels().to_vec();
            let px = f.pixels();
            for y in target.t..target.b {
                for x in target.l..target.r {
                    let mp = m[((y - mr.t) * mw + (x - mr.l)) as usize];
                    let t = mp >> 8 & 0xFF;
                    let o = (mp >> 16 & 0xFF).max(t);
                    if o == 0 {
                        continue;
                    }
                    let p = &mut px[(y * fw + x) as usize];
                    if halo > 0 {
                        *p = over(*p, premul(OUTLINE, o as u8));
                    }
                    *p = over(*p, t * 0x0101_0101);
                }
            }
        }
    }
    DeleteObject(num_font);
    if let Some(lf) = label_font {
        DeleteObject(lf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(l: i32, t: i32, r: i32, b: i32) -> R {
        R { l, t, r, b }
    }

    fn inside(a: &R, outer: &R) -> bool {
        a.l >= outer.l && a.t >= outer.t && a.r <= outer.r && a.b <= outer.b
    }

    #[test]
    fn layout_keeps_default_sizes_in_big_zones_and_scales_with_dpi() {
        let z = r(0, 0, 960, 1040);
        let l = layout(&z, 96, true);
        assert_eq!(l.num_px, 64);
        assert_eq!(l.label.map(|(px, _)| px), Some(18));
        let l2 = layout(&r(0, 0, 1920, 2080), 192, true);
        assert_eq!(l2.num_px, 128);
        assert_eq!(l2.label.map(|(px, _)| px), Some(36));
        // 칩(번호와 이름 덩어리)이 영역 가운데에 있다.
        let c = l.chip.expect("큰 영역에는 칩이 있다");
        assert!(((c.t + c.b) / 2 - 520).abs() <= 2, "{c:?}");
        assert!(((c.l + c.r) / 2 - 480).abs() <= 2, "{c:?}");
    }

    #[test]
    fn layout_never_overflows_small_zones() {
        for dpi in [96, 120, 144, 192] {
            for (w, h) in [
                (400, 300),
                (240, 120),
                (160, 90),
                (120, 60),
                (80, 40),
                (40, 300),
                (300, 30),
                (36, 30),
                (12, 12),
            ] {
                let z = r(100, 50, 100 + w, 50 + h);
                let shape = inset(&z, scale(GUTTER, dpi));
                let l = layout(&z, dpi, true);
                assert!(l.num_px >= 1);
                // 숫자가 실제로 보이는 칸.
                let digits = R {
                    t: l.num.t + digit_top(l.num_px),
                    b: l.num.t + digit_bottom(l.num_px),
                    ..l.num
                };
                if l.num_px > 1 {
                    assert!(inside(&digits, &shape), "{dpi} {w}x{h} {:?}", l);
                }
                if let Some((px, lr)) = l.label {
                    assert!(inside(&lr, &z), "{dpi} {w}x{h} {:?}", l);
                    assert!(lr.t >= digits.b, "앱 이름이 번호와 겹침: {:?}", l);
                    assert!(px >= scale(10, dpi));
                }
                if let Some(c) = l.chip {
                    assert!(
                        inside(&c, &shape),
                        "칩이 영역 밖으로 나감: {dpi} {w}x{h} {:?}",
                        l
                    );
                    let body_b = l.label.map_or(digits.b, |(px, lr)| lr.t + label_bottom(px));
                    assert!(
                        inside(
                            &R {
                                b: body_b,
                                ..digits
                            },
                            &c
                        ),
                        "글자가 칩 밖으로 나감: {dpi} {w}x{h} {:?}",
                        l
                    );
                    assert!(l.num_px >= scale(16, dpi));
                }
                assert!(l.num_px <= scale(64, dpi));
            }
        }
        // 아주 작은 영역은 번호만, 더 작으면 칩도 없이.
        assert_eq!(layout(&r(0, 0, 80, 40), 96, true).label, None);
        assert_eq!(layout(&r(0, 0, 80, 40), 96, false).label, None);
        assert_eq!(layout(&r(0, 0, 36, 30), 96, true).chip, None);
    }

    #[test]
    fn zone_colors_match_the_editor() {
        let js = include_str!("../ui/editor.js");
        for [r, g, b] in COLORS {
            let hex = format!("#{r:02X}{g:02X}{b:02X}");
            assert!(
                js.contains(&hex),
                "ui/editor.js에 영역 색 {hex}이 없음(오버레이와 편집기 색이 갈라짐)"
            );
        }
    }

    /// 오프스크린으로 실제 그리기를 해서 픽셀 알파를 확인한다(화면에는 아무것도 띄우지 않는다).
    /// WINSPLIT_OVERLAY_DUMP=<폴더>를 주면 밝은/어두운 배경에 합성한 그림을 BMP로 남긴다.
    #[test]
    fn offscreen_render_has_translucent_fill_and_opaque_text() {
        for dpi in [96u32, 144] {
            let s = |v: i32| scale(v, dpi);
            let (w, h) = (s(900), s(420));
            let view = View {
                work: r(0, 0, w, h),
                zones: vec![
                    r(s(8), s(8), s(440), s(412)),
                    r(s(452), s(8), s(892), s(204)),
                    r(s(452), s(216), s(672), s(412)),
                    r(s(684), s(216), s(892), s(300)),
                    r(s(684), s(312), s(760), s(352)),
                ],
                labels: vec![
                    "Visual Studio Code".into(),
                    "explorer.exe".into(),
                    "아주 긴 앱 이름이 들어가면 말줄임표로 끝난다 — Microsoft Edge".into(),
                    "notepad.exe".into(),
                    "tiny".into(),
                ],
                hot: Some(1),
            };
            let px = render(&view, dpi);
            let at = |x: i32, y: i32| px[(y * w + x) as usize];

            // 미리 곱한 알파: 어느 채널도 알파보다 클 수 없다.
            for &p in &px {
                let a = p >> 24;
                assert!(
                    (p >> 16 & 0xFF) <= a && (p >> 8 & 0xFF) <= a && (p & 0xFF) <= a,
                    "{p:08x}"
                );
            }
            let (g, rad) = (scale(GUTTER, dpi), scale(RADIUS, dpi));
            assert_eq!(at(s(2), s(2)), 0, "영역 밖은 완전 투명");
            assert_eq!(at(s(446), s(100)), 0, "영역 사이 간격도 투명");
            assert_eq!(at(s(8) + g - 1, s(100)), 0, "영역 안쪽 들임(GUTTER)도 투명");
            let ring = scale(HOT_RING_PX, dpi).max(1);
            assert_eq!(at(s(452) + g - ring - 1, s(100)), 0);
            assert_eq!(
                at(s(452) + g - 1, s(100)),
                premul(COLORS[1], 255),
                "강조 영역 바깥 실선은 영역 색"
            );
            // 둥근 모서리 바깥은 투명, 변 가운데는 테두리.
            for (x, y) in [
                (s(8) + g, s(8) + g),
                (s(440) - g - 1, s(412) - g - 1),
                (s(452) + g - ring, s(8) + g - ring),
                (s(892) - g + ring - 1, s(8) + g - ring),
            ] {
                assert_eq!(at(x, y), 0, "{dpi}dpi 모서리 ({x}, {y})");
            }
            assert!(
                rad > 0 && at(s(8) + g + 1, s(8) + g + 1) >> 24 < 255,
                "모서리 호 안쪽은 반쯤 덮임"
            );
            assert_eq!(
                at(s(8) + g, s(100)),
                premul(COLORS[0], 255),
                "일반 영역 테두리는 영역 색"
            );
            assert_eq!(
                at(s(8) + g + scale(BORDER_PX, dpi) - 1, s(100)),
                premul(COLORS[0], 255)
            );
            assert_eq!(at(s(24), s(24)), premul(COLORS[0], FILL_ALPHA));
            for d in 0..scale(BORDER_HOT_PX, dpi) {
                assert_eq!(at(s(452) + g + d, s(100)), WHITE, "강조 영역 테두리는 흰색");
            }
            assert_eq!(at(s(468), s(24)), premul(COLORS[1], FILL_ALPHA_HOT));
            assert_eq!(
                at(s(468), s(232)),
                premul(COLORS[2], FILL_ALPHA),
                "영역마다 색이 다르다"
            );
            // 글자 뒤 칩은 거의 불투명하다(어떤 배경에서도 흰 글자가 읽힌다).
            for (i, z) in view.zones.iter().enumerate().take(4) {
                let c = layout(z, dpi, true).chip.expect("칩");
                let (cx, cr) = ((c.l + c.r) / 2, scale(CHIP_RADIUS, dpi));
                for y in c.t + cr..c.b - cr {
                    for x in cx - s(6)..cx + s(6) {
                        assert!(
                            at(x, y) >> 24 >= CHIP_ALPHA as u32,
                            "{dpi}dpi 영역 {} 칩 ({x}, {y}) {:08x}",
                            i + 1,
                            at(x, y)
                        );
                    }
                }
            }
            // 번호 글자는 불투명한 흰색 픽셀을 가진다.
            for (i, z) in view.zones.iter().enumerate() {
                let lay = layout(z, dpi, true);
                let n = &lay.num;
                let white = (n.t..n.b)
                    .flat_map(|y| (n.l..n.r).map(move |x| (x, y)))
                    .filter(|&(x, y)| at(x, y) == 0xFFFF_FFFF)
                    .count();
                assert!(white > 0, "{dpi}dpi 영역 {}의 번호가 보이지 않음", i + 1);
            }

            if let Some(dir) = std::env::var_os("WINSPLIT_OVERLAY_DUMP") {
                let dir = std::path::PathBuf::from(dir);
                std::fs::create_dir_all(&dir).unwrap();
                // 왼쪽 위는 흰 바탕, 오른쪽 아래는 어두운 바탕, 가운데는 줄무늬.
                let bg = |x: i32, y: i32| -> [u32; 3] {
                    if (x / s(30) + y / s(30)) % 7 == 3 {
                        [0x80, 0x80, 0x80]
                    } else if x + y < w {
                        [0xF6, 0xF6, 0xF6]
                    } else {
                        [0x1E, 0x1E, 0x1E]
                    }
                };
                let mut rgb = Vec::with_capacity((w * h) as usize);
                for y in 0..h {
                    for x in 0..w {
                        let p = at(x, y);
                        let a = p >> 24;
                        let b = bg(x, y);
                        let c = |shift: u32, i: usize| {
                            ((p >> shift & 0xFF) + b[i] * (255 - a) / 255) as u8
                        };
                        rgb.push([c(16, 0), c(8, 1), c(0, 2)]);
                    }
                }
                save_bmp(&dir.join(format!("overlay-{dpi}dpi.bmp")), w, h, &rgb);
            }
        }
    }

    /// 처음부터 새로 그린 픽셀.
    fn render(v: &View, dpi: u32) -> Vec<u32> {
        let mut cell = None;
        unsafe { repaint(&mut cell, v, dpi) }.unwrap();
        cell.unwrap().frame.pixels().to_vec()
    }

    /// 드래그 중 강조만 바뀔 때 바뀐 부분만 다시 그려도, 처음부터 그린 것과 픽셀 하나까지 같아야 한다.
    /// 영역이 서로 겹치는 템플릿도 확인한다.
    #[test]
    fn partial_repaint_matches_full_repaint() {
        let view = |hot| View {
            work: r(100, 50, 900, 650),
            zones: vec![
                r(0, 0, 400, 600),
                r(400, 0, 800, 300),
                r(400, 300, 800, 600),
                r(300, 200, 600, 450), // 1·2·3번 위에 겹친 영역
                r(500, 100, 560, 140),
            ],
            labels: vec![
                "a.exe".into(),
                String::new(),
                "Third".into(),
                "Overlap".into(),
                "x".into(),
            ],
            hot,
        };
        for dpi in [96, 144] {
            let mut cell = None;
            unsafe { repaint(&mut cell, &view(None), dpi) }.unwrap();
            for hot in [Some(0), Some(3), Some(1), Some(4), Some(2), None, Some(3)] {
                let dirty = unsafe { repaint(&mut cell, &view(hot), dpi) }.unwrap();
                assert!(
                    dirty.w() < 800 || dirty.h() < 600 || hot.is_none(),
                    "강조만 바뀌었는데 전체를 다시 그림: {dirty:?}"
                );
                let partial = cell.as_mut().unwrap().frame.pixels().to_vec();
                assert!(
                    partial == render(&view(hot), dpi),
                    "{dpi}dpi 강조 {hot:?}: 부분 다시 그리기 결과가 다름"
                );
            }
            // 같은 크기의 다른 템플릿으로 바뀌면 비트맵을 지우고 전부 다시 그린다.
            let mut other = view(Some(1));
            other.zones.truncate(2);
            let dirty = unsafe { repaint(&mut cell, &other, dpi) }.unwrap();
            assert_eq!(dirty, r(0, 0, 800, 600));
            assert!(cell.as_mut().unwrap().frame.pixels().to_vec() == render(&other, dpi));
        }
    }

    /// 칩을 둘 자리도 없는 아주 작은 영역: 칩 없이 둘레를 두른 번호가 보이고, 영역 밖으로 번지지 않는다.
    #[test]
    fn tiny_zone_draws_an_outlined_number_without_a_chip() {
        let z = r(10, 10, 46, 40);
        let view = View {
            work: r(0, 0, 60, 50),
            zones: vec![z],
            labels: vec!["app".into()],
            hot: None,
        };
        assert_eq!(layout(&z, 96, true).chip, None);
        let px = render(&view, 96);
        let shape = inset(&z, GUTTER);
        let white = px
            .iter()
            .filter(|&&p| p >> 24 == 255 && (p >> 16 & 0xFF) >= 0xE0)
            .count();
        assert!(white > 0, "번호가 보이지 않음");
        for y in 0..50 {
            for x in 0..60 {
                if !(x >= shape.l && x < shape.r && y >= shape.t && y < shape.b) {
                    assert_eq!(
                        px[(y * 60 + x) as usize],
                        0,
                        "({x}, {y})가 영역 밖인데 칠해짐"
                    );
                }
            }
        }
    }

    /// 레이어드 창이 그림을 받아들이는지 확인한다. 창은 화면 밖 좌표에 두고 끝까지 보이게 하지 않는다.
    #[test]
    fn layered_window_accepts_the_frame_while_hidden() {
        unsafe {
            let inst =
                windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
            let h = hwnd(create(inst));
            assert!(!h.is_null());
            let at = |x, hot| View {
                work: r(x, -32000, x + 64, -32000 + 48),
                zones: vec![r(0, 0, 32, 48), r(32, 0, 64, 48)],
                labels: vec![String::new(), String::new()],
                hot,
            };
            let mut cell = None;
            let dirty = repaint(&mut cell, &at(-32000, None), 96).unwrap();
            assert!(
                upload(h, cell.as_ref().unwrap(), &dirty),
                "전체 올리기 실패"
            );
            let dirty = repaint(&mut cell, &at(-32000, Some(1)), 96).unwrap();
            assert_eq!(dirty, r(32, 0, 64, 48));
            assert!(
                upload(h, cell.as_ref().unwrap(), &dirty),
                "부분 올리기 실패"
            );
            assert_eq!(IsWindowVisible(h), 0, "테스트 창이 보이면 안 됨");
            DestroyWindow(h);
        }
    }

    /// VIEW(전역)를 쓰는 테스트끼리 동시에 돌지 않게 한다.
    static SERIAL: Mutex<()> = Mutex::new(());

    /// 창이 그림을 받지 않으면(여기서는 창 핸들이 없음) 보이는 내용과 그림을 비워, 다음 show가 처음부터 그린다.
    #[test]
    fn a_rejected_frame_clears_the_state() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let work = r(-32000, -32000, -32000 + 64, -32000 + 48);
        let zones = [r(-32000, -32000, -31968, -31952)];
        show(0, &work, &zones, vec![String::new()], None);
        assert!(view().is_none(), "실패한 내용이 '보이는 중'으로 남음");
        assert!(PAINTED.with(|p| p.borrow().is_none()), "실패한 그림이 남음");
        // 같은 내용을 다시 보여 달라고 하면 건너뛰지 않고 다시 그린다(그리고 또 비운다).
        show(0, &work, &zones, vec![String::new()], None);
        assert!(view().is_none());
    }

    /// 다른 곳의 패닉으로 VIEW 잠금이 중독돼도 show/hide가 계속 동작한다. 창은 화면 밖에 두고 끝에 숨긴다.
    #[test]
    fn show_and_hide_survive_a_poisoned_lock() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let _ = std::thread::spawn(|| {
            let _guard = VIEW.lock();
            panic!("잠금을 쥔 채 패닉(의도한 것)");
        })
        .join();
        assert!(VIEW.is_poisoned());
        unsafe {
            let inst =
                windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
            let h = create(inst);
            let work = r(-32000, -32000, -32000 + 64, -32000 + 48);
            let zones = [r(-32000, -32000, -31968, -31952)];
            show(h, &work, &zones, vec![String::new()], None);
            assert!(view().is_some());
            hide(h);
            assert!(view().is_none());
            assert_eq!(IsWindowVisible(hwnd(h)), 0);
            DestroyWindow(hwnd(h));
        }
    }

    fn save_bmp(path: &std::path::Path, w: i32, h: i32, rgb: &[[u8; 3]]) {
        let stride = ((w * 3 + 3) & !3) as usize;
        let size = 54 + stride * h as usize;
        let mut out = Vec::with_capacity(size);
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&(size as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&54u32.to_le_bytes());
        out.extend_from_slice(&40u32.to_le_bytes());
        out.extend_from_slice(&w.to_le_bytes());
        out.extend_from_slice(&h.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&24u16.to_le_bytes());
        out.extend_from_slice(&[0u8; 24]);
        for y in (0..h).rev() {
            let row = &rgb[(y * w) as usize..((y + 1) * w) as usize];
            let start = out.len();
            for [r, g, b] in row {
                out.extend_from_slice(&[*b, *g, *r]);
            }
            out.resize(start + stride, 0);
        }
        std::fs::write(path, out).unwrap();
    }
}
