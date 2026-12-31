use crate::{copy, licenses, run};
use anyhow::{Context, Result, ensure};
use flate2::{Compression, GzBuilder};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::Command,
};
use walkdir::WalkDir;

fn output(command: &mut Command) -> Result<String> {
    let output = command
        .output()
        .with_context(|| format!("Running {command:?}"))?;
    ensure!(
        output.status.success(),
        "{command:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}
fn gzip(source: &[u8], path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut out = GzBuilder::new()
        .mtime(0)
        .write(fs::File::create(path)?, Compression::best());
    out.write_all(source)?;
    out.finish()?;
    Ok(())
}
fn elf(path: &Path, machine: u16, required: bool) -> Result<bool> {
    let mut input = fs::File::open(path)?;
    let mut header = [0u8; 20];
    let count = input.read(&mut header)?;
    let is_elf = count >= 4 && &header[..4] == b"\x7fELF";
    ensure!(
        !required || is_elf,
        "Expected a native ELF executable: {}",
        path.display()
    );
    if is_elf {
        ensure!(
            count == 20
                && header[5] == 1
                && u16::from_le_bytes([header[18], header[19]]) == machine,
            "Wrong native architecture: {}",
            path.display()
        );
    }
    Ok(is_elf)
}
fn finish(path: &Path, architecture: &str, version: &str, machine: u16) -> Result<()> {
    for name in ["quick-hk", "quick-hk-deployer"] {
        gzip(
            &fs::read(format!("docs/man/{name}.1"))?,
            &path.join(format!("usr/share/man/man1/{name}.1.gz")),
        )?;
    }
    let mut files = Vec::new();
    let mut installed_size = 0u64;
    for entry in WalkDir::new(path) {
        let entry = entry?;
        let file = entry.path();
        if entry.file_type().is_dir() {
            fs::set_permissions(file, fs::Permissions::from_mode(0o755))?;
            continue;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = file.strip_prefix(path)?;
        let executable = relative.parent() == Some(Path::new("usr/bin"))
            || relative == Path::new("usr/lib/yuekey/speech/yuekey-speech");
        fs::set_permissions(
            file,
            fs::Permissions::from_mode(if executable { 0o755 } else { 0o644 }),
        )?;
        let name = file
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        ensure!(
            !name.ends_with(".py")
                && !name.ends_with(".pyc")
                && !name.ends_with(".pyo")
                && name != "python"
                && name != "python3",
            "Python file entered package: {}",
            file.display()
        );
        if (relative.starts_with("usr/bin") || relative.starts_with("usr/lib"))
            && elf(file, machine, executable || name.contains(".so"))?
        {
            run(Command::new("strip").arg("--strip-unneeded").arg(file))?;
        }
        if relative.starts_with("usr") {
            files.push(relative.to_owned());
            installed_size += fs::metadata(file)?.len().div_ceil(1024);
        }
    }
    files.sort();
    let mut sums = String::new();
    for relative in files {
        let hash = output(Command::new("md5sum").arg(path.join(&relative)))?;
        let hash = hash
            .split_whitespace()
            .next()
            .context("md5sum produced no hash")?;
        sums.push_str(&format!("{hash}  {}\n", relative.display()));
    }
    fs::write(path.join("DEBIAN/md5sums"), sums)?;
    let mut control = fs::OpenOptions::new()
        .append(true)
        .open(path.join("DEBIAN/control"))?;
    writeln!(control, "Installed-Size: {installed_size}")?;
    let destination = Path::new("dist").join(format!("yuekey_{version}_{architecture}.deb"));
    run(Command::new("dpkg-deb")
        .env("SOURCE_DATE_EPOCH", "1798675200")
        .args(["--root-owner-group", "--build"])
        .arg(path)
        .arg(destination))?;
    Ok(())
}

/// Assemble the native all-in-one Ubuntu package. Never installs or publishes.
pub fn build(bin_dir: &Path) -> Result<()> {
    let architecture = output(Command::new("dpkg").arg("--print-architecture"))?;
    ensure!(
        architecture == "amd64" || architecture == "arm64",
        "Ubuntu 26.04 packages require amd64 or arm64"
    );
    let machine = if architecture == "amd64" { 62 } else { 183 };
    let multiarch = output(Command::new("dpkg-architecture").arg("-qDEB_HOST_MULTIARCH"))?;
    let rime_version =
        output(Command::new("dpkg-query").args(["-W", "-f=${Version}", "librime1t64"]))?;
    let version = format!("{}-1", fs::read_to_string("VERSION")?.trim());
    let models = Path::new("build/speech-models");
    let speech = Path::new("build/linux-dist/yuekey-speech");
    ensure!(
        speech.join("yuekey-speech").is_file(),
        "Stage the native yuekey-speech runtime before packaging"
    );
    for (name, expected) in yuekey_speech::model_hashes() {
        let file = models.join(name);
        ensure!(
            file.is_file() && yuekey_speech::digest(&file)? == expected,
            "Missing or invalid speech model: {name}"
        );
    }
    ensure!(
        bin_dir.join("quick-hk").is_file(),
        "Build the Rust quick-hk executable first"
    );
    let target = Path::new("build/packages/yuekey");
    if target.exists() {
        fs::remove_dir_all(target)?;
    }
    fs::create_dir_all(target.join("DEBIAN"))?;
    fs::create_dir_all("dist")?;
    let depends = format!(
        "librime1t64 (= {rime_version}), libc6 (>= 2.43), libstdc++6 (>= 15), \
libgoogle-glog0v6t64, libmarisa1, libglib2.0-0t64, gir1.2-gtk-4.0, \
librime-plugin-lua, librime-data, fonts-noto-cjk, \
ibus-rime, gir1.2-ibus-1.0, gir1.2-atspi-2.0, fcitx5-rime, fcitx5, fcitx5-config-qt, \
fcitx5-frontend-gtk3, fcitx5-frontend-gtk4, fcitx5-frontend-qt6, \
libfcitx5core7 (>= 5.1.19), libfcitx5utils2 (>= 5.1.19), pipewire-bin, libnotify-bin, \
libfontconfig1, libxkbcommon0, libx11-6, libwayland-client0, libxcb1"
    );
    fs::write(
        target.join("DEBIAN/control"),
        format!(
            "Package: yuekey\nVersion: {version}\nArchitecture: {architecture}\nMaintainer: YueKey contributors <quick-hk@users.noreply.github.com>\nSection: utils\nPriority: optional\nDepends: {depends}\nConflicts: quick-hk-core, quick-hk-predict, quick-hk-dictation, quick-hk-gnome, quick-hk-kde\nReplaces: quick-hk-core, quick-hk-predict, quick-hk-dictation, quick-hk-gnome, quick-hk-kde\nHomepage: https://github.com/angusleung200/YueKey\nDescription: all-in-one Cantonese Quick input and CPU dictation\n Includes typing, settings and offline CPU Cantonese speech with models.\n"
        ),
    )?;
    let docs = target.join("usr/share/doc/yuekey");
    fs::create_dir_all(&docs)?;
    for name in ["LICENSE", "THIRD_PARTY.md", "README.md", "docs"] {
        copy(name, docs.join(name))?;
    }
    copy("LICENSES", docs.join("licenses"))?;
    copy("THIRD_PARTY.md", docs.join("copyright"))?;
    licenses(&docs.join("licenses"))?;
    gzip(format!("yuekey ({version}) resolute; urgency=medium\n\n  * Share the Slint settings UI and ship native CPU dictation without Python.\n\n -- YueKey contributors <quick-hk@users.noreply.github.com>  Thu, 31 Dec 2026 00:00:00 +0000\n").as_bytes(),&docs.join("changelog.Debian.gz"))?;
    copy(bin_dir.join("quick-hk"), target.join("usr/bin/quick-hk"))?;
    for name in [
        "quick_hk.schema.yaml",
        "quick_hk.dict.yaml",
        "quick_hk.predict.db",
        "coverage.json",
        "lua/quick_hk.lua",
    ] {
        copy(
            Path::new("build/data").join(name),
            target.join("usr/share/quick-hk/rime").join(name),
        )?;
    }
    copy(
        "desktop/quick-hk.desktop",
        target.join("usr/share/applications/quick-hk.desktop"),
    )?;
    fs::write(
        target.join("usr/share/applications/org.quick_hk.Settings.desktop"),
        format!(
            "{}NoDisplay=true\n",
            fs::read_to_string("desktop/quick-hk.desktop")?
        ),
    )?;
    copy(
        "desktop/icons/hicolor",
        target.join("usr/share/icons/hicolor"),
    )?;
    copy("data/sources.lock.json", docs.join("sources.lock.json"))?;
    for dataset in ["cangjie", "quick", "cantonese"] {
        for entry in fs::read_dir(Path::new("build/sources").join(dataset))? {
            let entry = entry?;
            if entry.file_name().to_string_lossy().starts_with("LICENSE") {
                copy(
                    entry.path(),
                    docs.join("licenses").join(dataset).join(entry.file_name()),
                )?;
            }
        }
    }
    copy(
        "build/libcangjie/usr/share/doc/libcangjie3-data/copyright",
        docs.join("licenses/libcangjie-copyright"),
    )?;
    copy(
        "vendor/librime-predict",
        docs.join("source/librime-predict"),
    )?;
    for (name, destination) in [
        ("quick-hk-deployer", "usr/bin/quick-hk-deployer".to_owned()),
        (
            "librime-quick-hk-predict.so",
            format!("usr/lib/{multiarch}/rime-plugins/librime-quick-hk-predict.so"),
        ),
        (
            "librime-quick-hk-dictation.so",
            format!("usr/lib/{multiarch}/rime-plugins/librime-quick-hk-dictation.so"),
        ),
        (
            "yuekey-dictation.so",
            format!("usr/lib/{multiarch}/fcitx5/yuekey-dictation.so"),
        ),
    ] {
        let file = target.join(destination);
        copy(Path::new("build/native").join(name), &file)?;
        elf(&file, machine, true)?;
    }
    for name in ["dictation", "gnome", "fcitx5", "icons"] {
        copy(
            Path::new("desktop").join(name),
            target.join("usr/share/quick-hk/desktop").join(name),
        )?;
    }
    copy(
        "desktop/fcitx5/yuekey-dictation.conf",
        target.join("usr/share/fcitx5/addon/yuekey-dictation.conf"),
    )?;
    copy(speech, target.join("usr/lib/yuekey/speech"))?;
    for name in yuekey_speech::model_hashes().keys() {
        copy(
            models.join(name),
            target.join("usr/share/yuekey/models").join(name),
        )?;
    }
    let lintian = target.join("usr/share/lintian/overrides");
    fs::create_dir_all(&lintian)?;
    fs::write(
        lintian.join("yuekey"),
        concat!(
            "# serde_yaml_ng uses the Rust port unsafe-libyaml, not a bundled C libyaml.\n",
            "# The crate version is pinned in Cargo.lock and listed in cargo-licenses.tsv.\n",
            "yuekey: embedded-library libyaml [usr/bin/quick-hk]\n"
        ),
    )?;
    finish(target, &architecture, &version, machine)?;
    let mut packages = fs::read_dir("dist")?
        .map(|e| e.map(|e| e.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    packages.sort();
    let mut sums = String::new();
    for package in packages {
        let name = package
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if name.contains(&format!("_{version}_")) && name.ends_with(".deb") {
            sums.push_str(&format!("{}  {name}\n", yuekey_speech::digest(&package)?));
        }
    }
    fs::write("dist/SHA256SUMS", sums)?;
    Ok(())
}
