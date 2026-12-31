//! Installation lifecycle tests are permitted only on clean disposable Actions VMs.
#[cfg(windows)]
mod common;
#[cfg(windows)]
mod implementation {
    use anyhow::{Context, Result, ensure};
    use std::{
        ffi::OsString,
        path::{Path, PathBuf},
        time::{Duration, Instant},
    };
    use yuekey_windows::{
        native::{self, WindowsSystem},
        setup,
        weasel::{self, System},
    };
    const UNINSTALL_KEY: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\YueKey.Companion_is1";
    fn registered() -> Result<bool> {
        WindowsSystem.key_exists(false, UNINSTALL_KEY, 0x100)
    }
    fn quiet() -> Vec<OsString> {
        ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"]
            .map(OsString::from)
            .to_vec()
    }
    fn run(path: &Path, args: Vec<OsString>, seconds: u64) -> Result<()> {
        super::common::run(path, &args, Duration::from_secs(seconds))
    }
    fn read_json(path: &Path) -> Result<serde_json::Value> {
        Ok(serde_json::from_slice(
            &std::fs::read(path).with_context(|| format!("Missing {}", path.display()))?,
        )?)
    }
    fn simulate_disabled_profile() -> Result<()> {
        use windows::{
            Win32::{
                System::Com::*,
                UI::TextServices::{CLSID_TF_InputProcessorProfiles, ITfInputProcessorProfiles},
            },
            core::GUID,
        };
        let clsid = GUID::try_from(weasel::TIP_CLSID.trim_matches(['{', '}']))?;
        let guid = GUID::try_from(weasel::TIP_PROFILE.trim_matches(['{', '}']))?;
        struct Com;
        impl Drop for Com {
            fn drop(&mut self) {
                unsafe { CoUninitialize() }
            }
        }
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let _com = Com;
            let profiles: ITfInputProcessorProfiles =
                CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)?;
            profiles.EnableLanguageProfile(&clsid, 0x0404, &guid, false)?;
            ensure!(
                !profiles
                    .IsEnabledLanguageProfile(&clsid, 0x0404, &guid)?
                    .as_bool(),
                "Test did not disable Weasel"
            );
        }
        Ok(())
    }
    fn verify_first_input(app: &Path, examples: &Path, output: &Path, stage: &str) -> Result<()> {
        let report = output.join(format!("{stage}-health.json"));
        let checked = run(
            &app.join("YueKey.exe"),
            vec![
                "--check-typing".into(),
                "--setup-report".into(),
                report.clone().into_os_string(),
            ],
            60,
        );
        let status = read_json(&report)?;
        ensure!(
            status["ok"] == true
                && status["health"]["profile_enabled"] == true
                && status["health"]["schema"] == "quick_hk"
                && status["health"]["repairs"] == serde_json::json!([]),
            "{stage}: invalid typing health: {status}"
        );
        checked?;
        let pid = status["health"]["server_pid"]
            .as_u64()
            .context("No live Weasel process")?;
        run(
            &examples.join("smoke_weasel_ui.exe"),
            vec!["--first-input".into(), pid.to_string().into()],
            60,
        )
    }
    fn machine(path: &Path) -> Result<u16> {
        let data = std::fs::read(path)?;
        ensure!(
            data.len() >= 64 && &data[..2] == b"MZ",
            "Not a PE image: {}",
            path.display()
        );
        let pe = u32::from_le_bytes(data[60..64].try_into().unwrap()) as usize;
        ensure!(
            pe + 6 <= data.len() && &data[pe..pe + 4] == b"PE\0\0",
            "Invalid PE image"
        );
        Ok(u16::from_le_bytes(data[pe + 4..pe + 6].try_into().unwrap()))
    }
    fn find_dll(root: &Path, expected: u16) -> Result<Option<PathBuf>> {
        for item in std::fs::read_dir(root)? {
            let item = item?;
            let path = item.path();
            if item.file_type()?.is_dir() {
                if let Some(found) = find_dll(&path, expected)? {
                    return Ok(Some(found));
                }
            } else if item.file_name().to_string_lossy().starts_with("rime")
                && path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("dll"))
                && machine(&path).ok() == Some(expected)
            {
                return Ok(Some(path));
            }
        }
        Ok(None)
    }
    fn prepare_runner_desktop() -> Result<()> {
        if cfg!(target_arch = "aarch64") {
            unsafe {
                use windows_sys::Win32::UI::WindowsAndMessaging::*;
                let title = native::wide("Microsoft account");
                let prompt = FindWindowW(std::ptr::null(), title.as_ptr());
                if !prompt.is_null() {
                    println!(
                        "Dismissing the Windows ARM64 runner first-login prompt before installation"
                    );
                    ensure!(
                        PostMessageW(prompt, WM_CLOSE, 0, 0) != 0,
                        "Cannot dismiss known runner first-login prompt"
                    );
                    let until = Instant::now() + Duration::from_secs(10);
                    while !FindWindowW(std::ptr::null(), title.as_ptr()).is_null()
                        && Instant::now() < until
                    {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    ensure!(
                        FindWindowW(std::ptr::null(), title.as_ptr()).is_null(),
                        "Runner first-login prompt remained open"
                    );
                    // This image defers login startup items until after the prompt.
                    // Allow the shell to finish before installing either program,
                    // or it can relaunch both in the middle of the desktop tests.
                    println!("Allowing the hosted ARM64 desktop to complete first login");
                    std::thread::sleep(Duration::from_secs(45));
                }
            }
        }
        Ok(())
    }
    pub fn main() -> Result<()> {
        super::common::guard()?;
        ensure!(
            std::env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted"),
            "Requires a disposable hosted runner"
        );

        let mut args = std::env::args_os().skip(1);
        let installer = PathBuf::from(
            args.next()
                .context("Usage: test_windows_installer SETUP OUTPUT [MODELS]")?,
        )
        .canonicalize()?;
        let output = PathBuf::from(args.next().context("Missing output directory")?);
        let models = args.next().map(PathBuf::from);
        ensure!(installer.is_file(), "Missing built YueKey installer");
        let examples = std::env::current_exe()?
            .parent()
            .context("Missing test binary directory")?
            .to_path_buf();
        for name in [
            "smoke_weasel.exe",
            "smoke_weasel_ui.exe",
            "smoke_keyboard_icon.exe",
        ] {
            ensure!(
                examples.join(name).is_file(),
                "Build and co-locate {name} before running installer tests"
            );
        }
        prepare_runner_desktop()?;
        let data = native::data_directory()?;
        let appdata = PathBuf::from(std::env::var_os("APPDATA").context("APPDATA is missing")?);
        let rime = appdata.join("Rime");
        let shortcut = appdata.join("Microsoft/Windows/Start Menu/Programs/YueKey/YueKey.lnk");
        let startup = appdata.join("Microsoft/Windows/Start Menu/Programs/Startup/YueKey.lnk");
        ensure!(
            !registered()?,
            "An existing YueKey installation must not be touched"
        );
        ensure!(
            ![&data, &rime, &shortcut, &startup]
                .iter()
                .any(|p| p.exists()),
            "Expected clean disposable profile; no existing data may be touched"
        );
        ensure!(
            weasel::detect(&WindowsSystem)?.is_none(),
            "Do not modify an existing Weasel installation"
        );
        std::fs::create_dir_all(&output)?;
        let original = b"# existing preferences\npatch: {}\n";
        let learned = rime.join("quick_hk.userdb/keep.txt");
        let temporary = tempfile::Builder::new()
            .prefix("YueKey installer ")
            .tempdir()?;
        let app = temporary.path().join("粵鍵 user programs");
        let mut first_backup = None;
        let mut engine_hash = None;
        let mut original_icons = None;
        for step in ["first", "install", "repair"] {
            let mut args = quiet();
            if step != "first" {
                args.push("/TASKS=startup".into());
            }
            args.extend([
                format!("/DIR={}", app.display()).into(),
                format!("/LOG={}", output.join(format!("{step}.log")).display()).into(),
            ]);
            let report = data.join("setup-report.json");
            if report.is_file() {
                std::fs::remove_file(&report)?;
            }
            let installed = run(&installer, args, 600);
            if report.is_file() {
                std::fs::copy(&report, output.join(format!("{step}-typing.json")))?;
                if installed.is_err() {
                    eprintln!("{step} report: {}", std::fs::read_to_string(&report)?);
                }
            }
            installed?;
            let result = read_json(&report)?;
            ensure!(result["ok"] == true, "Typing setup failed: {result}");
            ensure!(
                result["health"]["profile_enabled"] == true
                    && result["health"]["schema"] == "quick_hk",
                "Setup did not verify typing: {result}"
            );
            let result_dir = PathBuf::from(
                result["user_directory"]
                    .as_str()
                    .context("Missing typing directory")?,
            );
            ensure!(
                result_dir.canonicalize()? == rime.canonicalize()?,
                "Installer deployed to wrong user profile"
            );
            ensure!(
                result["input_profile"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("0404:")),
                "Fresh setup did not register Traditional Chinese"
            );
            ensure!(
                result["keyboard_icon"]["ready"] == true
                    && result["keyboard_icon"]["glyph"] == "中",
                "Keyboard identifier setup failed"
            );
            let icons = super::common::icons::backups()?;
            if let Some(first) = &original_icons {
                ensure!(first == &icons, "Repair replaced first icon backups");
            } else {
                std::fs::write(
                    output.join("original-icons.json"),
                    serde_json::to_vec_pretty(&icons)?,
                )?;
                original_icons = Some(icons);
            }
            let engine = weasel::detect(&WindowsSystem)?.context("Weasel was not installed")?;
            ensure!(
                engine.version == "0.17.4.0",
                "Unexpected official Weasel version"
            );
            weasel::verify_installer(&app.join("prerequisites").join(weasel::INSTALLER_NAME))?;
            ensure!(
                rime.join("build/quick_hk.table.bin").is_file(),
                "Typing was not deployed automatically"
            );
            if step == "first" {
                ensure!(
                    !startup.exists(),
                    "First install unexpectedly enabled login startup"
                );
                verify_first_input(&app, &examples, &output, "clean-install")?;
                simulate_disabled_profile()?;
                let disabled = output.join("disabled.json");
                let status = super::common::status(
                    &app.join("YueKey.exe"),
                    &[
                        "--check-typing".into(),
                        "--setup-report".into(),
                        disabled.clone().into_os_string(),
                    ],
                    Duration::from_secs(60),
                )?;
                ensure!(
                    status.code() == Some(1) && read_json(&disabled)?["ok"] == false,
                    "Disabled profile was incorrectly reported as ready"
                );
                std::fs::remove_file(rime.join("build/quick_hk.schema.yaml"))?;
                let repair = output.join("auto-repair.json");
                let repaired = run(
                    &app.join("YueKey.exe"),
                    vec![
                        "--repair-typing".into(),
                        "--setup-report".into(),
                        repair.clone().into_os_string(),
                    ],
                    400,
                );
                let health = read_json(&repair)?;
                ensure!(
                    health["ok"] == true
                        && health["health"]["repairs"]
                            .as_array()
                            .is_some_and(|a| a.iter().any(|v| v == "deploy")),
                    "Automatic deployment repair failed: {health}"
                );
                ensure!(
                    health["health"]["repairs"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|v| v == "enable_profile")),
                    "Disabled profile was not repaired: {health}"
                );
                repaired?;
                verify_first_input(&app, &examples, &output, "recovered")?;
                // Only now seed the independent upgrade and exact-restore scenario.
                ensure!(
                    setup::uninstall(&rime)?.is_empty(),
                    "Unexpected edits on first install"
                );
                std::fs::write(rime.join("default.custom.yaml"), original)?;
                std::fs::create_dir_all(learned.parent().unwrap())?;
                std::fs::write(&learned, b"learning sentinel")?;
                continue;
            }
            let backup = PathBuf::from(
                read_json(&rime.join("yuekey-install.json"))?["backup"]
                    .as_str()
                    .context("Missing typing backup path")?,
            );
            ensure!(
                std::fs::read(backup.join("default.custom.yaml"))? == original,
                "Original preferences were not preserved"
            );
            ensure!(
                std::fs::read(&learned)? == b"learning sentinel",
                "Learning was changed"
            );
            ensure!(
                weasel::registry_text(&WindowsSystem, false, UNINSTALL_KEY, "DisplayVersion")?
                    .as_deref()
                    == Some(yuekey_core::VERSION),
                "Wrong installed version"
            );
            let location =
                weasel::registry_text(&WindowsSystem, false, UNINSTALL_KEY, "InstallLocation")?
                    .context("No installed application location")?;
            ensure!(
                Path::new(&location).canonicalize()? == app.canonicalize()?,
                "Wrong application location"
            );
            ensure!(
                app.join("YueKey.exe").is_file() && shortcut.is_file() && startup.is_file(),
                "Application or startup shortcut missing"
            );
            if step == "install" {
                std::fs::create_dir_all(data.join("dictation/models"))?;
                std::fs::write(data.join("dictation/models/keep.txt"), b"model sentinel")?;
                std::fs::write(app.join("user-notes.txt"), b"user notes")?;
                engine_hash = Some(yuekey_core::digest(&std::fs::read(
                    engine.root.join("WeaselServer.exe"),
                )?));
                first_backup = Some(backup);
            } else {
                ensure!(
                    Some(backup) == first_backup,
                    "Repair replaced original preference backup"
                );
                ensure!(
                    engine_hash.as_deref()
                        == Some(&yuekey_core::digest(&std::fs::read(
                            engine.root.join("WeaselServer.exe")
                        )?)),
                    "Repair replaced shared Weasel engine"
                );
                let log = std::fs::read(output.join("repair.log"))?;
                let text = if log.starts_with(&[0xff, 0xfe]) {
                    let units = log[2..]
                        .chunks_exact(2)
                        .map(|b| u16::from_le_bytes([b[0], b[1]]))
                        .collect::<Vec<_>>();
                    String::from_utf16_lossy(&units)
                } else {
                    String::from_utf8_lossy(&log).into_owned()
                };
                ensure!(
                    text.contains("Reusing existing Weasel installation"),
                    "Repair did not report reuse of existing engine"
                );
            }
        }
        let engine = weasel::detect(&WindowsSystem)?.context("Weasel disappeared")?;
        let smoke = examples.join("smoke_weasel.exe");
        let expected = machine(&smoke)?;
        let library = if let Some(dll) = find_dll(&engine.root, expected)? {
            dll
        } else {
            // WOW64 installs the x64 Weasel server. NSIS has two files named rime.dll.
            let installer = app.join("prerequisites").join(weasel::INSTALLER_NAME);
            weasel::verify_installer(&installer)?;
            let extracted = temporary.path().join("weasel-runtime");
            run(
                Path::new("7z.exe"),
                vec![
                    "x".into(),
                    installer.into_os_string(),
                    format!("-o{}", extracted.display()).into(),
                    "-aou".into(),
                    "-y".into(),
                ],
                120,
            )?;
            find_dll(&extracted, expected)?
                .context("No matching librime in the Weasel installer")?
        };
        run(
            &smoke,
            vec![
                library.into_os_string(),
                app.join("windows-data").into_os_string(),
            ],
            600,
        )?;
        run(
            &examples.join("smoke_keyboard_icon.exe"),
            vec![
                output.clone().into_os_string(),
                app.join("app-icons/yuekey-keyboard.ico").into_os_string(),
                app.clone().into_os_string(),
            ],
            180,
        )?;
        let report = output.join("installed-runtime.json");
        let mut args = vec!["--self-test".into(), report.clone().into_os_string()];
        if let Some(models) = models {
            args.extend(["--models".into(), models.into_os_string()]);
        }
        let runtime = run(&app.join("YueKey.exe"), args, 600);
        let result = read_json(&report)?;
        ensure!(result["ok"] == true, "Installed runtime failed: {result}");
        runtime?;
        let arch = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else if cfg!(target_arch = "x86_64") {
            "x64"
        } else {
            "x86"
        };
        ensure!(
            result["architecture"] == arch,
            "Installed runtime architecture mismatch"
        );
        // Exercise the installed app before varying the deployed candidate settings.
        run(
            &examples.join("smoke_weasel_ui.exe"),
            vec![output.clone().into_os_string()],
            600,
        )?;
        {
            let _mutex = native::Instance::acquire()?;
            let mut args = quiet();
            args.extend([
                format!("/DIR={}", app.display()).into(),
                format!("/LOG={}", output.join("running-app.log").display()).into(),
            ]);
            let status = super::common::status(&installer, &args, Duration::from_secs(60))?;
            ensure!(!status.success(), "Installer overwrote a running app");
        }
        let saved = temporary.path().join("saved-resources");
        std::fs::create_dir_all(saved.join("prerequisites"))?;
        for name in [weasel::ICON_INSTALLER, "keyboard-icon.json"] {
            std::fs::copy(
                app.join("prerequisites").join(name),
                saved.join("prerequisites").join(name),
            )?;
        }
        let mut args = quiet();
        args.push(format!("/LOG={}", output.join("uninstall.log").display()).into());
        run(&app.join("unins000.exe"), args, 180)?;
        ensure!(
            !app.join("YueKey.exe").exists()
                && !shortcut.exists()
                && !startup.exists()
                && !registered()?,
            "Application uninstall left executable, shortcut or registration"
        );
        ensure!(
            std::fs::read(app.join("user-notes.txt"))? == b"user notes",
            "Uninstall removed user notes"
        );
        ensure!(
            std::fs::read(data.join("dictation/models/keep.txt"))? == b"model sentinel",
            "Uninstall removed models"
        );
        ensure!(
            std::fs::read(&learned)? == b"learning sentinel",
            "Uninstall removed learning"
        );
        ensure!(
            weasel::detect(&WindowsSystem)? == Some(engine),
            "Uninstall removed shared Weasel"
        );
        ensure!(
            rime.join("yuekey-install.json").is_file(),
            "Uninstall removed typing profile unexpectedly"
        );
        ensure!(
            setup::uninstall(&rime)?.is_empty(),
            "Managed profile had unexpected edits"
        );
        ensure!(
            std::fs::read(rime.join("default.custom.yaml"))? == original,
            "Removing typing did not restore exact preferences"
        );
        super::common::icons::verify_restore(&output, original_icons.as_ref().unwrap(), &saved)?;
        let until = Instant::now() + Duration::from_secs(10);
        while app.join("unins000.exe").exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        std::fs::write(
            output.join("installer-result.json"),
            serde_json::to_vec_pretty(
                &serde_json::json!({"ok":true,"architecture":arch,"install":true,"first_input":true,"automatic_repair":true,"repair":true,"running_app_guard":true,"installed_runtime":true,"uninstall_preservation":true,"keyboard_restore":true,"weasel_runtime":true,"candidate_ui":true}),
            )?,
        )?;
        println!(
            "PASS setup, repair, running-app guard, actual Weasel/CPU runtime, icon restoration and uninstall preservation"
        );
        Ok(())
    }
}
fn main() -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        implementation::main()
    }
    #[cfg(not(windows))]
    {
        anyhow::bail!("Requires a clean disposable Windows Actions runner")
    }
}
