use crate::{
    payload::{self, Choices, Failure, Mode, Snapshot, Task},
    platform,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    error::Error,
    io, thread,
    time::{Duration, Instant},
};
use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::{
        run_return::EventLoopExtRunReturn,
        windows::{
            IconExtWindows, MonitorHandleExtWindows, WindowBuilderExtWindows, WindowExtWindows,
        },
    },
    window::{Icon, Window, WindowBuilder},
};
use windows_sys::Win32::Foundation::RECT;
use wry::{
    http::Response, NewWindowResponse, WebContext, WebViewBuilder, WebViewBuilderExtWindows,
};

const PAGE: &str = "https://windowsplit.localhost/wizard.html";
const TRANSLATIONS: &str = include_str!("translations.json");
const CARD: LogicalSize<f64> = LogicalSize::new(392., 492.);
const MIN_HEIGHT: f64 = 440.;

pub fn show_failure(error: Failure) {
    let language = platform::system_language();
    let table: Value = serde_json::from_str(TRANSLATIONS).expect("validated translation table");
    let texts = &table[language];
    let body = texts[format!("setup_{}", error.message())]
        .as_str()
        .unwrap_or(texts["setup_unknown"].as_str().unwrap());
    platform::message(texts["setup_title"].as_str().unwrap(), body);
}

fn document() -> io::Result<String> {
    let nonce = platform::random_id()?;
    Ok(include_str!("wizard.html")
        .replace("__NONCE__", &nonce)
        .replace("__STYLE__", include_str!("wizard.css"))
        .replace("__SCRIPT__", include_str!("wizard.js")))
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
enum Action {
    Ready {},
    Mounted {},
    Drag {},
    Theme {},
    Close {},
    Install { desktop: bool, autostart: bool },
    RetryOptions {},
    Launch {},
}

fn input(url: &str, message: &str) -> Option<Action> {
    if url != PAGE || message.len() > 256 {
        return None;
    }
    serde_json::from_str(message).ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Ready,
    Busy(Task),
    Retry(Choices),
    Done,
    Blocked,
}

impl State {
    fn task(self, action: Action) -> Option<Task> {
        match (self, action) {
            (Self::Ready, Action::Install { desktop, autostart }) => {
                Some(Task::Install(Choices { desktop, autostart }))
            }
            (Self::Retry(choices), Action::RetryOptions {}) => Some(Task::RetryOptions(choices)),
            (Self::Done, Action::Launch {}) => Some(Task::Launch),
            _ => None,
        }
    }

    fn failed(task: Task, error: Failure) -> (Self, &'static str) {
        if task == Task::Launch {
            return (Self::Done, "launch");
        }
        if matches!(error.code(), 13 | 1638) {
            return (Self::Blocked, "none");
        }
        match task {
            Task::RetryOptions(opts) => (Self::Retry(opts), "options"),
            Task::Install(opts) if error.code() == 1601 => (Self::Retry(opts), "options"),
            _ => (Self::Ready, "install"),
        }
    }
}

enum Update {
    Input(Action),
    Progress(&'static str),
    Finished(Result<(), Failure>),
}

fn layout(
    work: RECT,
    dpi: f64,
    position: Option<PhysicalPosition<i32>>,
) -> (PhysicalSize<u32>, PhysicalPosition<i32>, f64) {
    let width = work.right.abs_diff(work.left);
    let height = work.bottom.abs_diff(work.top);
    let available = (height as f64 - 24.).max(1.);
    let scale = dpi
        .min((width as f64 - 24.).max(1.) / CARD.width)
        .min(available / MIN_HEIGHT);
    let size = PhysicalSize::new(
        (CARD.width * scale).ceil() as u32,
        (CARD.height * scale).min(available).ceil() as u32,
    );
    let x = work.left + width.saturating_sub(size.width) as i32 / 2;
    let y = work.top + height.saturating_sub(size.height) as i32 / 2;
    let mut pos = position.unwrap_or(PhysicalPosition::new(x, y));
    pos.x = pos.x.clamp(work.left, work.right - size.width as i32);
    pos.y = pos.y.clamp(work.top, work.bottom - size.height as i32);
    (size, pos, scale / dpi)
}

fn fit(window: &Window, center: bool) -> f64 {
    let monitor = if center {
        None
    } else {
        window.current_monitor().map(|m| m.hmonitor() as _)
    };
    let Some(area) = platform::work_area(monitor) else {
        return 1.;
    };
    let current = window.inner_position().ok();
    let (size, position, zoom) = layout(
        area,
        window.scale_factor(),
        if center { None } else { current },
    );
    if size != window.inner_size() {
        window.set_inner_size(size);
    }
    if current != Some(position) {
        let outer = window.outer_position().unwrap_or(position);
        let inner = window.inner_position().unwrap_or(outer);
        window.set_outer_position(PhysicalPosition::new(
            position.x + outer.x - inner.x,
            position.y + outer.y - inner.y,
        ));
    }
    zoom
}

pub fn run(info: &Snapshot) -> Result<i32, Box<dyn Error>> {
    let profile = platform::Scratch::create()?;
    let html = document()?.into_bytes();
    let dictionary: Value = serde_json::from_str(TRANSLATIONS)?;
    let mut builder = EventLoopBuilder::<Update>::with_user_event();
    #[cfg(test)]
    tao::platform::windows::EventLoopBuilderExtWindows::with_any_thread(&mut builder, true);
    let mut events = builder.build();
    let proxy = events.create_proxy();
    let mut window_builder = WindowBuilder::new()
        .with_title(dictionary[&info.lang]["setup_title"].as_str().unwrap())
        .with_window_icon(Icon::from_resource(32512, None).ok())
        .with_inner_size(CARD)
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_resizable(false)
        .with_maximizable(false)
        .with_visible(false);
    if let Some(work) = platform::work_area(None) {
        window_builder = window_builder.with_position(layout(work, 1., None).1);
    }
    let window = window_builder.build(&events)?;
    let mut zoom = fit(&window, true);
    let mut dark = platform::dark_mode();
    platform::style_window(window.hwnd() as _, dark);
    let mut context = WebContext::new(Some(profile.path().join("WebView")));
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_https_scheme(true)
        .with_custom_protocol("windowsplit".into(), move |_, request| {
            let uri = request.uri();
            if uri.host() == Some("localhost")
                && uri.path() == "/wizard.html"
                && uri.query().is_none()
                && request.method() == "GET"
            {
                Response::builder()
                    .header("Content-Type", "text/html; charset=utf-8")
                    .header("X-Content-Type-Options", "nosniff")
                    .header("Cache-Control", "no-store")
                    .body(Cow::Owned(html.clone()))
                    .unwrap()
            } else {
                Response::builder()
                    .status(404)
                    .body(Cow::Borrowed(&[] as &[u8]))
                    .unwrap()
            }
        })
        .with_url("windowsplit://localhost/wizard.html")
        .with_devtools(false)
        .with_browser_extensions_enabled(false)
        .with_hotkeys_zoom(false)
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_clipboard(false)
        .with_drag_drop_handler(|_| true)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_navigation_handler(|url| url == PAGE)
        .with_ipc_handler(move |request| {
            if let Some(action) = input(&request.uri().to_string(), request.body()) {
                let _ = proxy.send_event(Update::Input(action));
            }
        })
        .build(&window)?;

    let send = |value: Value| view.evaluate_script(&format!("window.setupUpdate({value})"));
    let worker = events.create_proxy();
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut ready = false;
    let mut mounted = false;
    let mut refit = false;
    let downgrade = info.mode == Mode::Downgrade;
    let mut state = if downgrade {
        State::Blocked
    } else {
        State::Ready
    };
    let mut code = if downgrade { 1638 } else { 1 };

    events.run_return(|event, _, flow| {
        *flow = if mounted {
            ControlFlow::Wait
        } else {
            ControlFlow::WaitUntil(deadline)
        };
        if !mounted && Instant::now() >= deadline {
            *flow = ControlFlow::Exit;
            return;
        }
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            }
            | Event::UserEvent(Update::Input(Action::Close {}))
                if !matches!(state, State::Busy(_)) =>
            {
                *flow = ControlFlow::Exit;
            }
            Event::WindowEvent {
                event:
                    WindowEvent::Moved(_)
                    | WindowEvent::ScaleFactorChanged { .. }
                    | WindowEvent::Resized(_),
                ..
            } => {
                refit = true;
            }
            Event::MainEventsCleared if refit && mounted && !window.is_minimized() => {
                refit = false;
                let next = fit(&window, false);
                if next != zoom && view.zoom(next).is_ok() {
                    zoom = next;
                }
            }
            Event::WindowEvent {
                event: WindowEvent::ThemeChanged(_),
                ..
            }
            | Event::UserEvent(Update::Input(Action::Theme {}))
                if ready =>
            {
                dark = platform::dark_mode();
                platform::style_window(window.hwnd() as _, dark);
                let _ = send(json!({"event":"theme","dark":dark}));
            }
            Event::UserEvent(Update::Input(Action::Ready {})) if !ready => {
                if (zoom != 1. && view.zoom(zoom).is_err())
                    || send(json!({
                        "event":"init", "info":info, "translations":dictionary,
                        "version":env!("CARGO_PKG_VERSION"), "license":payload::LICENSE, "dark":dark
                    }))
                    .is_err()
                {
                    *flow = ControlFlow::Exit;
                    return;
                }
                ready = true;
            }
            Event::UserEvent(Update::Input(Action::Mounted {})) if ready && !mounted => {
                mounted = true;
                if cfg!(test) {
                    *flow = ControlFlow::Exit;
                } else {
                    window.set_visible(true);
                    window.set_focus();
                }
            }
            Event::UserEvent(Update::Input(Action::Drag {})) if mounted => {
                let _ = window.drag_window();
            }
            Event::UserEvent(Update::Input(action)) if mounted => {
                if let Some(task) = state.task(action) {
                    state = State::Busy(task);
                    let queue = worker.clone();
                    if thread::Builder::new()
                        .spawn(move || {
                            let result = payload::execute(task, |stage| {
                                let _ = queue.send_event(Update::Progress(stage));
                            });
                            let _ = queue.send_event(Update::Finished(result));
                        })
                        .is_err()
                    {
                        let _ = worker.send_event(Update::Finished(Err(Failure::Temp)));
                    }
                }
            }
            Event::UserEvent(Update::Progress(stage)) if matches!(state, State::Busy(_)) => {
                let _ = send(json!({"event":"progress", "stage":stage}));
            }
            Event::UserEvent(Update::Finished(result)) => {
                let State::Busy(task) = state else { return };
                match result {
                    Ok(()) => {
                        code = 0;
                        state = State::Done;
                        if task == Task::Launch {
                            *flow = ControlFlow::Exit;
                        } else {
                            let _ = send(json!({"event":"done"}));
                        }
                    }
                    Err(error) => {
                        code = error.code();
                        let (next, retry) = State::failed(task, error);
                        state = next;
                        let _ =
                            send(json!({"event":"error", "reason":error.message(),"retry":retry}));
                    }
                }
            }
            _ => {}
        }
    });
    window.set_visible(false);
    platform::close_browser(view, context);
    if mounted {
        Ok(code)
    } else {
        Err("The wizard did not initialize".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_typed_same_origin_ipc_is_accepted() {
        let install = r#"{"action":"install","desktop":true,"autostart":false}"#;
        assert!(matches!(input(PAGE, install), Some(Action::Install { .. })));
        assert!(input("https://example.invalid", install).is_none());
        for bad in [
            r#"{"action":"launch","path":"C:/Windows"}"#,
            r#"{"action":"install","desktop":true,"autostart":0}"#,
            r#"{"action":"install","desktop":true,"autostart":true,"dir":"X"}"#,
            r#"{"action":"install","desktop":false}"#,
            r#"{"action":"retryOptions","desktop":false}"#,
            r#"{"action":"unknown"}"#,
        ] {
            assert!(input(PAGE, bad).is_none(), "{bad}");
        }
        assert!(input(PAGE, &format!("{}{install}", " ".repeat(257))).is_none());
    }

    #[test]
    fn retries_cannot_install_again_or_replace_choices() {
        let opts = Choices {
            desktop: true,
            autostart: false,
        };
        let install = || Action::Install {
            desktop: false,
            autostart: true,
        };
        let (state, retry) = State::failed(Task::Install(opts), Failure::Engine(1601));
        assert_eq!(retry, "options");
        assert_eq!(
            state.task(Action::RetryOptions {}),
            Some(Task::RetryOptions(opts))
        );
        for state in [
            state,
            State::Done,
            State::Blocked,
            State::Busy(Task::Install(opts)),
        ] {
            assert!(state.task(install()).is_none());
        }
        assert!(State::Ready.task(Action::Launch {}).is_none());
        assert!(State::Ready.task(Action::RetryOptions {}).is_none());
        assert_eq!(
            State::failed(Task::Install(opts), Failure::Engine(1638)).0,
            State::Blocked
        );
        assert_eq!(State::Done.task(Action::Launch {}), Some(Task::Launch));
    }

    #[test]
    fn document_binds_only_its_embedded_script_and_style() {
        let first = document().unwrap();
        let nonce = first
            .split_once("script-src 'nonce-")
            .unwrap()
            .1
            .split('\'')
            .next()
            .unwrap();
        assert_eq!(nonce.len(), 32);
        assert!(nonce.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(!document().unwrap().contains(nonce));
        assert_eq!(first.matches(nonce).count(), 4);
        for tag in ["style", "script"] {
            assert_eq!(
                first.matches(&format!("<{tag} nonce=\"{nonce}\">")).count(),
                1
            );
        }
        for directive in [
            "default-src",
            "connect-src",
            "base-uri",
            "form-action",
            "object-src",
            "frame-src",
        ] {
            assert!(first.contains(&format!("{directive} 'none'")));
        }
        assert!(!first.contains("unsafe-inline"));
        assert!(!first.contains("unsafe-eval"));
        assert!(payload::LICENSE.contains("GNU GENERAL PUBLIC LICENSE"));
        assert!(payload::LICENSE.contains("Version 3, 29 June 2007"));
    }

    #[test]
    fn translations_have_identical_keys_across_four_languages() {
        let table: Value = serde_json::from_str(TRANSLATIONS).unwrap();
        let en_keys: std::collections::BTreeSet<&str> = table["en"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        for lang in ["ko", "zh", "ja"] {
            let keys: std::collections::BTreeSet<&str> = table[lang]
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(keys, en_keys, "key mismatch for {lang}");
        }
    }

    #[test]
    fn fits_small_and_negative_work_areas_at_each_dpi() {
        for dpi in [1., 1.25, 1.5, 2.] {
            for (width, height) in [
                (1920, 1040),
                (1366, 728),
                (800, 550),
                (640, 430),
                (480, 320),
            ] {
                let work = RECT {
                    left: -width,
                    top: 40,
                    right: 0,
                    bottom: height + 40,
                };
                let (size, pos, zoom) = layout(work, dpi, None);
                assert!((size.width as f64 / dpi / zoom) >= CARD.width - 0.01);
                assert!((size.height as f64 / dpi / zoom) >= MIN_HEIGHT - 0.01);
                assert!(size.width as i32 <= width && size.height as i32 <= height);
                assert!((2 * (pos.x + width) + size.width as i32 - width).abs() <= 1);
                assert!((2 * (pos.y - 40) + size.height as i32 - height).abs() <= 1);
                let (_, bounded, _) = layout(work, dpi, Some(PhysicalPosition::new(900, -800)));
                assert!(bounded.x + size.width as i32 <= 0 && bounded.y == 40);
            }
        }
    }

    #[test]
    fn live_webview_acknowledges_the_offline_document_when_available() {
        if wry::webview_version().is_err() {
            eprintln!("WebView2 unavailable, native fallback required");
            return;
        }
        let info = Snapshot {
            lang: "ko".into(),
            installed: String::new(),
            mode: Mode::New,
            desktop: false,
            autostart: true,
            install_dir: r"%LocalAppData%\Programs\WindowSplit".into(),
        };
        assert_eq!(run(&info).unwrap(), 1);
    }
}
