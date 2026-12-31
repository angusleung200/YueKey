use crate::{TARGET, copy, licenses, release, run};
use anyhow::{Context, Result, ensure};
use std::{
    env,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    process::Command,
};
use walkdir::WalkDir;
use yuekey_core::VERSION;
use yuekey_speech::{digest, download, stage_runtime};
use yuekey_windows::weasel::{ICON_INSTALLER, INSTALLER_NAME, INSTALLER_SHA256, INSTALLER_URL};
use zip::{ZipWriter, write::SimpleFileOptions};

fn installer(script: &str, defines: &[(&str, &str)]) -> Result<()> {
    let dir = env::var_os("ProgramFiles(x86)")
        .or_else(|| env::var_os("ProgramFiles"))
        .context("Missing ProgramFiles")?;
    let compiler = PathBuf::from(dir).join("Inno Setup 6/ISCC.exe");
    let mut iscc = Command::new(if compiler.exists() {
        compiler
    } else {
        "ISCC.exe".into()
    });
    iscc.arg("/Qp")
        .arg(format!("/DRepoRoot={}", env::current_dir()?.display()));
    for (key, value) in defines {
        iscc.arg(format!("/D{key}={value}"));
    }
    run(iscc.arg(Path::new("desktop/windows").join(script)))
}

pub fn build(bin: &Path) -> Result<()> {
    let arch = match TARGET {
        "aarch64-pc-windows-msvc" => "arm64",
        "i686-pc-windows-msvc" => "x86",
        "x86_64-pc-windows-msvc" => "x64",
        _ => anyhow::bail!("Unsupported target {TARGET}"),
    };
    let prereq = Path::new("build/prerequisites");
    download(
        INSTALLER_URL,
        &prereq.join(INSTALLER_NAME),
        INSTALLER_SHA256,
    )?;
    let resource_hash = digest(Path::new("build/windows-data/YueKeyKeyboard.dll"))?;
    installer("keyboard-icon.iss", &[("ResourceSHA256", &resource_hash)])?;
    let icon_hash = digest(&prereq.join(ICON_INSTALLER))?;
    let bundle = Path::new("build/windows-dist/YueKey");
    if bundle.exists() {
        fs::remove_dir_all(bundle)?;
    }
    for name in ["YueKey.exe", "yuekey-speech.exe"] {
        copy(bin.join(name), bundle.join(name))?;
    }
    stage_runtime(TARGET, Path::new("build/runtime-cache"), bundle, |s| {
        println!("{s}")
    })?;
    for file in ["LICENSE", "THIRD_PARTY.md", "LICENSES", "README.md", "docs"] {
        copy(file, bundle.join(file))?;
    }
    licenses(&bundle.join("LICENSES/runtime"))?;
    copy("build/windows-data", bundle.join("windows-data"))?;
    fs::remove_file(bundle.join("windows-data/YueKey.res"))
        .context("Regenerate windows-data to include the executable icon resource")?;
    copy("desktop/icons", bundle.join("app-icons"))?;
    for name in [INSTALLER_NAME, ICON_INSTALLER] {
        copy(prereq.join(name), bundle.join("prerequisites").join(name))?;
    }
    fs::write(
        bundle.join("prerequisites/keyboard-icon.json"),
        serde_json::to_vec(
            &serde_json::json!({"resource_sha256":resource_hash,"installer_sha256":icon_hash}),
        )?,
    )?;
    release::audit(bundle)?;
    fs::create_dir_all("dist")?;
    let mut zip = ZipWriter::new(File::create(format!(
        "dist/YueKey-{VERSION}-windows-{arch}.zip"
    ))?);
    for entry in WalkDir::new(bundle).sort_by_file_name() {
        let e = entry?;
        if !e.file_type().is_file() {
            continue;
        }
        let file = e.path();
        let name = file
            .strip_prefix("build/windows-dist")?
            .to_string_lossy()
            .replace('\\', "/");
        zip.start_file(name, SimpleFileOptions::default())?;
        io::copy(&mut File::open(file)?, &mut zip)?;
    }
    zip.finish()?;
    installer(
        "yuekey.iss",
        &[
            ("AppVersion", VERSION),
            ("AppArch", arch),
            ("WeaselName", INSTALLER_NAME),
            ("WeaselSHA256", INSTALLER_SHA256),
            ("KeyboardName", ICON_INSTALLER),
            ("KeyboardSHA256", &icon_hash),
            ("KeyboardResourceSHA256", &resource_hash),
        ],
    )?;
    ensure!(
        Path::new(&format!("dist/YueKey-{VERSION}-windows-{arch}-setup.exe")).is_file(),
        "Missing installer"
    );
    Ok(())
}
