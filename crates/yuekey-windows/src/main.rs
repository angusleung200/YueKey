#![cfg_attr(windows, windows_subsystem = "windows")]
fn main() {
    #[cfg(windows)]
    {
        let code = match run() {
            Ok(code) => code,
            Err(error) => {
                yuekey_windows::native::error_dialog(&error.to_string());
                1
            }
        };
        std::process::exit(code);
    }
    #[cfg(not(windows))]
    {
        eprintln!("Use quick-hk on Ubuntu. This companion is for Windows.");
        std::process::exit(1);
    }
}
#[cfg(windows)]
fn run() -> anyhow::Result<i32> {
    use anyhow::{Context, bail};
    use std::path::PathBuf;
    use yuekey_windows::{app::Application, native, weasel};
    let mut self_test = None;
    let mut models = None;
    let mut background = false;
    let mut typing = None;
    let mut report = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--self-test") => {
                self_test = Some(PathBuf::from(
                    args.next().context("--self-test needs REPORT")?,
                ))
            }
            Some("--models") => {
                models = Some(PathBuf::from(args.next().context("--models needs PATH")?))
            }
            Some("--background") => background = true,
            Some(action @ ("--setup-typing" | "--check-typing" | "--repair-typing")) => {
                if typing.is_some() {
                    bail!("Choose one typing operation");
                }
                typing = Some(match action {
                    "--check-typing" => weasel::Mode::Check,
                    "--repair-typing" => weasel::Mode::Repair,
                    _ => weasel::Mode::Deploy,
                });
            }
            Some("--setup-report") => {
                report = Some(PathBuf::from(
                    args.next().context("--setup-report needs PATH")?,
                ))
            }
            Some("--version") => {
                println!("YueKey {}", yuekey_core::VERSION);
                return Ok(0);
            }
            Some("--help" | "-h") => {
                native::error_dialog(
                    "粵鍵 YueKey\n--background\n--setup-typing | --check-typing | --repair-typing [--setup-report REPORT]\n--self-test REPORT [--models PATH]",
                );
                return Ok(0);
            }
            _ => bail!("Unknown argument {}", arg.to_string_lossy()),
        }
    }
    native::dpi_awareness();
    if let Some(report) = self_test {
        return yuekey_windows::native::self_test::run(&report, models.as_deref());
    }
    let loaded = yuekey_core::Settings::load(&yuekey_core::settings_path());
    let (settings, error) = match loaded {
        Ok(settings) => (settings, None),
        Err(error) => (yuekey_core::Settings::default(), Some(error.to_string())),
    };
    if let Some(mode) = typing {
        let result = (|| -> anyhow::Result<_> {
            if let Some(error) = error {
                bail!("{error}");
            }
            let destination = native::rime_directory()?;
            if mode == weasel::Mode::Deploy {
                return weasel::configure_typing(
                    &native::WindowsSystem,
                    &native::resources()?,
                    &destination,
                    &settings,
                    false,
                );
            }
            let health = weasel::check_typing(&native::WindowsSystem, &destination, mode)?;
            Ok(serde_json::json!({"ok":true, "health":health}))
        })();
        let ok = result.is_ok();
        let value =
            result.unwrap_or_else(|e| serde_json::json!({"ok":false,"error":format!("{e:#}")}));
        let name = if mode == weasel::Mode::Deploy {
            "setup-report.json"
        } else {
            "typing-health.json"
        };
        let report = report.unwrap_or(native::data_directory()?.join(name));
        yuekey_core::atomic_write(&report, &serde_json::to_vec_pretty(&value)?)?;
        return Ok(if ok { 0 } else { 1 });
    }
    let _instance = native::Instance::acquire()?;
    yuekey_ui::run(
        Application::new(settings.clone())?,
        settings,
        error,
        background,
    )?;
    Ok(0)
}
