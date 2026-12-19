use crate::{platform, Cli};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    cmp::Ordering,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    process::{Command, Stdio},
};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};

include!(concat!(env!("OUT_DIR"), "/payload_meta.rs"));

const ENGINE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/engine.bin"));
const CREATE_NO_WINDOW: u32 = 0x08000000;
pub const LICENSE: &str = include_str!(concat!(env!("OUT_DIR"), "/license.txt"));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Temp,
    Integrity,
    Engine(i32),
}

impl Failure {
    pub fn code(self) -> i32 {
        match self {
            Self::Temp => 1632,
            Self::Integrity => 13,
            Self::Engine(code) => code,
        }
    }

    pub fn message(self) -> &'static str {
        match self.code() {
            1632 => "temp",
            13 => "integrity",
            1618 => "busy",
            1638 => "newer",
            1460 => "close_app",
            183 => "conflict",
            1601 => "options_error",
            _ => "unknown",
        }
    }
}

impl From<io::Error> for Failure {
    fn from(_: io::Error) -> Self {
        Self::Temp
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    New,
    Update,
    Reinstall,
    Downgrade,
}

#[derive(Debug, Serialize)]
pub struct Snapshot {
    pub lang: String,
    pub installed: String,
    pub mode: Mode,
    pub desktop: bool,
    pub autostart: bool,
    pub install_dir: String,
}

fn parse_version(value: &str) -> Option<[u32; 4]> {
    let mut digits = [0; 4];
    let clean = value
        .trim()
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()?;
    let count = clean.split('.').count();
    if !(3..=4).contains(&count) {
        return None;
    }
    for (field, part) in digits.iter_mut().zip(clean.split('.')) {
        if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        *field = part.parse().ok()?;
    }
    Some(digits)
}

fn compare_mode(installed: Option<&str>, candidate: &str) -> Mode {
    let Some(inst) = installed.filter(|s| !s.trim().is_empty()) else {
        return Mode::New;
    };
    match (parse_version(inst), parse_version(candidate)) {
        (Some(old), Some(new)) => match old.cmp(&new) {
            Ordering::Less => Mode::Update,
            Ordering::Equal => Mode::Reinstall,
            Ordering::Greater => Mode::Downgrade,
        },
        _ => Mode::Update,
    }
}

impl Snapshot {
    pub fn inspect(cli: &Cli) -> Self {
        let installed = platform::installed_version().unwrap_or_default();
        let mode = compare_mode(
            (!installed.is_empty()).then_some(installed.as_str()),
            env!("CARGO_PKG_VERSION"),
        );
        let fresh = mode == Mode::New;
        // Fresh install matches winsplit.nsi defaults: autostart ON, desktop shortcut OFF.
        // Upgrade / reinstall preserves the user's current choices.
        let default_autostart = if fresh {
            true
        } else {
            platform::existing_autostart()
        };
        let default_desktop = if fresh {
            false
        } else {
            platform::existing_desktop_shortcut()
        };
        Self {
            lang: platform::system_language().to_string(),
            installed,
            mode,
            desktop: cli.desktop.unwrap_or(default_desktop),
            autostart: cli.autostart.unwrap_or(default_autostart),
            install_dir: platform::display_install_dir(),
        }
    }
}

fn verify(mut stream: impl Read) -> Result<(), Failure> {
    if !HAS_PAYLOAD || ENGINE.len() as u64 != PAYLOAD_BYTES {
        return Err(Failure::Integrity);
    }
    let mut sha = Sha256::new();
    let size = io::copy(&mut stream, &mut sha)?;
    if size != PAYLOAD_BYTES || format!("{:x}", sha.finalize()) != PAYLOAD_SHA256 {
        return Err(Failure::Integrity);
    }
    Ok(())
}

// Field order matters: drop the read lock before cleaning up the pinned directory.
pub struct Engine {
    _lock: File,
    dir: platform::Scratch,
}

impl Engine {
    pub fn stage() -> Result<Self, Failure> {
        verify(ENGINE)?;
        let dir = platform::Scratch::create()?;
        let path = dir.path().join("setup.exe");
        {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&path)?;
            file.write_all(ENGINE)?;
            file.sync_all()?;
        }
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        if !platform::regular(&lock)? {
            return Err(Failure::Integrity);
        }
        verify(&lock)?;
        Ok(Self { _lock: lock, dir })
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(self.dir.path().join("setup.exe"));
        cmd.current_dir(self.dir.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd
    }

    pub fn native(&self, cli: &Cli) -> Result<i32, Failure> {
        let _guard = platform::SingleInstance::acquire().map_err(Failure::Engine)?;
        let snapshot = Snapshot::inspect(cli);
        if cli.silent && snapshot.mode == Mode::Downgrade {
            return Err(Failure::Engine(1638));
        }
        let mut cmd = self.command();
        if cli.silent {
            cmd.creation_flags(CREATE_NO_WINDOW).arg("/S");
        }
        let status = cmd.status()?;
        let code = status.code().unwrap_or(1603);
        if code != 0 {
            if cli.silent && platform::is_app_running() {
                return Err(Failure::Engine(1460));
            }
            return Ok(code);
        }
        if cli.silent {
            let choices = Choices {
                desktop: snapshot.desktop,
                autostart: snapshot.autostart,
            };
            apply_options(choices)?;
        }
        Ok(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choices {
    pub desktop: bool,
    pub autostart: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Install(Choices),
    RetryOptions(Choices),
    Launch,
}

fn apply_options(choices: Choices) -> Result<(), Failure> {
    let exe = platform::installed_exe().ok_or(Failure::Engine(1601))?;
    if !exe.is_file() {
        return Err(Failure::Engine(1601));
    }
    platform::apply_shortcuts(&exe, choices.desktop).map_err(|_| Failure::Engine(1601))?;
    platform::set_autostart(&exe, choices.autostart).map_err(|_| Failure::Engine(1601))?;
    Ok(())
}

pub fn execute(task: Task, progress: impl Fn(&'static str)) -> Result<(), Failure> {
    match task {
        Task::Launch => {
            let exe = platform::installed_exe().ok_or(Failure::Engine(1603))?;
            if !exe.is_file() {
                return Err(Failure::Engine(1603));
            }
            platform::launch_app(&exe).map_err(|_| Failure::Engine(1603))
        }
        Task::RetryOptions(choices) => {
            progress("options");
            apply_options(choices)
        }
        Task::Install(choices) => {
            let _guard = platform::SingleInstance::acquire().map_err(Failure::Engine)?;
            let installed = platform::installed_version();
            if compare_mode(installed.as_deref(), env!("CARGO_PKG_VERSION")) == Mode::Downgrade {
                return Err(Failure::Engine(1638));
            }
            progress("verify");
            let engine = Engine::stage()?;
            progress("install");
            let status = engine
                .command()
                .creation_flags(CREATE_NO_WINDOW)
                .arg("/S")
                .status()?;
            let code = status.code().unwrap_or(1603);
            drop(engine);
            if code != 0 {
                if platform::is_app_running() {
                    return Err(Failure::Engine(1460));
                }
                return Err(Failure::Engine(code));
            }
            progress("options");
            apply_options(choices)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_numerically() {
        assert_eq!(compare_mode(None, "0.9.1"), Mode::New);
        assert_eq!(compare_mode(Some(""), "0.9.1"), Mode::New);
        assert_eq!(compare_mode(Some("0.9.0"), "0.9.1"), Mode::Update);
        assert_eq!(compare_mode(Some("0.9.1"), "0.9.1"), Mode::Reinstall);
        assert_eq!(compare_mode(Some("0.9.1.0"), "0.9.1"), Mode::Reinstall);
        assert_eq!(compare_mode(Some("0.9.2"), "0.9.1"), Mode::Downgrade);
        assert_eq!(compare_mode(Some("0.10.0"), "0.9.1"), Mode::Downgrade);
        assert_eq!(Failure::Engine(1638).message(), "newer");
        assert_eq!(Failure::Engine(1601).message(), "options_error");
        assert_eq!(Failure::Engine(1460).message(), "close_app");
        assert_eq!(Failure::Engine(1618).message(), "busy");
    }

    #[test]
    fn detects_corruption_and_locks_the_staged_payload() {
        if !HAS_PAYLOAD {
            assert_eq!(verify(&[][..]), Err(Failure::Integrity));
            return;
        }
        let mut bytes = ENGINE.to_vec();
        bytes[100] ^= 1;
        assert_eq!(verify(&bytes[..]), Err(Failure::Integrity));
        let engine = Engine::stage().unwrap();
        let path = engine.dir.path().join("setup.exe");
        assert!(OpenOptions::new().write(true).open(&path).is_err());
        assert!(std::fs::remove_file(&path).is_err());
        drop(engine);
        assert!(!path.exists());
    }
}
