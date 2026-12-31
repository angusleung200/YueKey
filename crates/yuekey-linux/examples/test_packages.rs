mod common;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};
fn output(c: &mut Command) -> Result<Vec<u8>> {
    let o = c.output()?;
    ensure!(
        o.status.success(),
        "{:?} failed: {}",
        c.get_program(),
        String::from_utf8_lossy(&o.stderr)
    );
    Ok(o.stdout)
}
fn main() -> Result<()> {
    ensure!(
        Path::new("/.dockerenv").exists() && unsafe { libc::geteuid() } == 0,
        "Run as root only inside a disposable Docker container; see docs/compatibility.md"
    );
    let desktops = env::args().skip(1).any(|s| s == "--with-desktops");
    let root = common::root();
    let version = fs::read_to_string(root.join("VERSION"))?.trim().to_string();
    let architecture =
        String::from_utf8(output(Command::new("dpkg").arg("--print-architecture"))?)?
            .trim()
            .to_string();
    let package = root.join(format!("dist/yuekey_{version}-1_{architecture}.deb"));
    ensure!(
        package.is_file(),
        "Build the all-in-one DEB first: {}",
        package.display()
    );
    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .context("HOME missing")?;
    let profiles = [
        home.join(".config/ibus/rime"),
        home.join(".local/share/fcitx5/rime"),
    ];
    let original =
        b"# Existing user preference; retain on uninstall.\npatch:\n  menu/page_size: 7\n";
    for p in &profiles {
        ensure!(!p.exists(), "Use a fresh container for package tests");
        fs::create_dir_all(p)?;
        fs::write(p.join("default.custom.yaml"), original)?;
    }
    let legacy = [
        "quick-hk-predict",
        "quick-hk-core",
        "quick-hk-gnome",
        "quick-hk-kde",
        "quick-hk-dictation",
    ];
    if desktops {
        common::run(Command::new("apt-get").args(["-o", "Acquire::ForceIPv4=true", "update"]))?;
        let temp = tempfile::tempdir()?;
        let mut packages = Vec::new();
        for name in legacy {
            let stage = temp.path().join(name);
            fs::create_dir_all(stage.join("DEBIAN"))?;
            let dependency = if name == "quick-hk-predict" {
                ""
            } else {
                "Depends: quick-hk-predict (= 0.4.1-1)\n"
            };
            fs::write(
                stage.join("DEBIAN/control"),
                format!(
                    "Package: {name}\nVersion: 0.4.1-1\nArchitecture: {architecture}\nMaintainer: Test <test@example.invalid>\n{dependency}Description: upgrade fixture\n"
                ),
            )?;
            if name == "quick-hk-core" {
                let p = stage.join("usr/bin/quick-hk");
                fs::create_dir_all(p.parent().unwrap())?;
                fs::write(&p, b"#!/bin/sh\nexit 0\n")?;
                fs::set_permissions(p, fs::Permissions::from_mode(0o755))?;
            }
            let deb = stage.with_extension("deb");
            common::run(Command::new("dpkg-deb").arg("--build").arg(stage).arg(&deb))?;
            packages.push(deb);
        }
        common::run(Command::new("dpkg").arg("-i").args(&packages))?;
        common::run(
            Command::new("apt-get")
                .args(["install", "-y", "--no-install-recommends"])
                .arg(&package),
        )?;
        for name in legacy {
            let o = Command::new("dpkg-query")
                .args(["-W", "-f=${db:Status-Status}", name])
                .output()?;
            ensure!(
                o.stdout != b"installed",
                "Legacy package survived migration: {name}"
            );
        }
        ensure!(
            output(Command::new("dpkg-query").args(["-S", "/usr/bin/quick-hk"]))?
                .starts_with(b"yuekey:"),
            "Incorrect package ownership"
        );
    } else {
        common::run(
            Command::new("dpkg-deb")
                .arg("--extract")
                .arg(package)
                .arg("/"),
        )?;
    }
    for p in &profiles {
        ensure!(
            fs::read(p.join("default.custom.yaml"))? == original,
            "Package upgrade changed user settings"
        );
    }
    common::run(Command::new("/usr/lib/yuekey/speech/yuekey-speech").args([
        "--models",
        "/usr/share/yuekey/models",
        "--check",
    ]))?;
    common::run(Command::new("runuser").args([
        "-u",
        "nobody",
        "--",
        "quick-hk",
        "dictation",
        "setup",
    ]))?;
    let speech: Value = serde_json::from_slice(&output(Command::new("quick-hk").args([
        "dictation",
        "status",
        "--json",
    ]))?)?;
    ensure!(
        speech["ready"] == true && speech["bundled"] == true && speech["provider"] == "cpu",
        "Bundled speech readiness failed"
    );
    common::run(Command::new("quick-hk").args(["setup", "--frontend", "both"]))?;
    common::run(Command::new("quick-hk").args(["deploy", "--frontend", "both"]))?;
    let status: Value = serde_json::from_slice(&output(Command::new("quick-hk").args([
        "doctor",
        "--frontend",
        "both",
        "--json",
    ]))?)?;
    ensure!(
        status["ok"] == true
            && status["frontends"]
                .as_object()
                .context("No frontends")?
                .values()
                .all(|v| v["compiled"] == true),
        "Doctor check failed: {status}"
    );
    for p in &profiles {
        fs::write(
            p.join("user.yaml"),
            "var:\n  previously_selected_schema: quick_hk\n",
        )?;
    }
    let bin = env::current_exe()?
        .parent()
        .context("Example parent missing")?
        .to_path_buf();
    for frontend in ["ibus", "fcitx5"] {
        common::run(
            Command::new("dbus-run-session")
                .args(["--", "xvfb-run", "-a"])
                .arg(bin.join(format!("smoke_{frontend}")))
                .env("QUICK_HK_ISOLATED_BUS", "1"),
        )?;
    }
    common::run(Command::new("quick-hk").args(["uninstall", "--frontend", "both"]))?;
    for p in &profiles {
        ensure!(
            fs::read(p.join("default.custom.yaml"))? == original,
            "Uninstall changed original preferences"
        );
        ensure!(
            p.join("quick_hk.userdb").is_dir(),
            "Uninstall removed learning"
        );
        ensure!(
            p.join("user.yaml").is_file(),
            "Uninstall removed frontend user state"
        );
        ensure!(
            !p.join("quick_hk.schema.yaml").exists(),
            "Uninstall kept managed schema"
        );
    }
    println!(
        "PASS packages: installation, both profiles, repeated deployment, doctor, frontend input, uninstall preservation"
    );
    Ok(())
}
