//! 설정 파일(%APPDATA%\WindowSplit\config.json) 모델과 단축키 문자열 해석.

use crate::lang::M;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;

pub const MAX_GAP: i32 = 64;

/// 드래그 배치 수정 키 비트마스크.
pub const DRAG_SHIFT: u8 = 1 << 0;
pub const DRAG_CTRL: u8 = 1 << 1;
pub const DRAG_ALT: u8 = 1 << 2;

/// 창 드래그 시 영역 오버레이를 표시하는 조건.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragMode {
    /// 드래그 배치를 사용하지 않음.
    Off,
    /// 수정 키 없이 드래그하면 항상 표시.
    Always,
    /// 지정한 수정 키들을 모두 누른 채 드래그할 때 표시(0이 아닌 비트마스크).
    Keys(u8),
}

impl DragMode {
    /// 설정 문자열을 해석한다. "off"/"disabled"는 사용 안 함, ""/"none"은 항상 표시,
    /// "shift"/"ctrl"/"alt"의 단일·"+" 조합은 해당 키 조합. 알 수 없는 값은 안전하게 Shift로 본다.
    pub fn parse(modifier: &str) -> Self {
        let raw = modifier.trim();
        if raw.is_empty() || raw.eq_ignore_ascii_case("none") {
            return Self::Always;
        }
        if raw.eq_ignore_ascii_case("off") || raw.eq_ignore_ascii_case("disabled") {
            return Self::Off;
        }
        let mut mask = 0u8;
        let mut count = 0usize;
        for part in raw.split('+') {
            let token = part.trim();
            if token.is_empty() {
                return Self::Keys(DRAG_SHIFT);
            }
            count += 1;
            if token.eq_ignore_ascii_case("shift") {
                mask |= DRAG_SHIFT;
            } else if token.eq_ignore_ascii_case("ctrl") || token.eq_ignore_ascii_case("control") {
                mask |= DRAG_CTRL;
            } else if token.eq_ignore_ascii_case("alt") {
                mask |= DRAG_ALT;
            } else {
                return Self::Keys(DRAG_SHIFT);
            }
        }
        if count > 0 && mask != 0 {
            Self::Keys(mask)
        } else {
            Self::Keys(DRAG_SHIFT)
        }
    }

    /// 설정 파일(`drag_modifier`)에 저장할 정규 문자열.
    pub fn as_config(self) -> String {
        match self {
            Self::Off => "off".into(),
            Self::Always => "none".into(),
            Self::Keys(mask) => {
                let mut parts = Vec::with_capacity(3);
                if mask & DRAG_CTRL != 0 {
                    parts.push("ctrl");
                }
                if mask & DRAG_ALT != 0 {
                    parts.push("alt");
                }
                if mask & DRAG_SHIFT != 0 {
                    parts.push("shift");
                }
                if parts.is_empty() {
                    "off".into()
                } else {
                    parts.join("+")
                }
            }
        }
    }

    /// UI 표기용 키 이름(예: "Shift", "Ctrl+Shift", "Ctrl+Alt+Shift"). 키가 없으면 None.
    pub fn keys_label(self) -> Option<String> {
        let Self::Keys(mask) = self else {
            return None;
        };
        let mut parts = Vec::with_capacity(3);
        if mask & DRAG_CTRL != 0 {
            parts.push("Ctrl");
        }
        if mask & DRAG_ALT != 0 {
            parts.push("Alt");
        }
        if mask & DRAG_SHIFT != 0 {
            parts.push("Shift");
        }
        (!parts.is_empty()).then(|| parts.join("+"))
    }

    pub fn has_key(self, bit: u8) -> bool {
        matches!(self, Self::Keys(mask) if mask & bit != 0)
    }

    /// 수정 키 하나를 켜거나 끈다. Off/Always 상태에서는 해당 키만 켜고,
    /// 마지막 남은 키를 끄면 Off가 된다.
    pub fn toggle_key(self, bit: u8) -> Self {
        match self {
            Self::Off | Self::Always => Self::Keys(bit),
            Self::Keys(mask) => {
                let next = mask ^ bit;
                if next == 0 {
                    Self::Off
                } else {
                    Self::Keys(next)
                }
            }
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// 시작할 때 활성화할 템플릿 이름.
    pub active: String,
    /// 영역 사이 간격(픽셀).
    pub gap: i32,
    /// 드래그 중 영역 표시 조건: "off"(사용 안 함) | "none"(항상 표시) | "shift"/"ctrl"/"alt" 단일 또는 "+" 조합(예: "ctrl+shift").
    pub drag_modifier: String,
    /// 표시 언어: "auto"(Windows 표시 언어) | "ko" | "en" | "zh" | "ja".
    #[serde(skip_serializing_if = "is_auto")]
    pub language: String,
    /// 편집기 테마: "auto"(Windows 앱 모드) | "light" | "dark". 모르는 값은 "auto"로 읽는다.
    #[serde(deserialize_with = "theme_value", skip_serializing_if = "is_auto")]
    pub theme: String,
    pub hotkeys: Hotkeys,
    /// 프로그램이 켜질 때, 각 모니터에 적용된 템플릿의 앱 묶음을 자동으로 실행할지.
    #[serde(skip_serializing_if = "is_false")]
    pub launch_on_start: bool,
    /// 편집기에서 고를 수 있는 모니터 번호의 개수. 0이면 처음 편집할 때 연결된 모니터 수로 정해진다.
    /// 한번 정해지면 모니터를 뽑거나 꽂아도 바뀌지 않는다.
    #[serde(skip_serializing_if = "is_zero")]
    pub monitor_count: u32,
    pub templates: Vec<Template>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_auto(s: &String) -> bool {
    s.is_empty() || s == "auto"
}

/// 테마 값을 읽는다. 다른 버전이 쓴 낯선 값이나 문자열이 아닌 값도 설정 전체를 깨뜨리지 않고 "auto"로 둔다.
fn theme_value<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(match v.as_str() {
        Some(t @ ("light" | "dark")) => t.into(),
        _ => "auto".into(),
    })
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    /// 현재 창을 n번 영역으로. "{n}" 자리에 1~9가 들어간다.
    pub zone: String,
    /// 활성 템플릿의 앱 묶음 실행.
    pub launch: String,
    /// 다음 템플릿으로 전환.
    pub next: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Template {
    pub name: String,
    /// 이 템플릿으로 바로 전환하는 단축키(선택).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hotkey: Option<String>,
    /// 이 템플릿으로 전환하면서 앱 묶음까지 바로 실행하는 단축키(선택).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_hotkey: Option<String>,
    /// 이 템플릿을 적용할 모니터 번호(1부터, 주 모니터가 1). 없으면 커서가 있는 모니터에 적용한다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor: Option<u32>,
    /// 편집기에서 쓰는 격자 밀도 [열, 행]. 배치 동작에는 영향이 없다.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<[u32; 2]>,
    pub zones: Vec<Zone>,
}

/// 작업 영역 대비 비율(0~1)로 표현한 영역. `app`이 있으면 앱 묶음의 일부가 된다.
#[derive(Clone, Serialize, Deserialize)]
pub struct Zone {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<App>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct App {
    /// 실행 파일, 문서, URL 등 셸이 열 수 있는 대상. %환경변수% 사용 가능.
    pub path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
    /// 창을 찾을 때 비교할 프로세스 이름. 생략하면 path의 파일 이름.
    #[serde(default, rename = "match", skip_serializing_if = "Option::is_none")]
    pub exe: Option<String>,
    /// 창 제목에 포함되어야 하는 문자열(선택). 스토어 앱처럼 프로세스 이름으로 못 찾을 때 사용.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 이미 떠 있는 창이 있으면 새로 실행하지 않고 그 창을 배치.
    #[serde(default = "yes")]
    pub reuse: bool,
}

fn yes() -> bool {
    true
}

impl Default for Hotkeys {
    fn default() -> Self {
        Hotkeys {
            zone: "ctrl+alt+{n}".into(),
            launch: "ctrl+alt+0".into(),
            next: "ctrl+alt+t".into(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        let z = |x, y, w, h| Zone {
            x,
            y,
            w,
            h,
            app: None,
        };
        let app = |path: &str| {
            Some(App {
                path: path.into(),
                args: String::new(),
                exe: None,
                title: None,
                reuse: true,
            })
        };
        // 처음 만들어지는 기본 템플릿의 이름은 그때의 표시 언어로 짓는다.
        Config {
            active: M::DefaultHalves.text().into(),
            gap: 8,
            drag_modifier: "shift".into(),
            language: "auto".into(),
            theme: "auto".into(),
            hotkeys: Hotkeys::default(),
            launch_on_start: false,
            monitor_count: 0,
            templates: vec![
                Template {
                    name: M::DefaultHalves.text().into(),
                    hotkey: Some("ctrl+alt+f1".into()),
                    launch_hotkey: None,
                    monitor: None,
                    grid: None,
                    zones: vec![z(0.0, 0.0, 0.5, 1.0), z(0.5, 0.0, 0.5, 1.0)],
                },
                Template {
                    name: M::DefaultThirds.text().into(),
                    hotkey: Some("ctrl+alt+f2".into()),
                    launch_hotkey: None,
                    monitor: None,
                    grid: None,
                    zones: vec![
                        z(0.0, 0.0, 0.25, 1.0),
                        z(0.25, 0.0, 0.5, 1.0),
                        z(0.75, 0.0, 0.25, 1.0),
                    ],
                },
                Template {
                    name: M::DefaultBundle.text().into(),
                    hotkey: Some("ctrl+alt+f3".into()),
                    launch_hotkey: None,
                    monitor: None,
                    grid: None,
                    zones: vec![
                        Zone {
                            app: app("notepad.exe"),
                            ..z(0.0, 0.0, 0.6, 1.0)
                        },
                        Zone {
                            app: app("explorer.exe"),
                            ..z(0.6, 0.0, 0.4, 0.5)
                        },
                        z(0.6, 0.5, 0.4, 0.5),
                    ],
                },
            ],
        }
    }
}

/// 설정 파일 위치. 환경 변수 WINSPLIT_CONFIG로 바꿀 수 있다.
pub fn path() -> PathBuf {
    if let Some(p) = std::env::var_os("WINSPLIT_CONFIG") {
        return PathBuf::from(p);
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("WindowSplit").join("config.json")
}

/// 설정을 읽는다. 파일이 없으면 기본 설정을 만들어 저장한다.
/// 파일이 깨져 있으면(형식 오류·검증 실패) 나중에 기본 설정으로 덮어써도 잃지 않도록 같은 폴더에 보관하고,
/// 오류 문구에 보관한 위치를 넣는다.
pub fn load() -> Result<Config, String> {
    load_from(&path())
}

fn load_from(p: &Path) -> Result<Config, String> {
    let bytes = match std::fs::read(p) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let cfg = Config::default();
            // Publish the defaults only if another instance has not created the file first.
            match write_config(p, &cfg, false) {
                Ok(()) => return Ok(cfg),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    std::fs::read(p).map_err(|e| M::ConfigRead.with(&[&e.to_string()]))?
                }
                Err(e) => return Err(M::ConfigWrite.with(&[&e.to_string()])),
            }
        }
        Err(e) => return Err(M::ConfigRead.with(&[&e.to_string()])),
    };
    parse(&bytes).map_err(|e| match backup_broken(p, &bytes) {
        Some(b) => M::ConfigBackedUp.with(&[&e, &b.display().to_string()]),
        None => e,
    })
}

/// 설정 파일을 읽지 못한 채(기본값이나 예전 설정으로) 돌던 프로그램이, 저장하기 직전에 파일을 다시 읽은 결과.
pub enum Reread {
    /// 이제 읽힌다. 이 설정을 먼저 적용하고 그 위에 바꾼 것만 얹어 저장한다.
    Loaded(Config),
    /// 덮어써도 잃을 것이 없다: 파일이 없거나, 형식 오류인 원본을 `config.broken-*`에 보관해 두었다.
    Overwritable,
    /// 읽지 못했다(공유 위반·권한 등). 무엇이 들어 있는지 모르므로 덮어쓰면 안 된다. 값은 오류 문구.
    Unreadable(String),
}

/// 저장하기 직전에 설정 파일을 다시 읽어 본다. 없는 파일을 기본 설정으로 만들지 않는다.
pub fn reread() -> Reread {
    reread_from(&path())
}

fn reread_from(p: &Path) -> Reread {
    let bytes = match std::fs::read(p) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Reread::Overwritable,
        Err(e) => return Reread::Unreadable(M::ConfigRead.with(&[&e.to_string()])),
    };
    match parse(&bytes) {
        Ok(cfg) => Reread::Loaded(cfg),
        // 원본을 보관하지 못했으면 덮어쓰지 않는다.
        Err(e) => match backup_broken(p, &bytes) {
            Some(_) => Reread::Overwritable,
            None => Reread::Unreadable(e),
        },
    }
}

/// 파일 내용을 설정으로 해석하고 검증한다.
fn parse(bytes: &[u8]) -> Result<Config, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| M::ConfigFormat.with(&[&e.to_string()]))?;
    let cfg: Config = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| M::ConfigFormat.with(&[&e.to_string()]))?;
    validate(&cfg)?;
    Ok(cfg)
}

/// 검증한 뒤 설정 파일에 쓴다. 쓰는 도중 끊겨도 파일이 깨지지 않도록 임시 파일에 다 쓴 뒤 바꿔 끼운다.
pub fn save(cfg: &Config) -> Result<(), String> {
    save_to(&path(), cfg)
}

fn save_to(p: &Path, cfg: &Config) -> Result<(), String> {
    validate(cfg)?;
    match std::fs::read(p) {
        Ok(bytes) => {
            if let Err(err) = parse(&bytes) {
                if backup_broken(p, &bytes).is_none() {
                    return Err(M::ConfigBackupFailed.with(&[&err]));
                }
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(M::ConfigRead.with(&[&e.to_string()])),
    }
    write_config(p, cfg, true).map_err(|e| M::ConfigWrite.with(&[&e.to_string()]))
}

fn write_config(p: &Path, cfg: &Config, replace: bool) -> io::Result<()> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    write_atomic(p, &serde_json::to_vec_pretty(cfg)?, replace)
}

fn publish(tmp: &Path, p: &Path, replace: bool) -> io::Result<()> {
    if replace {
        return std::fs::rename(tmp, p);
    }
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    if unsafe { MoveFileW(wide(tmp).as_ptr(), wide(p).as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn write_atomic(p: &Path, data: &[u8], replace: bool) -> io::Result<()> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    let (tmp, mut file) = loop {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = p.with_file_name(format!("{name}.{}.{seq}.tmp", std::process::id()));
        match std::fs::File::create_new(&tmp) {
            Ok(file) => break (tmp, file),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let result = file.write_all(data).and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| {
        for _ in 0..4 {
            match publish(&tmp, p, replace) {
                Err(e)
                    if e.kind() == io::ErrorKind::PermissionDenied
                        || e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(40))
                }
                result => return result,
            }
        }
        publish(&tmp, p, replace)
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// 읽지 못한 설정 파일을 `<이름>.broken-<수정 시각(UTC)>.json`으로 복사해 두고 그 경로를 돌려준다.
/// 같은 파일을 여러 번 읽어도 백업은 하나만 생긴다.
fn backup_broken(p: &Path, bytes: &[u8]) -> Option<PathBuf> {
    let modified = std::fs::metadata(p).and_then(|m| m.modified()).ok()?;
    let secs = modified
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "config".into());
    let base = format!("{stem}.broken-{}", utc_stamp(secs));
    for n in 0..100 {
        let name = if n == 0 {
            format!("{base}.json")
        } else {
            format!("{base}-{n}.json")
        };
        let backup = p.with_file_name(name);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&backup)
        {
            Ok(mut file) => {
                if file.write_all(bytes).and_then(|_| file.sync_all()).is_err() {
                    drop(file);
                    let _ = std::fs::remove_file(&backup);
                    return None;
                }
                return Some(backup);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if std::fs::read(&backup).is_ok_and(|old| old == bytes) {
                    return Some(backup);
                }
            }
            Err(_) => return None,
        }
    }
    None
}

/// 1970-01-01 00:00:00 UTC 이후 초를 (년, 월, 일, 시, 분, 초)로 바꾼다.
pub fn utc_parts(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let (days, rest) = ((secs / 86_400) as i64, secs % 86_400);
    // 날짜 계산은 H. Hinnant의 civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + (m <= 2) as i64;
    (
        y,
        m,
        d,
        (rest / 3600) as u32,
        (rest / 60 % 60) as u32,
        (rest % 60) as u32,
    )
}

/// 파일 이름에 쓰는 UTC 시각: "YYYYMMDD-HHMMSS".
pub fn utc_stamp(secs: u64) -> String {
    let (y, mo, d, h, mi, s) = utc_parts(secs);
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}")
}

fn validate(cfg: &Config) -> Result<(), String> {
    if cfg.templates.is_empty() {
        return Err(M::ConfigNoTemplates.text().into());
    }
    if !(0..=MAX_GAP).contains(&cfg.gap) {
        return Err(M::ConfigGap.with(&[&MAX_GAP.to_string()]));
    }
    let mut names = std::collections::HashSet::new();
    for t in &cfg.templates {
        if t.monitor == Some(0) {
            return Err(M::ConfigMonitor.with(&[&t.name]));
        }
        if !names.insert(t.name.trim()) {
            return Err(M::ConfigDuplicate.with(&[t.name.trim()]));
        }
        if t.zones.is_empty() {
            return Err(M::ConfigNoZones.with(&[&t.name]));
        }
        for (i, z) in t.zones.iter().enumerate() {
            let ok = z.w > 0.0
                && z.h > 0.0
                && z.x >= 0.0
                && z.y >= 0.0
                && z.x + z.w <= 1.0001
                && z.y + z.h <= 1.0001;
            if !ok {
                return Err(M::ConfigZoneRange.with(&[&t.name, &(i + 1).to_string()]));
            }
        }
    }
    Ok(())
}

/// 전역 단축키를 (수정키 플래그, 가상 키 코드)로 바꾼다.
/// 일반 입력을 가로채지 않도록 Ctrl/Alt/Win 중 하나가 반드시 있어야 한다.
/// 기존 설정도 이 경로를 거치므로 Shift만 포함된 조합은 등록되지 않는다.
pub fn parse_hotkey(s: &str) -> Option<(u32, u32)> {
    let mut mods = 0u32;
    let mut vk = None;
    for tok in s.split('+').map(|t| t.trim().to_ascii_lowercase()) {
        match tok.as_str() {
            "alt" => mods |= 0x1,
            "ctrl" | "control" => mods |= 0x2,
            "shift" => mods |= 0x4,
            "win" => mods |= 0x8,
            key => {
                if vk.is_some() {
                    return None;
                }
                vk = Some(parse_key(key)?);
            }
        }
    }
    if mods & (0x1 | 0x2 | 0x8) == 0 {
        return None;
    }
    Some((mods, vk?))
}

fn parse_key(k: &str) -> Option<u32> {
    let b = k.as_bytes();
    if b.len() == 1 && b[0].is_ascii_alphanumeric() {
        return Some(b[0].to_ascii_uppercase() as u32);
    }
    if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=24).contains(&n) {
            return Some(0x70 + n - 1);
        }
    }
    Some(match k {
        "space" => 0x20,
        "tab" => 0x09,
        "enter" => 0x0D,
        "pgup" => 0x21,
        "pgdn" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "`" => 0xC0,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_typing_and_shift_combinations_are_never_global_hotkeys() {
        for key in [
            "1", "2", "a", "z", "`", "space", "enter", "tab", "left", "home", "f1",
        ] {
            assert_eq!(parse_hotkey(key), None, "{key}");
            assert_eq!(parse_hotkey(&format!("shift+{key}")), None, "Shift+{key}");
        }
        for n in 1..=9 {
            assert_eq!(parse_hotkey(&format!("shift+{n}")), None);
        }
    }

    #[test]
    fn explicit_shortcuts_and_defaults_still_parse() {
        assert_eq!(parse_hotkey("ctrl+shift+1"), Some((6, 0x31)));
        assert_eq!(parse_hotkey("alt+shift+2"), Some((5, 0x32)));
        assert_eq!(parse_hotkey("win+shift+a"), Some((12, 0x41)));
        assert_eq!(parse_hotkey(" Control + ALT + F1 "), Some((3, 0x70)));
        let defaults = Hotkeys::default();
        for n in 1..=9 {
            assert!(parse_hotkey(&defaults.zone.replace("{n}", &n.to_string())).is_some());
        }
        assert!(parse_hotkey(&defaults.launch).is_some());
        assert!(parse_hotkey(&defaults.next).is_some());
    }

    /// 테스트마다 따로 쓰는 빈 임시 폴더(사용자 설정은 건드리지 않는다).
    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "winsplit-config-test-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn config_limits_match_the_editor() {
        let mut cfg = Config::default();
        for gap in [0, 64] {
            cfg.gap = gap;
            assert!(validate(&cfg).is_ok());
        }
        for gap in [-1, 65, i32::MAX] {
            cfg.gap = gap;
            assert!(validate(&cfg).is_err());
        }
        cfg.gap = 8;
        cfg.templates[0].monitor = Some(0);
        assert!(validate(&cfg).is_err());
        cfg.templates[0].monitor = Some(1);
        cfg.templates[1].name = format!(" {} ", cfg.templates[0].name);
        assert!(validate(&cfg).is_err());
    }

    #[test]
    fn a_failed_rename_never_truncates_the_destination() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
        let dir = temp_dir("rename");
        let p = dir.join("config.json");
        let cfg = load_from(&p).unwrap();
        let original = std::fs::read(&p).unwrap();
        assert_eq!(
            write_atomic(&p, b"other", false).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(&p)
            .unwrap();
        assert!(save_to(&p, &Config { gap: 11, ..cfg }).is_err());
        drop(lock);
        assert_eq!(std::fs::read(&p).unwrap(), original);
        assert_eq!(files(&dir), ["config.json"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unavailable_backup_stops_the_save() {
        let dir = temp_dir("backup-full");
        let p = dir.join("config.json");
        std::fs::write(&p, b"broken").unwrap();
        let secs = p
            .metadata()
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let base = format!("config.broken-{}", utc_stamp(secs));
        for n in 0..100 {
            let suffix = if n == 0 {
                String::new()
            } else {
                format!("-{n}")
            };
            std::fs::write(dir.join(format!("{base}{suffix}.json")), b"prior").unwrap();
        }
        assert!(save_to(&p, &Config::default()).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"broken");
        assert_eq!(
            std::fs::read(dir.join(format!("{base}.json"))).unwrap(),
            b"prior"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn utc_dates_are_converted_correctly() {
        assert_eq!(utc_parts(0), (1970, 1, 1, 0, 0, 0));
        assert_eq!(utc_parts(951_782_400), (2000, 2, 29, 0, 0, 0));
        assert_eq!(utc_parts(1_700_000_000), (2023, 11, 14, 22, 13, 20));
        assert_eq!(utc_stamp(1_798_761_599), "20261231-235959");
    }

    #[test]
    fn save_replaces_the_file_without_leaving_temporary_files() {
        let dir = temp_dir("atomic");
        let p = dir.join("config.json");
        let mut cfg = Config::default();
        save_to(&p, &cfg).unwrap();
        cfg.gap = 5;
        save_to(&p, &cfg).unwrap();
        assert_eq!(load_from(&p).unwrap().gap, 5);
        assert_eq!(files(&dir), ["config.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_file_is_kept_before_defaults_overwrite_it() {
        let dir = temp_dir("broken");
        let p = dir.join("config.json");
        let broken = "{ \"templates\": [ { \"name\": \"내 템플릿\", ";
        std::fs::write(&p, broken).unwrap();
        // 읽기에 실패하면 백업을 만들고 오류 문구에 그 경로를 알려 준다. 원래 파일은 그대로다.
        let err = load_from(&p).err().unwrap();
        let backups: Vec<String> = files(&dir)
            .into_iter()
            .filter(|n| n.starts_with("config.broken-"))
            .collect();
        assert_eq!(backups.len(), 1, "{err}");
        assert!(err.contains(&backups[0]), "{err}");
        assert_eq!(
            std::fs::read_to_string(dir.join(&backups[0])).unwrap(),
            broken
        );
        assert_eq!(std::fs::read_to_string(&p).unwrap(), broken);
        // 여러 번 읽어도 백업은 늘지 않는다.
        assert!(load_from(&p).is_err());
        assert_eq!(files(&dir).len(), 2);
        // 기본 설정으로 저장해도 백업은 남는다.
        save_to(&p, &Config::default()).unwrap();
        assert!(load_from(&p).is_ok());
        assert_eq!(
            std::fs::read_to_string(dir.join(&backups[0])).unwrap(),
            broken
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_over_a_file_that_breaks_validation_keeps_a_copy() {
        let dir = temp_dir("invalid");
        let p = dir.join("config.json");
        // 형식은 맞지만 검증에 실패하는 파일(영역 없는 템플릿)도 보관한다. 잘못된 UTF-8도 마찬가지다.
        for (i, content) in [
            b"{\"templates\":[{\"name\":\"a\",\"zones\":[]}]}".to_vec(),
            vec![0xFF, 0xFE, 0x7B],
        ]
        .into_iter()
        .enumerate()
        {
            std::fs::write(&p, &content).unwrap();
            save_to(&p, &Config::default()).unwrap();
            let kept: Vec<Vec<u8>> = files(&dir)
                .into_iter()
                .filter(|n| n.starts_with("config.broken-"))
                .map(|n| std::fs::read(dir.join(n)).unwrap())
                .collect();
            assert_eq!(kept.len(), i + 1);
            assert!(kept.contains(&content));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 트레이가 저장할 때 하는 일(main.rs `change_config`)을 그대로 따라 한다:
    /// 파일을 읽지 못한 채 돌고 있었으면 다시 읽어, 읽히면 그 위에 바꾼 것을 얹고, 못 읽으면 저장하지 않는다.
    fn tray_save(
        p: &Path,
        running: &mut Config,
        unread: &mut bool,
        change: impl FnOnce(&mut Config),
    ) -> bool {
        if *unread {
            match reread_from(p) {
                Reread::Loaded(cfg) => {
                    *running = cfg;
                    *unread = false;
                }
                Reread::Overwritable => {}
                Reread::Unreadable(_) => {
                    change(running);
                    return false;
                }
            }
        }
        change(running);
        save_to(p, running).unwrap();
        *unread = false;
        true
    }

    #[test]
    fn a_tray_change_after_a_read_error_keeps_the_users_templates() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = temp_dir("read-error");
        let p = dir.join("config.json");
        let mut mine = Config::default();
        mine.templates[0].name = "내가 만든 템플릿".into();
        save_to(&p, &mine).unwrap();
        let original = std::fs::read(&p).unwrap();
        // 백신·동기화 프로그램이 잠깐 공유 없이 열어 둔 상태에서 시작: 읽지 못해 기본 설정으로 돈다.
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&p)
            .unwrap();
        assert!(load_from(&p).is_err());
        let (mut running, mut unread) = (Config::default(), true);
        // 아직 잠겨 있을 때 바꾸면 저장하지 않고 지금 실행에만 쓴다.
        assert!(matches!(reread_from(&p), Reread::Unreadable(_)));
        assert!(!tray_save(&p, &mut running, &mut unread, |c| c
            .launch_on_start =
            true));
        assert!(running.launch_on_start && unread);
        drop(lock);
        assert_eq!(std::fs::read(&p).unwrap(), original);
        // 잠금이 풀린 뒤 언어를 바꾸면: 파일의 설정을 먼저 받아들이고 언어만 바꿔 저장한다.
        assert!(tray_save(&p, &mut running, &mut unread, |c| c.language = "en".into()));
        assert!(!unread);
        let now = load_from(&p).unwrap();
        assert_eq!(now.templates[0].name, "내가 만든 템플릿");
        assert_eq!(now.language, "en");
        assert!(files(&dir).iter().all(|n| !n.contains("broken")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hand_fixed_file_is_not_overwritten_by_defaults() {
        let dir = temp_dir("hand-fixed");
        let p = dir.join("config.json");
        let broken = "{ \"templates\": [ { \"name\": \"고치기 전\", ";
        std::fs::write(&p, broken).unwrap();
        // 형식 오류로 기본 설정으로 돈다(원본은 보관됨).
        assert!(load_from(&p).is_err());
        let (mut running, mut unread) = (Config::default(), true);
        // 사용자가 알림을 보고 파일을 손으로 고친다.
        let mut fixed = Config::default();
        fixed.templates[1].name = "손으로 고친 템플릿".into();
        fixed.gap = 3;
        std::fs::write(&p, serde_json::to_string(&fixed).unwrap()).unwrap();
        // 그 뒤 트레이에서 드래그 키를 바꾸면, 고친 내용 위에 드래그 키만 바뀐다.
        assert!(tray_save(&p, &mut running, &mut unread, |c| c
            .drag_modifier =
            "ctrl".into()));
        let now = load_from(&p).unwrap();
        assert_eq!(now.templates[1].name, "손으로 고친 템플릿");
        assert_eq!((now.gap, now.drag_modifier.as_str()), (3, "ctrl"));
        assert_eq!(
            (running.gap, running.templates[1].name.as_str()),
            (3, "손으로 고친 템플릿")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_still_broken_file_is_kept_before_the_tray_saves() {
        let dir = temp_dir("still-broken");
        let p = dir.join("config.json");
        let broken = "{ \"templates\": [ { \"name\": \"내 템플릿\", ";
        std::fs::write(&p, broken).unwrap();
        assert!(load_from(&p).is_err());
        let (mut running, mut unread) = (Config::default(), true);
        assert!(matches!(reread_from(&p), Reread::Overwritable));
        assert!(tray_save(&p, &mut running, &mut unread, |c| c.language = "ja".into()));
        assert_eq!(load_from(&p).unwrap().language, "ja");
        let kept: Vec<String> = files(&dir)
            .into_iter()
            .filter(|n| n.starts_with("config.broken-"))
            .map(|n| std::fs::read_to_string(dir.join(n)).unwrap())
            .collect();
        assert_eq!(kept, [broken]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rereading_a_missing_file_does_not_create_one() {
        let dir = temp_dir("missing");
        let p = dir.join("config.json");
        assert!(matches!(reread_from(&p), Reread::Overwritable));
        assert!(files(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn theme_defaults_to_auto_and_survives_a_save() {
        // 테마가 없는 예전 파일은 "auto"로 읽고, "auto"는 파일에 쓰지 않는다.
        let old = serde_json::to_string(&Config::default()).unwrap();
        assert!(!old.contains("theme"));
        assert_eq!(parse(old.as_bytes()).unwrap().theme, "auto");
        let dir = temp_dir("theme");
        let p = dir.join("config.json");
        for theme in ["dark", "light", "auto"] {
            let cfg = Config {
                theme: theme.into(),
                ..Config::default()
            };
            save_to(&p, &cfg).unwrap();
            assert_eq!(load_from(&p).unwrap().theme, theme);
        }
        // 모르는 값·잘못된 형식은 설정을 깨뜨리지 않고 "auto"가 된다.
        for bad in ["\"sepia\"", "1", "null"] {
            let text = old.replacen('{', &format!("{{\"theme\":{bad},"), 1);
            assert_eq!(parse(text.as_bytes()).unwrap().theme, "auto", "{bad}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn malformed_shortcuts_are_rejected() {
        for shortcut in ["", "shift", "ctrl+shift", "ctrl+", "ctrl+a+b", "ctrl+f25"] {
            assert_eq!(parse_hotkey(shortcut), None, "{shortcut}");
        }
    }

    #[test]
    fn drag_mode_parses_single_combo_always_and_off() {
        assert_eq!(DragMode::parse("off"), DragMode::Off);
        assert_eq!(DragMode::parse(" DISABLED "), DragMode::Off);
        assert_eq!(DragMode::parse("none"), DragMode::Always);
        assert_eq!(DragMode::parse(""), DragMode::Always);
        assert_eq!(DragMode::parse("shift"), DragMode::Keys(DRAG_SHIFT));
        assert_eq!(DragMode::parse("Ctrl"), DragMode::Keys(DRAG_CTRL));
        assert_eq!(DragMode::parse("alt"), DragMode::Keys(DRAG_ALT));
        assert_eq!(
            DragMode::parse("Shift + Ctrl"),
            DragMode::Keys(DRAG_CTRL | DRAG_SHIFT)
        );
        assert_eq!(
            DragMode::parse("alt+shift+ctrl"),
            DragMode::Keys(DRAG_CTRL | DRAG_ALT | DRAG_SHIFT)
        );
        assert_eq!(DragMode::parse("weird"), DragMode::Keys(DRAG_SHIFT));
        assert_eq!(DragMode::parse("ctrl+weird"), DragMode::Keys(DRAG_SHIFT));
        assert_eq!(DragMode::parse("ctrl+"), DragMode::Keys(DRAG_SHIFT));
        assert_eq!(DragMode::Off.as_config(), "off");
        assert_eq!(DragMode::Always.as_config(), "none");
        assert_eq!(
            DragMode::Keys(DRAG_CTRL | DRAG_SHIFT).as_config(),
            "ctrl+shift"
        );
        assert_eq!(
            DragMode::Keys(DRAG_CTRL | DRAG_SHIFT)
                .keys_label()
                .as_deref(),
            Some("Ctrl+Shift")
        );
        // 토글 동작: Off/Always → 단일 키, 추가 클릭 → 조합, 마지막 키 해제 → Off.
        let m = DragMode::Off.toggle_key(DRAG_SHIFT);
        assert_eq!(m, DragMode::Keys(DRAG_SHIFT));
        let m = m.toggle_key(DRAG_CTRL);
        assert_eq!(m, DragMode::Keys(DRAG_CTRL | DRAG_SHIFT));
        let m = m.toggle_key(DRAG_SHIFT);
        assert_eq!(m, DragMode::Keys(DRAG_CTRL));
        let m = m.toggle_key(DRAG_CTRL);
        assert_eq!(m, DragMode::Off);
        assert_eq!(
            DragMode::Always.toggle_key(DRAG_ALT),
            DragMode::Keys(DRAG_ALT)
        );
    }
}
