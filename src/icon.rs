//! 앱 아이콘을 작은 PNG data URL로 만든다. 편집기 화면이 앱 타일에 그린다.
//! 셸이 탐색기에서 보여 주는 아이콘(실행 파일 자체, 문서·URL이면 연결 프로그램)을 그대로 쓰고,
//! 새 크레이트 없이 무압축 PNG(저장 블록 deflate)로 담는다. 48×48이면 한 장에 base64로 약 12KB다.

use crate::win::wide;
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{LazyLock, Mutex};
use windows_sys::core::GUID;
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetObjectW,
    SelectObject, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::Storage::FileSystem::{SearchPathW, FILE_ATTRIBUTE_NORMAL};
use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows_sys::Win32::UI::Shell::{
    SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_SYSICONINDEX,
    SHGFI_USEFILEATTRIBUTES, SHIL_EXTRALARGE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, DrawIconEx, GetIconInfo, DI_NORMAL, HICON, ICONINFO,
};

/// 경로(소문자) → data URL. 못 얻은 경로도 None으로 기억해 다시 시도하지 않는다.
static CACHE: LazyLock<Mutex<HashMap<String, Option<String>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 여러 경로의 아이콘을 `{소문자 경로: data URL}`로 모은다. 아이콘이 없는 경로는 빠진다.
/// 셸 함수가 COM을 쓰므로 이 스레드에서 COM을 켜고 끝나면 끈다(편집기는 별도 스레드에서 부른다).
pub fn icons(paths: &[String]) -> Map<String, Value> {
    let com = unsafe { CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) } >= 0;
    let mut map = Map::new();
    for p in paths {
        if let Some(url) = data_url(p) {
            map.insert(p.to_lowercase(), Value::String(url));
        }
    }
    if com {
        unsafe { CoUninitialize() };
    }
    map
}

fn data_url(path: &str) -> Option<String> {
    let key = path.to_lowercase();
    if let Some(hit) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return hit.clone();
    }
    let url = shell_icon(path).and_then(|icon| {
        let image = render(icon);
        unsafe { DestroyIcon(icon) };
        let (w, h, rgba) = image?;
        Some(format!(
            "data:image/png;base64,{}",
            base64(&png(w, h, &rgba))
        ))
    });
    CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, url.clone());
    url
}

// ───────────────────────── 셸 아이콘 얻기 ─────────────────────────

/// 경로에 맞는 아이콘. 있는 파일이면 그 파일의 아이콘, http(s) 주소면 기본 브라우저(.html 연결) 아이콘,
/// 없는 파일이면 확장자에 연결된 프로그램 아이콘. 실행 파일 이름만 있으면(notepad.exe) PATH에서 찾는다.
fn shell_icon(path: &str) -> Option<HICON> {
    let p = path.trim().trim_matches('"').trim();
    if p.is_empty() {
        return None;
    }
    let lower = p.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return shell(".html", true);
    }
    let full = expand(p);
    if std::path::Path::new(&full).exists() {
        return shell(&full, false).or_else(|| by_extension(&full));
    }
    if !full.contains(['\\', '/', ':']) {
        if let Some(found) = search(&full) {
            return shell(&found, false);
        }
    }
    // shell:AppsFolder\… 같은 셸 경로는 셸이 직접 알아볼 수 있으면 쓴다.
    if lower.starts_with("shell:") {
        return shell(p, false);
    }
    by_extension(&full)
}

/// 확장자의 연결 프로그램 아이콘. 확장자처럼 보이지 않으면(스토어 앱 ID 등) 빈 문서 아이콘 대신 None.
fn by_extension(path: &str) -> Option<HICON> {
    if path.contains("://") {
        return None;
    }
    let ext = std::path::Path::new(path).extension()?.to_str()?;
    if ext.is_empty() || ext.len() > 8 || !ext.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    shell(&format!(".{ext}"), true)
}

/// %환경변수%를 푼다.
fn expand(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let src = wide(s);
    let mut buf = vec![0u16; 1024];
    let n = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) }
        as usize;
    if n == 0 || n > buf.len() {
        return s.to_string();
    }
    String::from_utf16_lossy(&buf[..n - 1])
}

/// 실행 파일 이름을 시스템 폴더·PATH에서 찾는다(확장자가 없으면 .exe를 붙여 본다).
fn search(name: &str) -> Option<String> {
    let (n, ext) = (wide(name), wide(".exe"));
    let mut buf = [0u16; 1024];
    let len = unsafe {
        SearchPathW(
            std::ptr::null(),
            n.as_ptr(),
            ext.as_ptr(),
            buf.len() as u32,
            buf.as_mut_ptr(),
            std::ptr::null_mut(),
        )
    } as usize;
    (len > 0 && len < buf.len()).then(|| String::from_utf16_lossy(&buf[..len]))
}

/// IImageList {46EB5926-582E-4017-9FDF-E8998DAA0950}
const IID_IMAGE_LIST: GUID = GUID::from_u128(0x46eb5926_582e_4017_9fdf_e8998daa0950);
const ILD_TRANSPARENT: u32 = 1;

/// IImageList의 앞부분 함수 표(IUnknown 3개 + Add…Remove 7개 + GetIcon).
#[repr(C)]
struct ImageListVtbl {
    _query_interface: usize,
    _add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    _skip: [usize; 7],
    get_icon: unsafe extern "system" fn(*mut c_void, i32, u32, *mut HICON) -> i32,
}

/// 셸 아이콘. 48px(시스템 "아주 큰 아이콘" 목록)을 먼저 쓰고, 안 되면 SHGFI_LARGEICON(32px)으로 받는다.
/// `by_attributes`면 파일이 없어도 이름(확장자)만으로 찾는다.
fn shell(path: &str, by_attributes: bool) -> Option<HICON> {
    let p = wide(path);
    let extra = if by_attributes {
        SHGFI_USEFILEATTRIBUTES
    } else {
        0
    };
    let mut sfi: SHFILEINFOW = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<SHFILEINFOW>() as u32;
    unsafe {
        if SHGetFileInfoW(
            p.as_ptr(),
            FILE_ATTRIBUTE_NORMAL,
            &mut sfi,
            size,
            SHGFI_SYSICONINDEX | extra,
        ) != 0
        {
            let mut list: *mut c_void = std::ptr::null_mut();
            if SHGetImageList(SHIL_EXTRALARGE as i32, &IID_IMAGE_LIST, &mut list) >= 0
                && !list.is_null()
            {
                let vtbl = &**(list as *mut *const ImageListVtbl);
                let mut icon: HICON = std::ptr::null_mut();
                let hr = (vtbl.get_icon)(list, sfi.iIcon, ILD_TRANSPARENT, &mut icon);
                (vtbl.release)(list);
                if hr >= 0 && !icon.is_null() {
                    return Some(icon);
                }
            }
        }
        let mut sfi: SHFILEINFOW = std::mem::zeroed();
        if SHGetFileInfoW(
            p.as_ptr(),
            FILE_ATTRIBUTE_NORMAL,
            &mut sfi,
            size,
            SHGFI_ICON | SHGFI_LARGEICON | extra,
        ) != 0
            && !sfi.hIcon.is_null()
        {
            return Some(sfi.hIcon);
        }
    }
    None
}

// ───────────────────────── 아이콘 → RGBA ─────────────────────────

/// 아이콘의 원래 크기(픽셀).
fn icon_size(icon: HICON) -> Option<(i32, i32)> {
    unsafe {
        let mut ii: ICONINFO = std::mem::zeroed();
        if GetIconInfo(icon, &mut ii) == 0 {
            return None;
        }
        let mut bm: BITMAP = std::mem::zeroed();
        let size = std::mem::size_of::<BITMAP>() as i32;
        let got = if !ii.hbmColor.is_null() {
            GetObjectW(ii.hbmColor, size, &mut bm as *mut BITMAP as *mut c_void) != 0
        } else {
            // 흑백 아이콘: 마스크 위아래 절반이 AND/XOR 마스크다.
            GetObjectW(ii.hbmMask, size, &mut bm as *mut BITMAP as *mut c_void) != 0 && {
                bm.bmHeight /= 2;
                true
            }
        };
        if !ii.hbmColor.is_null() {
            DeleteObject(ii.hbmColor);
        }
        if !ii.hbmMask.is_null() {
            DeleteObject(ii.hbmMask);
        }
        (got && bm.bmWidth > 0 && bm.bmHeight > 0)
            .then_some((bm.bmWidth.min(256), bm.bmHeight.min(256)))
    }
}

/// 아이콘을 검은 바탕과 흰 바탕에 한 번씩 그려 투명도를 되살린다. 알파 채널이 있는 아이콘도,
/// 마스크만 있는 옛 아이콘도 같은 방법으로 처리된다. 결과는 위→아래 RGBA.
fn render(icon: HICON) -> Option<(u32, u32, Vec<u8>)> {
    let (w, h) = icon_size(icon)?;
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return None;
        }
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // 위→아래
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bmp);
        let len = (w * h * 4) as usize;
        let draw_on = |bg: u8| {
            let px = std::slice::from_raw_parts_mut(bits as *mut u8, len);
            px.fill(bg);
            let ok = DrawIconEx(dc, 0, 0, icon, w, h, 0, std::ptr::null_mut(), DI_NORMAL) != 0;
            GdiFlush();
            ok.then(|| std::slice::from_raw_parts(bits as *const u8, len).to_vec())
        };
        let black = draw_on(0x00);
        let white = draw_on(0xFF);
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        Some((w as u32, h as u32, unblend(&black?, &white?)))
    }
}

/// 검은 바탕·흰 바탕에 그린 BGRA 두 장에서 RGBA를 구한다.
/// 바탕 b 위에 색 c, 투명도 a로 그리면 c·a + b·(1-a)이므로 두 장의 차이가 255·(1-a)다.
fn unblend(black: &[u8], white: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(black.len());
    for (k, w) in black
        .as_chunks::<4>()
        .0
        .iter()
        .zip(white.as_chunks::<4>().0)
    {
        let diff: u32 = (0..3)
            .map(|i| w[i].saturating_sub(k[i]) as u32)
            .sum::<u32>()
            / 3;
        let a = 255 - diff.min(255);
        let color = |c: u8| {
            (c as u32 * 255)
                .checked_div(a)
                .map_or(0, |v| v.min(255) as u8)
        };
        out.extend_from_slice(&[color(k[2]), color(k[1]), color(k[0]), a as u8]);
    }
    out
}

// ───────────────────────── PNG · base64 ─────────────────────────

/// RGBA(위→아래) 이미지를 PNG로. 필터 없음 + 무압축 deflate라 작은 아이콘에 충분하다.
pub fn png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let stride = w as usize * 4;
    let mut raw = Vec::with_capacity((stride + 1) * h as usize);
    for row in rgba.chunks(stride.max(1)).take(h as usize) {
        raw.push(0); // 필터 종류: 없음
        raw.extend_from_slice(row);
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8비트, RGBA, deflate, 기본 필터, 인터레이스 없음
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &zlib_stored(&raw));
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// zlib 스트림: 헤더 + 저장(무압축) 블록들 + Adler-32. 블록 하나는 최대 65535바이트.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = if data.is_empty() {
        vec![&[]]
    } else {
        data.chunks(65535).collect()
    };
    for (i, b) in blocks.iter().enumerate() {
        out.push((i + 1 == blocks.len()) as u8); // BFINAL, BTYPE=00
        let len = b.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(b);
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() {
                T[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648_vectors() {
        for (input, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(input.as_bytes()), expected, "{input}");
        }
    }

    #[test]
    fn checksums_match_known_values() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(adler32(b""), 1);
    }

    #[test]
    fn png_has_signature_header_and_valid_chunks() {
        let png = png(1, 1, &[0, 0, 0, 0]);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        // 널리 쓰이는 1×1 투명 PNG와 IHDR(크기·형식·CRC)까지 같다.
        assert!(base64(&png).starts_with("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJ"));
        // 모든 청크의 CRC가 맞고, IEND로 끝난다.
        let mut at = 8;
        let mut kinds = Vec::new();
        while at < png.len() {
            let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            let body = &png[at + 4..at + 8 + len];
            let crc = u32::from_be_bytes(png[at + 8 + len..at + 12 + len].try_into().unwrap());
            assert_eq!(crc32(body), crc);
            kinds.push(String::from_utf8(body[..4].to_vec()).unwrap());
            at += 12 + len;
        }
        assert_eq!(kinds, ["IHDR", "IDAT", "IEND"]);
        assert_eq!(
            &png[png.len() - 8..],
            &[0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82]
        );
    }

    /// 저장 블록만 있는 zlib 스트림을 풀어 본다(헤더·블록 길이·Adler-32 확인).
    fn inflate_stored(z: &[u8]) -> Vec<u8> {
        assert_eq!(
            ((z[0] as u32) << 8 | z[1] as u32) % 31,
            0,
            "zlib 헤더 검사값"
        );
        assert_eq!(z[0] & 0x0F, 8, "deflate");
        let (mut at, mut out) = (2, Vec::new());
        loop {
            let last = z[at] & 1 == 1;
            assert_eq!(z[at] >> 1 & 3, 0, "저장 블록");
            let len = u16::from_le_bytes([z[at + 1], z[at + 2]]);
            let nlen = u16::from_le_bytes([z[at + 3], z[at + 4]]);
            assert_eq!(len, !nlen);
            out.extend_from_slice(&z[at + 5..at + 5 + len as usize]);
            at += 5 + len as usize;
            if last {
                break;
            }
        }
        assert_eq!(
            u32::from_be_bytes(z[at..at + 4].try_into().unwrap()),
            adler32(&out)
        );
        assert_eq!(at + 4, z.len());
        out
    }

    #[test]
    fn zlib_stream_round_trips_across_block_boundaries() {
        for n in [0usize, 1, 65535, 65536, 140_000] {
            let data: Vec<u8> = (0..n).map(|i| (i * 7 % 251) as u8).collect();
            assert_eq!(inflate_stored(&zlib_stored(&data)), data, "{n}바이트");
        }
    }

    #[test]
    fn png_rows_start_with_a_filter_byte() {
        let rgba: Vec<u8> = (0..2 * 3 * 4).map(|i| i as u8).collect();
        let png = png(2, 3, &rgba);
        let idat_len = u32::from_be_bytes(png[33..37].try_into().unwrap()) as usize;
        assert_eq!(&png[37..41], b"IDAT");
        let raw = inflate_stored(&png[41..41 + idat_len]);
        assert_eq!(raw.len(), 3 * (1 + 8));
        for (r, row) in raw.chunks(9).enumerate() {
            assert_eq!(row[0], 0);
            assert_eq!(&row[1..], &rgba[r * 8..r * 8 + 8]);
        }
    }

    #[test]
    fn transparency_is_recovered_from_black_and_white_backgrounds() {
        // BGRA: 불투명 빨강, 완전 투명, 반투명(50%) 파랑.
        let black = [0, 0, 200, 0, 0, 0, 0, 0, 128, 0, 0, 0];
        let white = [0, 0, 200, 0, 255, 255, 255, 0, 255, 127, 127, 0];
        assert_eq!(
            unblend(&black, &white),
            [200, 0, 0, 255, 0, 0, 0, 0, 0, 0, 255, 128]
        );
    }

    #[test]
    #[ignore = "실제 셸 아이콘을 읽는다(데스크톱 세션 필요)"]
    fn notepad_icon_becomes_a_png_data_url() {
        let map = icons(&[
            "notepad.exe".into(),
            "https://example.com".into(),
            "C:\\없는\\문서.txt".into(),
        ]);
        for key in ["notepad.exe", "https://example.com", "c:\\없는\\문서.txt"] {
            let url = map
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("{key}"));
            assert!(
                url.starts_with("data:image/png;base64,iVBORw0KGgo"),
                "{key}"
            );
        }
    }
}
