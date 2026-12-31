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
    let mut setup = false;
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
            Some("--setup-typing") => setup = true,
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
                    "粵鍵 YueKey\n--background\n--setup-typing [--setup-report REPORT]\n--self-test REPORT [--models PATH]",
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
    if setup {
        let result = if let Some(error) = error {
            Err(anyhow::anyhow!(error))
        } else {
            weasel::configure_typing(
                &native::WindowsSystem,
                &native::resources()?,
                &native::rime_directory()?,
                &settings,
                false,
            )
        };
        let ok = result.is_ok();
        let value =
            result.unwrap_or_else(|e| serde_json::json!({"ok":false,"error":e.to_string()}));
        let report = report.unwrap_or(native::data_directory()?.join("setup-report.json"));
        if let Some(parent) = report.parent() {
            std::fs::create_dir_all(parent)?;
        }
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
