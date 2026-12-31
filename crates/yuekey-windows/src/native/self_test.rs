//! Opt-in tests touch owned temporary files/windows only. No microphone is opened.
use crate::{
    native::{self, Badge, WindowsInput, wide},
    setup,
    state::{Request, RequestState},
};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::{
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::ClientToScreen,
    UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
fn settle(duration: Duration) {
    let until = Instant::now() + duration;
    while Instant::now() < until {
        Badge::pump();
        std::thread::sleep(Duration::from_millis(3));
    }
}
pub fn run(report: &Path, models: Option<&Path>) -> Result<i32> {
    if let Some(parent) = report.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut value = json!({"ok":false,"microphone_opened":false});
    let result = checks(report, models, &mut value);
    match result {
        Ok(()) => value["ok"] = json!(true),
        Err(error) => value["error"] = json!(format!("{error:#}")),
    }
    yuekey_core::atomic_write(report, &serde_json::to_vec_pretty(&value)?)?;
    Ok(if value["ok"] == true { 0 } else { 1 })
}
fn checks(report: &Path, models: Option<&Path>, value: &mut serde_json::Value) -> Result<()> {
    unsafe {
        native::dpi_awareness();
        ensure!(
            std::mem::size_of::<INPUT>()
                == if cfg!(target_pointer_width = "64") {
                    40
                } else {
                    28
                },
            "Incorrect INPUT ABI"
        );
        value["input_size"] = json!(std::mem::size_of::<INPUT>());
        value["architecture"] = json!(if cfg!(target_arch = "aarch64") {
            "arm64"
        } else if cfg!(target_arch = "x86_64") {
            "x64"
        } else {
            "x86"
        });
        let resources = native::resources()?;
        for name in setup::FILES {
            ensure!(
                resources.join("windows-data").join(name).is_file(),
                "Missing typing payload {name}"
            );
        }
        value["rime_payload"] = json!(true);
        let temporary = std::env::temp_dir().join(format!(
            "yuekey-rust-self-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        std::fs::create_dir(&temporary)?;
        struct Temporary(std::path::PathBuf);
        impl Drop for Temporary {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _temporary = Temporary(temporary.clone());
        let original = b"# own temporary configuration\npatch: {}\n";
        std::fs::write(temporary.join("default.custom.yaml"), original)?;
        let backup = setup::install(
            &temporary,
            &resources.join("windows-data"),
            &yuekey_core::Settings::default(),
        )?;
        ensure!(
            backup
                .canonicalize()?
                .starts_with(temporary.canonicalize()?),
            "Backup escaped owned test directory"
        );
        setup::apply_settings(
            &temporary,
            &yuekey_core::Settings {
                page_size: 5,
                ..Default::default()
            },
        )?;
        ensure!(
            setup::uninstall(&temporary)?.is_empty(),
            "Temporary removal did not restore all files"
        );
        ensure!(
            std::fs::read(temporary.join("default.custom.yaml"))? == original,
            "Configuration round trip changed bytes"
        );
        value["install_restore"] = json!(true);
        let database = temporary.join("quick_hk.userdb");
        std::fs::create_dir(&database)?;
        std::fs::write(database.join("data.ldb"), b"own fixture")?;
        {
            let _lock = setup::LearningLock::acquire(&database)?;
            ensure!(
                setup::reset_learning(&temporary).is_err(),
                "Live learning lock was ignored"
            );
        }
        let backup =
            setup::reset_learning(&temporary)?.context("Learning reset did not create backup")?;
        ensure!(
            std::fs::read(backup.join("data.ldb"))? == b"own fixture",
            "Learning backup mismatch"
        );
        value["learning_lock"] = json!(true);
        let input = WindowsInput::new()?;
        let mut badge = Badge::new()?;
        let (_window, normal, password) = test_controls()?;
        let parent = _window.0;
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut target = None;
        let mut stable = Instant::now();
        while Instant::now() < deadline {
            settle(Duration::from_millis(10));
            let candidate = input.target().filter(|t| t.window == parent as usize);
            if candidate != target {
                target = candidate;
                stable = Instant::now();
            }
            if target.is_some() && stable.elapsed() >= Duration::from_secs(1) {
                break;
            }
        }
        let target = target.context("UI Automation did not settle on the isolated Edit control")?;
        let anchor = target
            .anchor
            .context("Own Edit control has no caret anchor")?;
        for cycle in 0..5 {
            badge.show(Some(&target), RequestState::Recording, 0.5);
            settle(Duration::from_millis(150));
            ensure!(GetForegroundWindow() == parent, "Badge stole focus");
            ensure!(
                input.target().as_ref() == Some(&target),
                "Badge invalidated target identity"
            );
            let mut rect = std::mem::zeroed();
            ensure!(
                GetWindowRect(badge.hwnd(), &mut rect) != 0,
                "Badge geometry unavailable"
            );
            ensure!(
                ((rect.left + rect.right) as f64 / 2.0 - anchor.x).abs() <= 2.0,
                "Badge is not centered on the caret"
            );
            let scale = (GetDpiForWindow(parent) as f64 / 96.0).max(1.0);
            ensure!(
                rect.right - rect.left == (64.0 * scale).round() as i32
                    && rect.bottom - rect.top == (24.0 * scale).round() as i32,
                "Incorrect badge DPI size"
            );
            if cycle == 0 && std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true") {
                native::visual::capture_window(
                    badge.hwnd(),
                    &report.with_file_name("dictation-badge.bmp"),
                    None,
                )?;
            }
            badge.hide();
            settle(Duration::from_millis(80));
            ensure!(
                IsWindowVisible(badge.hwnd()) == 0,
                "Cancelled badge remained visible"
            );
            ensure!(
                input.target().as_ref() == Some(&target),
                "Hiding badge invalidated target identity"
            );
        }
        value["nonactivating_overlay_cycles"] = json!(5);
        let mut request = Request::new("owned-self-test".into(), target.clone());
        request.state = RequestState::Finishing;
        ensure!(
            request.consume("owned-self-test", input.target().as_ref()),
            "Valid own target rejected"
        );
        ensure!(input.insert("我，𨋢", &target), "Unicode SendInput failed");
        ensure!(
            !request.consume("owned-self-test", input.target().as_ref()),
            "Duplicate result allowed"
        );
        settle(Duration::from_millis(150));
        let mut text = [0u16; 100];
        GetWindowTextW(normal, text.as_mut_ptr(), text.len() as i32);
        let len = text.iter().position(|x| *x == 0).unwrap_or(text.len());
        ensure!(
            String::from_utf16(&text[..len])? == "我，𨋢",
            "Unicode did not reach isolated control exactly once"
        );
        SetFocus(password);
        settle(Duration::from_millis(300));
        ensure!(
            input.target().is_none(),
            "Password control was not rejected"
        );
        ensure!(
            !input.insert("forbidden", &target),
            "Stale target was not rejected"
        );
        value["unicode_and_password_guards"] = json!(true);
        drop(badge);
        drop(input);
        drop(_window);
        if let Some(models) = models {
            yuekey_speech::prepare_models(models, |_| {})?;
            let mut recognizer = yuekey_speech::Recognizer::new(models)?;
            ensure!(
                recognizer.transcribe_pcm(&vec![0; 32000], true)?.is_empty(),
                "Speech model silence check failed"
            );
            drop(recognizer);
            let sample = temporary.join("public-yue-test.wav");
            yuekey_speech::prepare_sample(&sample)?;
            let decoded = yuekey_speech::transcribe_wav(models, &sample)?;
            ensure!(
                decoded["text"].as_str().is_some_and(|t| t.contains("企鵝")),
                "Public Cantonese sample did not decode correctly"
            );
            value["cpu_models"] = json!(true);
            value["cantonese_fixture"] = json!(decoded);
        }
        value["microphones"] = json!(yuekey_speech::microphones()?);
        value["pages"] = json!(yuekey_ui::self_test(
            report.parent().unwrap_or(Path::new("."))
        )?);
        Ok(())
    }
}

pub struct TestWindow(HWND);
impl Drop for TestWindow {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
impl TestWindow {
    pub fn handle(&self) -> HWND {
        self.0
    }
}
pub fn test_controls() -> Result<(TestWindow, HWND, HWND)> {
    unsafe {
        let parent = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide("YueKey isolated Rust smoke test").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            100,
            100,
            450,
            220,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        ensure!(!parent.is_null(), "Could not create isolated test window");
        let window = TestWindow(parent);
        let normal = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            wide("").as_ptr(),
            WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
            20,
            40,
            360,
            30,
            parent,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        let password = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            wide("").as_ptr(),
            WS_CHILD | WS_VISIBLE | (ES_AUTOHSCROLL | ES_PASSWORD) as u32,
            20,
            90,
            360,
            30,
            parent,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        ensure!(
            !normal.is_null() && !password.is_null(),
            "Could not create isolated Edit controls"
        );
        ShowWindow(parent, SW_RESTORE);
        if SetForegroundWindow(parent) == 0
            && std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
        {
            ensure!(
                SetWindowPos(
                    parent,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOACTIVATE
                ) != 0,
                "Could not expose own test window"
            );
            let mut point = POINT { x: 10, y: 10 };
            ensure!(
                ClientToScreen(normal, &mut point) != 0,
                "Could not locate own test field"
            );
            // Allow the hosted desktop to finish bringing the new window to the top.
            let until = Instant::now() + Duration::from_secs(3);
            while WindowFromPoint(point) != normal && Instant::now() < until {
                settle(Duration::from_millis(50));
            }
            ensure!(
                WindowFromPoint(point) == normal,
                "Own test field is covered; refusing to click"
            );
            ensure!(
                SetCursorPos(point.x, point.y) != 0,
                "Could not move within own test field"
            );
            let clicks = [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP].map(|flags| INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: 0,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
            let mut cursor = POINT::default();
            ensure!(
                GetCursorPos(&mut cursor) != 0 && WindowFromPoint(cursor) == normal,
                "Pointer is outside the test field; refusing to click"
            );
            ensure!(
                SendInput(2, clicks.as_ptr(), std::mem::size_of::<INPUT>() as i32) == 2,
                "Own test click was rejected"
            );
        } else {
            SetFocus(normal);
        }
        Ok((window, normal, password))
    }
}
