//! 앱 아이콘을 작은 PNG data URL로 만든다. 편집기 화면이 앱 타일에 그린다.
//! 셸이 탐색기에서 보여 주는 아이콘(실행 파일 자체, 문서·URL이면 연결 프로그램)을 그대로 쓰고,
//! 새 크레이트 없이 무압축 PNG(저장 블록 deflate)로 담는다. 48×48이면 한 장에 base64로 약 12KB다.

use crate::win::wide;
use serde_json::{Map, Value};
use std::ffi::c_void;
use windows_sys::core::GUID;
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows_sys::Win32::Storage::FileSystem::{SearchPathW, FILE_ATTRIBUTE_NORMAL};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{
    Common::ITEMIDLIST, SHGetFileInfoW, SHGetImageList, SHParseDisplayName, SHFILEINFOW,
    SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES,
    SHIL_EXTRALARGE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL, HICON};

// The worker deduplicates paths for the editor's lifetime. Keep only one copy of each PNG.
pub fn icons(paths: &[String]) -> Map<String, Value> {
    let mut map = Map::new();
    let Some(_com) = crate::bundle::ComApartment::init() else {
        return map;
    };
    let list = ImageList::new();
    let Some(mut scratch) = Scratch::new() else {
        return map;
    };
    for path in paths {
        let Some(icon) = shell_icon(list.as_ref(), path) else {
            continue;
        };
        let Some(rgba) = scratch.render(&icon) else {
            continue;
        };
        let png = png(SIDE as u32, SIDE as u32, &rgba);
        let url = format!("data:image/png;base64,{}", base64(&png));
        map.insert(path.to_lowercase(), Value::String(url));
    }
    map
}

struct ShellIcon(HICON);

impl Drop for ShellIcon {
    fn drop(&mut self) {
        unsafe { DestroyIcon(self.0) };
    }
}

struct Pidl(*mut ITEMIDLIST);

impl Drop for Pidl {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(self.0.cast()) };
    }
}

fn shell_icon(list: Option<&ImageList>, path: &str) -> Option<ShellIcon> {
    let p = path.trim().trim_matches('"').trim();
    if p.is_empty() || p.contains('\0') {
        return None;
    }
    let full = crate::bundle::expand_env_string(p);
    let lower = full.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return shell(list, ".html", SHGFI_USEFILEATTRIBUTES);
    }
    if lower.starts_with("shell:") {
        return shell(list, &full, SHGFI_PIDL);
    }
    if std::path::Path::new(&full).exists() {
        return shell(list, &full, 0).or_else(|| by_extension(list, &full));
    }
    if !full.contains(['\\', '/', ':']) {
        if let Some(found) = search(&full) {
            return shell(list, &found, 0);
        }
    }
    by_extension(list, &full)
}

fn by_extension(list: Option<&ImageList>, path: &str) -> Option<ShellIcon> {
    if path.contains("://") {
        return None;
    }
    let ext = std::path::Path::new(path).extension()?.to_str()?;
    if ext.is_empty() || ext.len() > 8 || !ext.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    shell(list, &format!(".{ext}"), SHGFI_USEFILEATTRIBUTES)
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

struct ImageList(*mut c_void);

impl ImageList {
    fn new() -> Option<Self> {
        let mut list = std::ptr::null_mut();
        let hr = unsafe { SHGetImageList(SHIL_EXTRALARGE as i32, &IID_IMAGE_LIST, &mut list) };
        if hr < 0 || list.is_null() {
            None
        } else {
            Some(Self(list))
        }
    }

    fn vtable(&self) -> &ImageListVtbl {
        unsafe { &**(self.0 as *mut *const ImageListVtbl) }
    }

    fn icon(&self, index: i32) -> Option<ShellIcon> {
        let mut handle = std::ptr::null_mut();
        let hr = unsafe { (self.vtable().get_icon)(self.0, index, ILD_TRANSPARENT, &mut handle) };
        if hr < 0 || handle.is_null() {
            None
        } else {
            Some(ShellIcon(handle))
        }
    }
}

impl Drop for ImageList {
    fn drop(&mut self) {
        unsafe { (self.vtable().release)(self.0) };
    }
}

fn shell(list: Option<&ImageList>, path: &str, extra: u32) -> Option<ShellIcon> {
    let path = wide(path);
    let mut pidl = Pidl(std::ptr::null_mut());
    unsafe {
        // When SHGFI_PIDL is set the first argument is an absolute PIDL, not a string.
        let item = if extra & SHGFI_PIDL != 0 {
            if SHParseDisplayName(
                path.as_ptr(),
                std::ptr::null_mut(),
                &mut pidl.0,
                0,
                std::ptr::null_mut(),
            ) < 0
                || pidl.0.is_null()
            {
                return None;
            }
            pidl.0.cast::<u16>().cast_const()
        } else {
            path.as_ptr()
        };
        let size = std::mem::size_of::<SHFILEINFOW>() as u32;
        if let Some(list) = list {
            let mut sfi: SHFILEINFOW = std::mem::zeroed();
            if SHGetFileInfoW(
                item,
                FILE_ATTRIBUTE_NORMAL,
                &mut sfi,
                size,
                SHGFI_SYSICONINDEX | extra,
            ) != 0
            {
                if let Some(icon) = list.icon(sfi.iIcon) {
                    return Some(icon);
                }
            }
        }
        let mut sfi: SHFILEINFOW = std::mem::zeroed();
        if SHGetFileInfoW(
            item,
            FILE_ATTRIBUTE_NORMAL,
            &mut sfi,
            size,
            SHGFI_ICON | SHGFI_LARGEICON | extra,
        ) != 0
            && !sfi.hIcon.is_null()
        {
            return Some(ShellIcon(sfi.hIcon));
        }
    }
    None
}

const SIDE: i32 = 48;
const IMAGE_BYTES: usize = (SIDE * SIDE * 4) as usize;

// Two stacked backgrounds in a single top-down DIB, reused across the batch.
struct Scratch {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        unsafe {
            if !self.old.is_null() {
                SelectObject(self.dc, self.old);
            }
            if !self.bmp.is_null() {
                DeleteObject(self.bmp);
            }
            DeleteDC(self.dc);
        }
    }
}

impl Scratch {
    fn new() -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let mut scratch = Self {
                dc,
                bmp: std::ptr::null_mut(),
                old: std::ptr::null_mut(),
                bits: std::ptr::null_mut(),
            };
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIDE,
                biHeight: -2 * SIDE,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits = std::ptr::null_mut();
            scratch.bmp =
                CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if scratch.bmp.is_null() || bits.is_null() {
                return None;
            }
            scratch.bits = bits.cast();
            scratch.old = SelectObject(dc, scratch.bmp);
            if scratch.old.is_null() {
                None
            } else {
                Some(scratch)
            }
        }
    }

    fn render(&mut self, icon: &ShellIcon) -> Option<Vec<u8>> {
        unsafe {
            let pixels = std::slice::from_raw_parts_mut(self.bits, 2 * IMAGE_BYTES);
            pixels[..IMAGE_BYTES].fill(0);
            pixels[IMAGE_BYTES..].fill(255);
            let draw = |top| {
                DrawIconEx(
                    self.dc,
                    0,
                    top,
                    icon.0,
                    SIDE,
                    SIDE,
                    0,
                    std::ptr::null_mut(),
                    DI_NORMAL,
                ) != 0
            };
            let ok = draw(0) && draw(SIDE);
            GdiFlush();
            if !ok {
                return None;
            }
            let pixels = std::slice::from_raw_parts(self.bits, 2 * IMAGE_BYTES);
            let (black, white) = pixels.split_at(IMAGE_BYTES);
            Some(unblend(black, white))
        }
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

const CRC32_TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < table.len() {
        let mut crc = i as u32;
        let mut j = 0;
        while j < 8 {
            crc = (crc >> 1) ^ if crc & 1 != 0 { 0xEDB8_8320 } else { 0 };
            j += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
};

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc = (crc >> 8) ^ CRC32_TABLE[(crc as u8 ^ byte) as usize];
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    // At most 5552 bytes fit in the worst-case u32 sum before reduction.
    for block in data.chunks(5552) {
        for &byte in block {
            a += byte as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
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
    fn delayed_adler_reduction_matches_the_bytewise_sum() {
        let data = vec![255u8; 5552 * 3 + 1];
        let (mut a, mut b) = (1u32, 0u32);
        for &byte in &data {
            a = (a + byte as u32) % 65521;
            b = (b + a) % 65521;
        }
        assert_eq!(adler32(&data), (b << 16) | a);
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
            "shell:Desktop".into(),
            "https://example.com".into(),
            "C:\\없는\\문서.txt".into(),
        ]);
        for key in [
            "notepad.exe",
            "shell:desktop",
            "https://example.com",
            "c:\\없는\\문서.txt",
        ] {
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
