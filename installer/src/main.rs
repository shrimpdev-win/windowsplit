#![windows_subsystem = "windows"]

mod payload;
mod platform;
mod wizard;

use payload::{Engine, Failure, Snapshot};
use std::ffi::OsString;

#[derive(Default, Debug)]
pub struct Cli {
    pub silent: bool,
    pub desktop: Option<bool>,
    pub autostart: Option<bool>,
}

impl Cli {
    fn parse(args: impl IntoIterator<Item = OsString>) -> Option<Self> {
        let mut cli = Self::default();
        for raw in args {
            let arg = raw.to_str()?.to_ascii_lowercase();
            match arg.as_str() {
                "/s" | "--silent" | "/silent" => cli.silent = true,
                "/desktop" | "/desktop=0" | "/desktop=1" if cli.desktop.is_none() => {
                    cli.desktop = Some(arg != "/desktop=0");
                }
                "/autostart" | "/autostart=0" | "/autostart=1" if cli.autostart.is_none() => {
                    cli.autostart = Some(arg != "/autostart=0");
                }
                _ => return None,
            }
        }
        Some(cli)
    }
}

fn dispatch(
    cli: &Cli,
    available: impl FnOnce() -> bool,
    wizard: impl FnOnce() -> Option<i32>,
    native: impl FnOnce() -> Result<i32, Failure>,
) -> Result<i32, Failure> {
    if cli.silent || !available() {
        return native();
    }
    // Only initialization failure falls back. A cancellation or a completed install,
    // including a failed one, must never start a second installer.
    wizard().map_or_else(native, Ok)
}

fn setup(cli: &Cli) -> Result<i32, Failure> {
    let snapshot = Snapshot::inspect(cli);
    dispatch(
        cli,
        || wry::webview_version().is_ok(),
        || wizard::run(&snapshot).ok(),
        || Engine::stage()?.native(cli),
    )
}

fn run() -> i32 {
    if !platform::harden() {
        return 1603;
    }
    let Some(cli) = Cli::parse(std::env::args_os().skip(1)) else {
        return 87;
    };
    setup(&cli).unwrap_or_else(|error| {
        if !cli.silent {
            wizard::show_failure(error);
        }
        error.code()
    })
}

fn main() {
    std::process::exit(run());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_failed_webview_uses_native_ui_once() {
        let cli = Cli::default();
        let native = || Ok(1);
        assert_eq!(
            dispatch(&cli, || false, || panic!("runtime missing"), native),
            Ok(1)
        );
        assert_eq!(dispatch(&cli, || true, || None, native), Ok(1));
        for code in [0, 1, 1601, 1638] {
            assert_eq!(
                dispatch(&cli, || true, || Some(code), || panic!("second install")),
                Ok(code)
            );
        }
        let silent = Cli::parse(["/silent".into()]).unwrap();
        assert_eq!(
            dispatch(
                &silent,
                || panic!("runtime probe"),
                || panic!("UI"),
                || Ok(0)
            ),
            Ok(0)
        );
    }

    #[test]
    fn public_switches_are_strict_and_keep_false() {
        for switch in ["/S", "/silent", "/SILENT", "--silent"] {
            let cli = Cli::parse([switch, "/desktop=0", "/autostart"].map(Into::into)).unwrap();
            assert!(cli.silent);
            assert_eq!(cli.desktop, Some(false));
            assert_eq!(cli.autostart, Some(true));
        }
        for arg in [
            "/D=C:\\Windows",
            "/desktop=true",
            "/autostart=2",
            "/modern",
            "/launch",
            "--help",
        ] {
            assert!(Cli::parse([arg.into()]).is_none());
        }
        assert!(Cli::parse(["/desktop", "/desktop=0"].map(Into::into)).is_none());
    }
}
