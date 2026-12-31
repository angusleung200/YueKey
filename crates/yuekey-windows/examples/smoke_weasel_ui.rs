//! Check the live Weasel session and, on disposable hosted runners only, Windows keyboard selection.
#[cfg(windows)]
mod common;
#[cfg(windows)]
#[path = "common/first_input.rs"]
mod first_input;
#[cfg(windows)]
mod implementation {
    use anyhow::{Result, ensure};
    use std::{
        collections::BTreeMap,
        path::Path,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::*,
        Storage::FileSystem::*,
        System::{Pipes::*, WindowsProgramming::GetUserNameW},
        UI::WindowsAndMessaging::*,
    };
    use yuekey_windows::{
        native::{self, WindowsSystem, wide},
        setup, weasel,
    };
    type Response = BTreeMap<String, String>;
    pub struct Client {
        handle: HANDLE,
        session: u32,
        pid: u32,
    }
    impl Client {
        pub fn new(kind: &str, expected_pid: u32) -> Result<Self> {
            unsafe {
                let mut username = [0u16; 256];
                let mut length = username.len() as u32;
                ensure!(
                    GetUserNameW(username.as_mut_ptr(), &mut length) != 0,
                    "Cannot determine CI username"
                );
                let length = username
                    .iter()
                    .position(|u| *u == 0)
                    .unwrap_or(username.len());
                let username = String::from_utf16(&username[..length])?;
                let pipe = wide(format!(r"\\.\pipe\{username}\WeaselNamedPipe"));
                let until = Instant::now() + Duration::from_secs(15);
                let handle = loop {
                    let handle = CreateFileW(
                        pipe.as_ptr(),
                        GENERIC_READ | GENERIC_WRITE,
                        0,
                        std::ptr::null(),
                        OPEN_EXISTING,
                        0,
                        std::ptr::null_mut(),
                    );
                    if handle != INVALID_HANDLE_VALUE {
                        let mut pid = 0;
                        let known = GetNamedPipeServerProcessId(handle, &mut pid) != 0;
                        if known && pid == expected_pid {
                            break handle;
                        }
                        CloseHandle(handle);
                    }
                    ensure!(
                        Instant::now() < until,
                        "Weasel server {expected_pid} did not become ready"
                    );
                    std::thread::sleep(Duration::from_millis(100));
                };
                let mut client = Self {
                    handle,
                    session: 0,
                    pid: expected_pid,
                };
                let mode = PIPE_READMODE_MESSAGE;
                ensure!(
                    SetNamedPipeHandleState(handle, &mode, std::ptr::null(), std::ptr::null()) != 0,
                    "Cannot select Weasel pipe message mode"
                );
                let start = format!(
                    "action=session\nsession.client_app=yuekey-ci.exe\nsession.client_type={kind}\n.\n"
                );
                let response = loop {
                    let (session, response) = client.send(2, 0, &start)?;
                    client.session = session;
                    // A zero ID with no body means maintenance is still in progress.
                    // Never replay keystrokes or accept a session with a wrong schema.
                    if session != 0 || !response.is_empty() || Instant::now() >= until {
                        break response;
                    }
                    println!("Weasel PID {expected_pid} has not opened the {kind} session yet");
                    std::thread::sleep(Duration::from_millis(200));
                };
                ensure!(
                    client.session != 0
                        && response
                            .get("status.schema_id")
                            .is_some_and(|s| s == "quick_hk"),
                    "Weasel PID {expected_pid}, {kind} session {} did not load quick_hk: {response:?}",
                    client.session
                );
                ensure!(
                    response
                        .get("config.inline_preedit")
                        .is_some_and(|s| s == "1"),
                    "Inline preedit is disabled"
                );
                client.send(6, 0, "")?;
                client.send(8, (22 << 24) | (160 << 12) | 180, "")?;
                Ok(client)
            }
        }
        fn send(&self, command: u32, value: u32, body: &str) -> Result<(u32, Response)> {
            unsafe {
                let mut request = Vec::new();
                for n in [0x8000 + command, value, self.session] {
                    request.extend_from_slice(&n.to_le_bytes());
                }
                if !body.is_empty() {
                    request.extend(wide(body).into_iter().flat_map(u16::to_le_bytes));
                    ensure!(request.len() <= 65536, "Oversized Weasel test request");
                    request.resize(65536, 0);
                }
                let mut count = 0;
                ensure!(
                    WriteFile(
                        self.handle,
                        request.as_ptr(),
                        request.len() as u32,
                        &mut count,
                        std::ptr::null_mut()
                    ) != 0
                        && count as usize == request.len(),
                    "Cannot send Weasel command {command}"
                );
                ensure!(
                    FlushFileBuffers(self.handle) != 0,
                    "Cannot flush Weasel command"
                );
                let until = Instant::now() + Duration::from_secs(15);
                loop {
                    let mut available = 0;
                    ensure!(
                        PeekNamedPipe(
                            self.handle,
                            std::ptr::null_mut(),
                            0,
                            std::ptr::null_mut(),
                            &mut available,
                            std::ptr::null_mut()
                        ) != 0,
                        "Waiting for Weasel command {command}, session {}, server {} failed: {}",
                        self.session,
                        self.pid,
                        std::io::Error::last_os_error()
                    );
                    if available > 0 {
                        break;
                    }
                    ensure!(
                        Instant::now() < until,
                        "Weasel did not answer isolated session"
                    );
                    std::thread::sleep(Duration::from_millis(20));
                }
                let mut result = 0u32;
                let mut text = String::new();
                if ReadFile(
                    self.handle,
                    (&mut result as *mut u32).cast(),
                    4,
                    &mut count,
                    std::ptr::null_mut(),
                ) == 0
                {
                    ensure!(
                        GetLastError() == ERROR_MORE_DATA,
                        "Cannot read Weasel response"
                    );
                    let mut bytes = vec![0u8; 65536];
                    ensure!(
                        ReadFile(
                            self.handle,
                            bytes.as_mut_ptr(),
                            bytes.len() as u32,
                            &mut count,
                            std::ptr::null_mut()
                        ) != 0,
                        "Cannot read Weasel response body"
                    );
                    bytes.truncate(count as usize);
                    ensure!(bytes.len() % 2 == 0, "Invalid Weasel UTF-16 response");
                    let units = bytes
                        .chunks_exact(2)
                        .map(|b| u16::from_le_bytes([b[0], b[1]]))
                        .take_while(|u| *u != 0)
                        .collect::<Vec<_>>();
                    text = String::from_utf16(&units)?;
                }
                let response = text
                    .lines()
                    .filter_map(|line| line.split_once('=').map(|(k, v)| (k.into(), v.into())))
                    .collect();
                Ok((result, response))
            }
        }
        fn key(&self, value: u32) -> Result<Response> {
            Ok(self.send(4, value, "")?.1)
        }
        fn letter(&self, value: char) -> Result<Response> {
            self.key(value as u32)
        }
    }
    impl Drop for Client {
        fn drop(&mut self) {
            if self.session != 0 {
                let _ = self.send(3, 0, "");
            }
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> i32 {
        unsafe {
            let (pid, found) = &mut *(data as *mut (u32, Vec<(i64, usize, i32, i32)>));
            let mut owner = 0;
            GetWindowThreadProcessId(hwnd, &mut owner);
            let mut rect = std::mem::zeroed();
            if owner == *pid && IsWindowVisible(hwnd) != 0 && GetWindowRect(hwnd, &mut rect) != 0 {
                let width = rect.right - rect.left;
                let height = rect.bottom - rect.top;
                if width > 50 && height > 30 {
                    found.push((width as i64 * height as i64, hwnd as usize, width, height));
                }
            }
            1
        }
    }
    fn candidate_window(pid: u32) -> Result<(HWND, i32, i32)> {
        let until = Instant::now() + Duration::from_secs(5);
        let mut state: (u32, Vec<(i64, usize, i32, i32)>) = (pid, Vec::new());
        // Weasel can replace its popup while switching layout or finishing startup.
        // Require the same visible HWND and dimensions across two enumerations.
        let mut previous = None;
        while Instant::now() < until {
            state.1.clear();
            unsafe {
                EnumWindows(
                    Some(visit),
                    (&mut state as *mut (u32, Vec<(i64, usize, i32, i32)>)) as isize,
                );
            }
            let current = state.1.iter().copied().max_by_key(|x| x.0);
            if current == previous
                && let Some((_, hwnd, width, height)) = current
            {
                return Ok((hwnd as HWND, width, height));
            }
            previous = current;
            std::thread::sleep(Duration::from_millis(50));
        }
        anyhow::bail!("Weasel process {pid} did not show a stable candidate window")
    }
    pub fn first_input(pid: u32) -> Result<()> {
        super::common::guard()?;
        super::first_input::exercise()?;
        let client = Client::new("tsf", pid)?;
        client.letter('h')?;
        let typed = client.letter('i')?;
        ensure!(
            typed.get("ctx.preedit").is_some_and(|s| s == "竹戈"),
            "Incorrect first preedit: {typed:?}"
        );
        let selected = client.letter('1')?;
        ensure!(
            selected.get("commit").is_some_and(|s| s == "我"),
            "First input failed: {selected:?}"
        );
        client.key(0xff1b)?;
        println!("PASS first input with running Weasel PID {pid}: hi1 → 我");
        Ok(())
    }

    pub fn exercise(directory: &Path, output: &Path) -> Result<()> {
        super::common::guard()?;
        std::fs::create_dir_all(output)?;
        let original = yuekey_core::Settings::load(&yuekey_core::settings_path())?;
        unsafe {
            for name in ["yuekey-hk.ico", "yuekey-en.ico"] {
                for size in [16, 32, 48] {
                    let icon = LoadImageW(
                        std::ptr::null_mut(),
                        wide(directory.join("icons").join(name)).as_ptr(),
                        IMAGE_ICON,
                        size,
                        size,
                        LR_LOADFROMFILE,
                    );
                    ensure!(!icon.is_null(), "Windows could not load {name} at {size}px");
                    DestroyIcon(icon);
                }
            }
        }
        let result = (|| -> Result<serde_json::Value> {
            let mut results = Vec::new();
            for horizontal in [true, false, true] {
                let settings = yuekey_core::Settings {
                    horizontal,
                    page_size: 9,
                    show_candidates: true,
                    prediction: true,
                    ..original.clone()
                };
                setup::apply_settings(directory, &settings)?;
                // Apply changes like the app. Replacing the user's live server races
                // with Windows text services reconnecting after keyboard selection.
                let pid = weasel::check_typing(&WindowsSystem, directory, weasel::Mode::Deploy)?
                    .server_pid;
                println!("Testing live Weasel PID {pid}, horizontal={horizontal}");
                let client = Client::new("tsf", pid)?;
                client.letter('h')?;
                let typed = client.letter('i')?;
                ensure!(
                    typed.get("ctx.preedit").is_some_and(|s| s == "竹戈"),
                    "Wrong code preedit: {typed:?}"
                );
                let predicted = client.letter('1')?;
                ensure!(
                    predicted.get("commit").is_some_and(|s| s == "我")
                        && predicted.get("status.composing").is_some_and(|s| s == "1")
                        && predicted.get("ctx.preedit").is_none_or(String::is_empty)
                        && predicted.get("ctx.cand").is_some_and(|s| !s.is_empty()),
                    "Continuation did not remain list-only: {predicted:?}"
                );
                let moved = client.key(0xff53)?;
                ensure!(
                    moved.get("ctx.preedit").is_none_or(String::is_empty)
                        && moved.get("commit").is_none_or(String::is_empty),
                    "Highlight movement entered text"
                );
                let cancelled = client.key(0xff1b)?;
                ensure!(
                    cancelled.get("commit").is_none_or(String::is_empty)
                        && cancelled.get("status.composing").is_some_and(|s| s == "0"),
                    "Escape did not cancel continuation"
                );
                client.letter('h')?;
                client.letter('i')?;
                client.letter('1')?;
                let accepted = client.letter('1')?;
                ensure!(
                    accepted.get("commit").is_some_and(|s| s == "同")
                        && accepted.get("status.composing").is_some_and(|s| s == "0"),
                    "Continuation acceptance failed: {accepted:?}"
                );
                client.letter('h')?;
                client.letter('i')?;
                client.letter('1')?;
                ensure!(
                    client
                        .letter('v')?
                        .get("commit")
                        .is_none_or(String::is_empty),
                    "New code committed continuation"
                );
                client.key(0xff1b)?;
                drop(client);
                let client = Client::new("ime", pid)?;
                client.letter('h')?;
                client.letter('i')?;
                let (hwnd, width, height) = candidate_window(pid)?;
                ensure!(
                    (width > height) == horizontal,
                    "Candidate orientation mismatch: horizontal={horizontal}, {width}x{height}"
                );
                // Keep the session open and check ownership again at capture time.
                unsafe {
                    native::visual::capture_window(
                        hwnd,
                        &output.join(format!("candidates-{}.bmp", results.len())),
                        Some(pid),
                    )?;
                }
                client.key(0xff1b)?;
                drop(client);
                results.push(serde_json::json!({"server_pid":pid,"horizontal":horizontal,"width":width,"height":height,"preedit":predicted.get("ctx.preedit")}));
            }
            Ok(serde_json::json!(results))
        })();
        let restored = setup::apply_settings(directory, &original)
            .and_then(|()| weasel::check_typing(&WindowsSystem, directory, weasel::Mode::Deploy));
        let result = result?;
        restored?;
        std::fs::write(
            output.join("candidate-ui.json"),
            serde_json::to_vec_pretty(&result)?,
        )?;
        Ok(())
    }
}
fn main() -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        use anyhow::Context;
        common::guard()?;
        if std::env::args().nth(1).as_deref() == Some("--first-input") {
            return implementation::first_input(
                std::env::args()
                    .nth(2)
                    .context("Missing server PID")?
                    .parse()?,
            );
        }
        let output = std::path::PathBuf::from(
            std::env::args_os()
                .nth(1)
                .context("Usage: smoke_weasel_ui OUTPUT")?,
        );
        implementation::exercise(&yuekey_windows::native::rime_directory()?, &output)?;
        println!(
            "PASS installed Weasel candidates, list-only continuations, confirmation and cancellation"
        );
        Ok(())
    }
    #[cfg(not(windows))]
    {
        anyhow::bail!("Requires a disposable Windows Actions runner")
    }
}
