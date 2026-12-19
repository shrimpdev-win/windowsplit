//! Real Win32/WPF integration. Run with ICONDOCK_TEST_EXE pointing at the updated IconDock.exe:
//! cargo test icon_dock_placement_and_restart -- --ignored --nocapture
use super::*;
use std::process::{Child, Command};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::UI::HiDpi::{
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

struct TestWindow(HWND);
impl Drop for TestWindow {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

struct TestDir(std::path::PathBuf);
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct DpiContext(DPI_AWARENESS_CONTEXT);
impl Drop for DpiContext {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

struct Fixture(Child);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_for(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for IconDock");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn groups(pid: u32) -> Vec<H> {
    app_windows()
        .into_iter()
        .filter(|h| {
            let mut owner = 0;
            unsafe { GetWindowThreadProcessId(hwnd(*h), &mut owner) };
            owner == pid
        })
        .collect()
}

fn starts_at_zone_origin(h: H, zone: &R) -> bool {
    let frame = window_rect(h);
    frame.w() <= zone.w() && frame.h() <= zone.h() && (frame.l, frame.t) == (zone.l, zone.t)
}

#[test]
fn dock_capture_uses_the_top_left_origin() {
    let zone = R {
        l: -400,
        t: -200,
        r: 400,
        b: 400,
    };
    assert!(dock_sits_in(
        &R {
            l: -400,
            t: -200,
            r: -200,
            b: -100
        },
        &zone
    ));
    assert!(
        !dock_sits_in(
            &R {
                l: -100,
                t: 50,
                r: 100,
                b: 150
            },
            &zone
        ),
        "centered dock must not count as correctly placed"
    );
    assert!(
        !dock_sits_in(
            &R {
                l: -400,
                t: -200,
                r: 800,
                b: 800
            },
            &zone
        ),
        "oversized dock is outside the zone"
    );
}

#[test]
fn owned_app_window_is_restored_before_placement() {
    unsafe {
        let create = |owner: HWND, ex| {
            let h = CreateWindowExW(
                ex,
                w!("STATIC"),
                w!("WindowSplit placement test"),
                WS_POPUP | WS_THICKFRAME,
                40,
                50,
                240,
                170,
                owner,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!h.is_null());
            TestWindow(h)
        };
        let owner = create(std::ptr::null_mut(), WS_EX_TOOLWINDOW);
        let app = create(owner.0, WS_EX_APPWINDOW | WS_EX_NOACTIVATE);
        ShowWindow(app.0, SW_SHOWMINNOACTIVE);
        assert_ne!(IsIconic(app.0), 0);
        assert!(is_app_window(app.0 as H));
        let target = R {
            l: 90,
            t: 80,
            r: 450,
            b: 320,
        };
        place(app.0 as H, &target, false).unwrap();
        assert_eq!(IsIconic(app.0), 0);
        assert_eq!(IsZoomed(app.0), 0);
        assert!(sits_in(&visible_frame(app.0 as H).1, &target, true));
    }
}

#[test]
fn ordinary_tool_windows_remain_excluded() {
    unsafe {
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            wide("STATIC").as_ptr(),
            wide("Tool filter test").as_ptr(),
            WS_POPUP,
            0,
            0,
            100,
            100,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        assert!(!h.is_null());
        let _window = TestWindow(h);
        ShowWindow(h, SW_SHOWNOACTIVATE);
        assert!(!is_snappable(h as H));
        SetPropW(h, wide("IconDock.ZoneWindow.v1").as_ptr(), 1usize as _);
        assert!(is_snappable(h as H));
        // A stale/incorrect marker must not cause resizing if the app does not acknowledge the protocol.
        let before = window_rect(h as H);
        let _ = place(
            h as H,
            &R {
                l: 50,
                t: 50,
                r: 350,
                b: 250,
            },
            false,
        );
        assert_eq!(window_rect(h as H), before);
        ShowWindow(h, SW_HIDE);
        assert!(!is_snappable(h as H));
        RemovePropW(h, wide("IconDock.ZoneWindow.v1").as_ptr());
    }
}

#[test]
#[ignore = "requires ICONDOCK_TEST_EXE; creates isolated test groups"]
fn icon_dock_placement_and_restart() {
    let _dpi = DpiContext(unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
    });
    let exe = std::env::var("ICONDOCK_TEST_EXE").expect("set ICONDOCK_TEST_EXE");
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("winsplit-icondock-{stamp}"));
    std::fs::create_dir(&dir).unwrap();
    let _dir = TestDir(dir.clone());
    let config_path = dir.join("config.json");
    let group = |name: &str, hidden: bool| {
        serde_json::json!({
            "Title": name, "X": 80.0, "Y": 80.0, "Columns": 7, "IconSize": 32,
            "AreaWidth": 256, "AreaHeight": 80,
            "Hidden": hidden, "Color": "dark", "Items": (0..5).map(|i| serde_json::json!({ "Name": format!("Item {i}"), "Path": exe })).collect::<Vec<_>>()
        })
    };
    std::fs::write(&config_path, serde_json::to_vec(&serde_json::json!({
        "Topmost": false, "Groups": [group("Zone Test", false), group("Zone Test Tools", false), group("Hidden Test", true)]
    })).unwrap()).unwrap();
    let start = || Fixture(Command::new(&exe).arg("--data").arg(&dir).spawn().unwrap());
    let fixture = start();
    wait_for(|| groups(fixture.0.id()).len() == 2);
    let windows = groups(fixture.0.id());
    let a = *windows.iter().find(|h| title(**h) == "Zone Test").unwrap();
    let b = *windows
        .iter()
        .find(|h| title(**h) == "Zone Test Tools")
        .unwrap();
    assert!(auto_sized_icon_dock(a) && !is_resizable(a));
    let rule = App {
        path: exe.clone(),
        args: String::new(),
        exe: None,
        title: Some("Zone Test".into()),
        reuse: true,
    };
    assert!(matches(a, &rule));
    assert!(
        !matches(b, &rule),
        "a group name must not match a longer group name"
    );
    let first = R {
        l: 80,
        t: 80,
        r: 500,
        b: 380,
    };
    let second = R {
        l: 520,
        t: 80,
        r: 720,
        b: 380,
    };
    place(a, &first, false).unwrap();
    place(b, &second, false).unwrap();
    wait_for(|| starts_at_zone_origin(a, &first) && starts_at_zone_origin(b, &second));
    assert!(
        window_rect(a).w() < first.w() && window_rect(a).h() < first.h(),
        "a small group must not stretch to fill the zone"
    );
    assert!(dock_sits_in(&window_rect(a), &first));
    let skip: Vec<H> = app_windows().into_iter().filter(|h| *h != a).collect();
    assert_eq!(
        window_in_zone(&first, &skip),
        Some(a),
        "capture must find a dock at the zone origin"
    );
    // Bundle matching must preserve the two separate groups, even when rules are in reverse order.
    let tpl = Template {
        name: "IconDock groups".into(),
        hotkey: None,
        launch_hotkey: None,
        monitor: None,
        grid: None,
        zones: vec![
            Zone {
                x: 0.0,
                y: 0.0,
                w: 0.5,
                h: 1.0,
                app: Some(App {
                    title: Some("Zone Test Tools".into()),
                    ..rule.clone()
                }),
            },
            Zone {
                x: 0.5,
                y: 0.0,
                w: 0.5,
                h: 1.0,
                app: Some(rule),
            },
        ],
    };
    let work = R {
        l: 80,
        t: 80,
        r: 720,
        b: 380,
    };
    assert_eq!(crate::bundle::run(&tpl, 8, &work), (2, 0));
    let rects = zone_rects(&work, &tpl.zones, 8);
    wait_for(|| starts_at_zone_origin(a, &rects[1]) && starts_at_zone_origin(b, &rects[0]));
    let (expected_a, expected_b) = (window_rect(a), window_rect(b));
    wait_for(|| {
        let Some(data) = std::fs::read(&config_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        else {
            return false;
        };
        data["Groups"][0]["AreaWidth"]
            .as_f64()
            .is_some_and(|v| v > 0.0)
            && data["Groups"][1]["AreaWidth"]
                .as_f64()
                .is_some_and(|v| v > 0.0)
    });
    // Wait for the debounce after the last bundle placement before restarting the isolated process.
    std::thread::sleep(Duration::from_millis(500));
    drop(fixture);
    let fixture = start();
    wait_for(|| groups(fixture.0.id()).len() == 2);
    wait_for(|| {
        groups(fixture.0.id()).iter().all(|h| {
            let expected = if title(*h) == "Zone Test" {
                expected_a
            } else {
                expected_b
            };
            window_rect(*h) == expected
        })
    });
    drop(fixture);
    println!("Proportional auto size, placement, group matching, hidden groups, bundle reuse and restart passed. Settings: {}", dir.display());
}
