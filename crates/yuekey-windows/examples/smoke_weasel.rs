//! Exercise Weasel's actual librime in a temporary profile, without installing an IME.
#[cfg(windows)]
mod implementation {
    use anyhow::{Context, Result, ensure};
    use std::{
        ffi::{CStr, CString, c_char, c_void},
        path::Path,
    };
    use windows_sys::Win32::{Foundation::*, System::LibraryLoader::*};
    #[repr(C)]
    struct Traits {
        size: i32,
        shared: *const c_char,
        user: *const c_char,
        name: *const c_char,
        code: *const c_char,
        version: *const c_char,
        app: *const c_char,
        modules: *const *const c_char,
        min_log: i32,
        log: *const c_char,
        prebuilt: *const c_char,
        staging: *const c_char,
    }
    #[repr(C)]
    struct Api {
        size: i32,
        slots: [*const c_void; 35],
    }
    #[repr(C)]
    #[derive(Default)]
    struct Commit {
        size: i32,
        text: *const c_char,
    }
    #[repr(C)]
    #[derive(Default)]
    struct Composition {
        length: i32,
        cursor: i32,
        start: i32,
        end: i32,
        preedit: *const c_char,
    }
    #[repr(C)]
    struct Candidate {
        text: *const c_char,
        comment: *const c_char,
        reserved: *const c_void,
    }
    #[repr(C)]
    #[derive(Default)]
    struct Menu {
        size: i32,
        page: i32,
        last: i32,
        highlight: i32,
        count: i32,
        candidates: *const Candidate,
        keys: *const c_char,
    }
    #[repr(C)]
    #[derive(Default)]
    struct RimeContext {
        size: i32,
        composition: Composition,
        menu: Menu,
        preview: *const c_char,
        labels: *const *const c_char,
    }
    macro_rules! call{($api:expr,$slot:expr,$ty:ty $(,$arg:expr)*)=>{{let f: $ty=std::mem::transmute($api.slots[$slot]);f($($arg),*)}};}
    unsafe fn text(raw: *const c_char) -> Result<String> {
        if raw.is_null() {
            return Ok(String::new());
        }
        Ok(unsafe { CStr::from_ptr(raw) }.to_str()?.to_owned())
    }
    unsafe fn key(api: &Api, session: usize, key: i32, modifiers: i32) -> Result<String> {
        unsafe {
            call!(
                api,
                18,
                unsafe extern "C" fn(usize, i32, i32) -> i32,
                session,
                key,
                modifiers
            );
            let mut commit = Commit {
                size: (std::mem::size_of::<Commit>() - 4) as i32,
                ..Default::default()
            };
            if call!(
                api,
                21,
                unsafe extern "C" fn(usize, *mut Commit) -> i32,
                session,
                &mut commit
            ) != 0
            {
                let value = text(commit.text);
                call!(
                    api,
                    22,
                    unsafe extern "C" fn(*mut Commit) -> i32,
                    &mut commit
                );
                value
            } else {
                Ok(String::new())
            }
        }
    }
    unsafe fn snapshot(
        api: &Api,
        session: usize,
        preferences: bool,
        prediction: bool,
    ) -> Result<Vec<String>> {
        unsafe {
            let mut context = RimeContext {
                size: (std::mem::size_of::<RimeContext>() - 4) as i32,
                ..Default::default()
            };
            ensure!(
                call!(
                    api,
                    23,
                    unsafe extern "C" fn(usize, *mut RimeContext) -> i32,
                    session,
                    &mut context
                ) != 0,
                "Rime did not return context"
            );
            let result = (|| -> Result<Vec<String>> {
                ensure!(
                    (0..=1000).contains(&context.menu.count),
                    "Invalid Rime candidate count"
                );
                let count = context.menu.count as usize;
                ensure!(
                    count == 0 || !context.menu.candidates.is_null(),
                    "Missing Rime candidates"
                );
                let mut values = Vec::new();
                for n in 0..count {
                    values.push(text((*context.menu.candidates.add(n)).text)?);
                }
                if !values.is_empty() {
                    ensure!(
                        context.menu.size == if preferences { 5 } else { 9 },
                        "Wrong candidate page size"
                    );
                }
                if prediction {
                    ensure!(!values.is_empty(), "Missing portable continuations");
                    ensure!(
                        context.menu.highlight >= 0 && (context.menu.highlight as usize) < count,
                        "Invalid candidate highlight"
                    );
                    ensure!(
                        text(context.preview)? == values[context.menu.highlight as usize],
                        "Prediction preview differs from highlighted candidate"
                    );
                    ensure!(
                        context.composition.length == 0
                            && text(context.composition.preedit)?.is_empty(),
                        "Continuation leaked into client preedit"
                    );
                }
                Ok(values)
            })();
            call!(
                api,
                24,
                unsafe extern "C" fn(*mut RimeContext) -> i32,
                &mut context
            );
            result
        }
    }
    unsafe fn assert_default(api: &Api, session: usize) -> Result<()> {
        unsafe {
            let mut schema = [0u8; 128];
            ensure!(
                session != 0
                    && call!(
                        api,
                        33,
                        unsafe extern "C" fn(usize, *mut u8, usize) -> i32,
                        session,
                        schema.as_mut_ptr(),
                        schema.len()
                    ) != 0,
                "Missing Rime session/schema"
            );
            ensure!(
                CStr::from_ptr(schema.as_ptr().cast()).to_bytes() == b"quick_hk",
                "YueKey is not default schema"
            );
            Ok(())
        }
    }
    pub fn exercise(library: &Path, source: &Path, preferences: bool) -> Result<()> {
        unsafe {
            let module = LoadLibraryExW(
                yuekey_windows::native::wide(library).as_ptr(),
                std::ptr::null_mut(),
                LOAD_WITH_ALTERED_SEARCH_PATH,
            );
            ensure!(
                !module.is_null(),
                "Could not load Weasel librime: {}",
                std::io::Error::last_os_error()
            );
            struct Library(HMODULE);
            impl Drop for Library {
                fn drop(&mut self) {
                    unsafe {
                        FreeLibrary(self.0);
                    }
                }
            }
            let _library = Library(module);
            let get: unsafe extern "C" fn() -> *const Api = std::mem::transmute(
                GetProcAddress(module, c"rime_get_api".as_ptr().cast())
                    .context("Weasel does not export rime_get_api")?,
            );
            let api = get().as_ref().context("Rime API is unavailable")?;
            ensure!(
                api.size as usize >= std::mem::size_of::<Api>() - 4,
                "Rime API prefix is too short"
            );
            let tmp = tempfile::tempdir()?;
            let user = tmp.path().join("user");
            let shared = tmp.path().join("shared");
            std::fs::create_dir(&user)?;
            std::fs::create_dir(&shared)?;
            let settings = if preferences {
                yuekey_core::Settings {
                    page_size: 5,
                    learning: false,
                    prediction: false,
                    show_candidates: false,
                    ascii_punctuation: true,
                    switch_key: "Shift_R".into(),
                    ..Default::default()
                }
            } else {
                Default::default()
            };
            yuekey_windows::setup::install(&user, source, &settings)?;
            std::fs::write(
                shared.join("default.yaml"),
                b"config_version: '1'\nschema_list:\n  - schema: luna_pinyin\n",
            )?;
            std::fs::write(
                user.join("user.yaml"),
                b"var:\n  previously_selected_schema: luna_pinyin\n",
            )?;
            let user = CString::new(user.to_string_lossy().as_bytes())?;
            let shared = CString::new(shared.to_string_lossy().as_bytes())?;
            let modules = [c"default".as_ptr(), c"lua".as_ptr(), std::ptr::null()];
            let traits = Traits {
                size: (std::mem::size_of::<Traits>() - 4) as i32,
                shared: shared.as_ptr(),
                user: user.as_ptr(),
                name: std::ptr::null(),
                code: std::ptr::null(),
                version: std::ptr::null(),
                app: c"rime.yuekey_test".as_ptr(),
                modules: modules.as_ptr(),
                min_log: 2,
                log: user.as_ptr(),
                prebuilt: std::ptr::null(),
                staging: std::ptr::null(),
            };
            call!(api, 0, unsafe extern "C" fn(*const Traits), &traits);
            call!(api, 2, unsafe extern "C" fn(*const Traits), &traits);
            let result = (|| -> Result<()> {
                call!(api, 4, unsafe extern "C" fn(i32) -> i32, 1);
                call!(api, 6, unsafe extern "C" fn());
                let session = call!(api, 13, unsafe extern "C" fn() -> usize);
                assert_default(api, session)?;
                if preferences {
                    ensure!(
                        call!(
                            api,
                            28,
                            unsafe extern "C" fn(usize, *const c_char) -> i32,
                            session,
                            c"prediction".as_ptr()
                        ) == 0,
                        "Prediction option enabled"
                    );
                    ensure!(
                        call!(
                            api,
                            28,
                            unsafe extern "C" fn(usize, *const c_char) -> i32,
                            session,
                            c"ascii_punct".as_ptr()
                        ) != 0,
                        "ASCII punctuation option disabled"
                    );
                    key(api, session, 'h' as i32, 0)?;
                    key(api, session, 'i' as i32, 0)?;
                    ensure!(
                        snapshot(api, session, true, false)?.is_empty(),
                        "Hidden candidates appeared before Space"
                    );
                    ensure!(
                        key(api, session, 32, 0)?.is_empty(),
                        "Space prematurely committed"
                    );
                    ensure!(
                        snapshot(api, session, true, false)?
                            .first()
                            .is_some_and(|s| s == "我"),
                        "Wrong first candidate"
                    );
                    ensure!(
                        key(api, session, '1' as i32, 0)? == "我",
                        "Wrong candidate selected"
                    );
                    ensure!(
                        snapshot(api, session, true, false)?.is_empty(),
                        "Disabled predictions appeared"
                    );
                    ensure!(
                        !tmp.path().join("user/quick_hk.userdb").exists(),
                        "Disabled learning opened a database"
                    );
                    key(api, session, 0xffe1, 0)?;
                    key(api, session, 0xffe1, 1 << 30)?;
                    ensure!(
                        call!(
                            api,
                            28,
                            unsafe extern "C" fn(usize, *const c_char) -> i32,
                            session,
                            c"ascii_mode".as_ptr()
                        ) == 0,
                        "Disabled left Shift changed language"
                    );
                    for expected in [true, false] {
                        key(api, session, 0xffe2, 0)?;
                        key(api, session, 0xffe2, 1 << 30)?;
                        ensure!(
                            (call!(
                                api,
                                28,
                                unsafe extern "C" fn(usize, *const c_char) -> i32,
                                session,
                                c"ascii_mode".as_ptr()
                            ) != 0)
                                == expected,
                            "Right Shift did not change language"
                        );
                    }
                    ensure!(
                        call!(
                            api,
                            18,
                            unsafe extern "C" fn(usize, i32, i32) -> i32,
                            session,
                            ',' as i32,
                            0
                        ) == 0,
                        "English punctuation was not passed through"
                    );
                } else {
                    for (keys, expected) in [
                        ("hi1", "我"),
                        ("zb1", "，"),
                        ("zd1", "。"),
                        ("zf1", "‧"),
                        ("zk1", "︰"),
                        ("zt1", "﹖"),
                        ("zu1", "﹗"),
                        ("hio", "我"),
                        ("zz ", ""),
                    ] {
                        let mut committed = String::new();
                        for letter in keys.chars() {
                            committed.push_str(&key(api, session, letter as i32, 0)?);
                        }
                        ensure!(
                            committed == expected,
                            "{keys} committed {committed:?}, expected {expected:?}"
                        );
                        call!(api, 20, unsafe extern "C" fn(usize), session);
                    }
                    for (letters, modifiers) in [("HI", 0), ("HI", 2), ("HI", 1), ("hi", 3)] {
                        for letter in letters.chars() {
                            ensure!(
                                key(api, session, letter as i32, modifiers)?.is_empty(),
                                "Unexpected modified-key commit"
                            );
                        }
                        ensure!(
                            snapshot(api, session, false, false)?[0] == "我",
                            "Modified letters selected wrong candidate"
                        );
                        ensure!(
                            key(api, session, '1' as i32, modifiers & 2)? == "我",
                            "Modified selection failed"
                        );
                        call!(api, 20, unsafe extern "C" fn(usize), session);
                    }
                    let select = |word: &str| -> Result<String> {
                        let values = snapshot(api, session, false, false)?;
                        let index = values
                            .iter()
                            .position(|v| v == word)
                            .context("Expected candidate missing")?;
                        key(api, session, '1' as i32 + index as i32, 0)
                    };
                    key(api, session, 'o' as i32, 0)?;
                    key(api, session, 'f' as i32, 0)?;
                    ensure!(select("你")? == "你", "Wrong candidate selected");
                    ensure!(
                        snapshot(api, session, false, true)?.contains(&"好".into()),
                        "Missing portable continuation"
                    );
                    let second = call!(api, 13, unsafe extern "C" fn() -> usize);
                    assert_default(api, second)?;
                    ensure!(
                        snapshot(api, second, false, false)?.is_empty(),
                        "Predictions leaked to another session"
                    );
                    ensure!(select("好")? == "好", "Continuation failed");
                    ensure!(
                        snapshot(api, session, false, false)?.is_empty(),
                        "Prediction chaining did not stop"
                    );
                    for punctuation in [false, true] {
                        key(api, session, 'o' as i32, 0)?;
                        key(api, session, 'f' as i32, 0)?;
                        select("你")?;
                        ensure!(
                            snapshot(api, session, false, false)?.contains(&"好".into()),
                            "Missing continuation"
                        );
                        if punctuation {
                            ensure!(
                                key(api, session, 'z' as i32, 0)?.is_empty()
                                    && key(api, session, 'b' as i32, 0)?.is_empty()
                                    && key(api, session, '1' as i32, 0)? == "，",
                                "Punctuation failed"
                            );
                        } else {
                            key(api, session, 0xff1b, 0)?;
                        }
                        ensure!(
                            snapshot(api, session, false, false)?.is_empty(),
                            "Cancelled/punctuation predictions reappeared"
                        );
                    }
                    call!(
                        api,
                        27,
                        unsafe extern "C" fn(usize, *const c_char, i32),
                        session,
                        c"prediction".as_ptr(),
                        0
                    );
                    key(api, session, 'o' as i32, 0)?;
                    key(api, session, 'f' as i32, 0)?;
                    select("你")?;
                    ensure!(
                        snapshot(api, session, false, false)?.is_empty(),
                        "Disabled predictions appeared"
                    );
                    call!(api, 15, unsafe extern "C" fn(usize) -> i32, second);
                }
                call!(api, 15, unsafe extern "C" fn(usize) -> i32, session);
                Ok(())
            })();
            call!(api, 3, unsafe extern "C" fn());
            result
        }
    }
}
fn main() -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        let mut args = std::env::args_os().skip(1);
        let library = args
            .next()
            .map(std::path::PathBuf::from)
            .or_else(|| {
                yuekey_windows::weasel::detect(&yuekey_windows::native::WindowsSystem)
                    .ok()
                    .flatten()
                    .map(|i| i.root.join("rime.dll"))
            })
            .ok_or_else(|| {
                anyhow::anyhow!("Usage: smoke_weasel DLL WINDOWS_DATA [--preferences]")
            })?;
        let source = args
            .next()
            .map(std::path::PathBuf::from)
            .unwrap_or(yuekey_windows::native::resources()?.join("windows-data"));
        let preferences = args.next().is_some();
        implementation::exercise(&library, &source, preferences)?;
        if !preferences {
            let status = std::process::Command::new(std::env::current_exe()?)
                .arg(&library)
                .arg(&source)
                .arg("--preferences")
                .status()?;
            anyhow::ensure!(status.success(), "Rime preferences process failed");
        }
        println!("PASS actual Weasel Rime typing, prediction, punctuation and preferences");
        Ok(())
    }
    #[cfg(not(windows))]
    {
        anyhow::bail!("Requires Windows and the official matching-architecture Weasel DLL")
    }
}
