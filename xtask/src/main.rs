#[cfg(target_os = "linux")]
mod deb;
mod icons;
mod release;
use release::licenses;
#[cfg(windows)]
mod windows;
const TARGET: &str = env!("YUEKEY_TARGET");
#[cfg(target_os = "linux")]
mod data;
use anyhow::{Context, Result, bail, ensure};
use std::{fs, path::Path, process::Command};
use walkdir::WalkDir;

fn run(command: &mut Command) -> Result<()> {
    let exit = command
        .status()
        .with_context(|| format!("Running {command:?}"))?;
    ensure!(exit.success(), "{command:?} exited with {exit}");
    Ok(())
}
fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> Result<()> {
    let (from, to) = (from.as_ref(), to.as_ref());
    if from.is_file() {
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::copy(from, to).with_context(|| format!("Copying {}", from.display()))?;
    } else {
        for entry in WalkDir::new(from) {
            let entry = entry?;
            if entry.file_type().is_file() {
                copy(entry.path(), to.join(entry.path().strip_prefix(from)?))?;
            }
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    std::env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap())?;
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        #[cfg(target_os = "linux")]
        Some("fetch") => data::verify(true),
        #[cfg(target_os = "linux")]
        Some("data") => data::build(),
        #[cfg(target_os = "linux")]
        Some("check-data") => data::check(),
        #[cfg(target_os = "linux")]
        Some("windows-data") => data::windows_data(),
        #[cfg(target_os = "linux")]
        Some("speech") => speech(&bin_dir()?),
        #[cfg(target_os = "linux")]
        Some("deb") => {
            deb::build(&bin_dir()?)?;
            release::audit(Path::new("build/packages/yuekey"))
        }
        #[cfg(target_os = "linux")]
        Some("source") => release::source(),
        #[cfg(windows)]
        Some("windows") => windows::build(&bin_dir()?),
        Some("checksums") => release::checksums(Path::new(&args.next().unwrap_or("dist".into()))),
        Some("audit") => release::audit(Path::new(
            &args.next().context("Specify package directory")?,
        )),
        Some("export-icon") => {
            icons::export(Path::new(&args.next().unwrap_or("desktop/icons".into())))
        }
        Some("status-icons") => {
            let font = args
                .next()
                .unwrap_or("/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc".into());
            icons::status(
                Path::new(&args.next().unwrap_or("desktop/icons".into())),
                Path::new(&font),
            )
        }
        _ => bail!(
            "Expected fetch, data, check-data, windows-data, speech, deb, windows, audit, source, checksums, export-icon or status-icons"
        ),
    }
}
fn bin_dir() -> Result<std::path::PathBuf> {
    if let Some(dir) = std::env::var_os("YUEKEY_BIN_DIR") {
        return Ok(dir.into());
    }
    Ok(std::env::current_exe()?
        .parent()
        .context("Missing binary directory")?
        .to_owned())
}

#[cfg(target_os = "linux")]
fn speech(bin: &Path) -> Result<()> {
    use yuekey_speech::{model_hashes, prepare_models, prepare_sample, stage_runtime};
    let models = Path::new("build/speech-models");
    let sample = Path::new("build/public-yue-test.wav");
    prepare_models(models, |s| println!("{s}"))?;
    prepare_sample(sample)?;
    let dist = Path::new("build/linux-dist/yuekey-speech");
    if dist.exists() {
        fs::remove_dir_all(dist)?;
    }
    stage_runtime(TARGET, Path::new("build/runtime-cache"), dist, |s| {
        println!("{s}")
    })?;
    let exe = dist.join("yuekey-speech");
    copy(bin.join("yuekey-speech"), &exe)?;
    let invoke = |args: &[&str]| -> Result<serde_json::Value> {
        let output = Command::new(&exe)
            .arg("--models")
            .arg(models)
            .args(args)
            .env_remove("YUEKEY_RUNTIME_DIR")
            .output()?;
        ensure!(
            output.status.success(),
            "Worker failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let json: serde_json::Value = serde_json::from_slice(&output.stdout)?;
        ensure!(json["provider"] == "cpu", "Expected CPU recognition");
        Ok(json)
    };
    ensure!(
        invoke(&["--check"])?["ready"] == true,
        "Silence check failed"
    );
    ensure!(
        invoke(&["--wav", sample.to_str().unwrap()])?["text"]
            .as_str()
            .is_some_and(|t| t.contains("企鵝")),
        "Cantonese fixture failed"
    );
    fs::write(
        dist.join("models.json"),
        serde_json::to_vec_pretty(&model_hashes())?,
    )?;
    release::audit(dist)
}
