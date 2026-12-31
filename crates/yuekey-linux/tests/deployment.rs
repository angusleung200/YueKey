use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
};
use yuekey_core::Settings;
use yuekey_linux::deployment::{Deployment, REQUIRED_DATA, merge_classicui};
struct Fixture {
    temp: tempfile::TempDir,
    d: Deployment,
}
fn write(p: impl AsRef<Path>, raw: impl AsRef<[u8]>) {
    let p = p.as_ref();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, raw).unwrap();
}
impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let r = temp.path();
        let compiler = r.join("compile");
        write(&compiler,b"#!/bin/sh\nset -eu\nmkdir -p \"$2/build\"\ncp \"$2/quick_hk.schema.yaml\" \"$2/build/quick_hk.schema.yaml\"\nprintf compiled > \"$2/build/quick_hk.table.bin\"\n");
        fs::set_permissions(&compiler, fs::Permissions::from_mode(0o700)).unwrap();
        let d = Deployment {
            home: r.into(),
            config: r.join("config"),
            data: r.join("data"),
            state: r.join("state/quick-hk"),
            payload: r.join("payload"),
            desktop: r.join("desktop"),
            shared: r.join("shared"),
            deployer: Some(vec![compiler.to_str().unwrap().into()]),
            system_lib: r.join("lib"),
            proc: r.join("proc"),
        };
        for n in REQUIRED_DATA {
            write(d.payload.join(n), format!("payload for {n}\n"));
        }
        write(d.shared.join("default.yaml"), b"config_version: '1'\n");
        Self { temp, d }
    }
    fn dir(&self, n: &str) -> PathBuf {
        self.d.directory(n).unwrap()
    }
    fn deploy(&self, n: &str) {
        self.d.deploy(n, &Settings::default()).unwrap();
    }
    fn manifest(&self, n: &str) -> Value {
        serde_json::from_slice(&fs::read(self.d.state.join(format!("{n}.json"))).unwrap()).unwrap()
    }
}
#[test]
fn deploy_repeat_restore_original_and_preserve_learning() {
    let f = Fixture::new();
    let dir = f.dir("ibus");
    let default = dir.join("default.custom.yaml");
    let original = b"patch:\n  menu/page_size: 4\n";
    write(&default, original);
    let panel = dir.join("ibus_rime.custom.yaml");
    let old = b"patch:\n  style/color_scheme: azure\n";
    write(&panel, old);
    write(dir.join("quick_hk.userdb/CURRENT"), b"learning");
    write(dir.join("unrelated.schema.yaml"), b"unrelated");
    f.deploy("ibus");
    let backup = f.manifest("ibus")["files"][default.to_str().unwrap()]["backup"].clone();
    let s = Settings {
        theme: "dark".into(),
        learning: false,
        switch_key: "Shift_R".into(),
        ..Settings::default()
    };
    f.d.deploy("ibus", &s).unwrap();
    assert_eq!(
        backup,
        f.manifest("ibus")["files"][default.to_str().unwrap()]["backup"]
    );
    let custom = fs::read_to_string(dir.join("quick_hk.custom.yaml")).unwrap();
    assert!(custom.contains("commit_code"));
    assert!(custom.contains("false"));
    f.d.uninstall("ibus").unwrap();
    assert_eq!(fs::read(default).unwrap(), original);
    assert_eq!(fs::read(panel).unwrap(), old);
    assert_eq!(
        fs::read(dir.join("quick_hk.userdb/CURRENT")).unwrap(),
        b"learning"
    );
    assert!(dir.join("unrelated.schema.yaml").is_file());
    assert!(!dir.join("quick_hk.schema.yaml").exists());
    assert!(!f.d.state.join("ibus.json").exists());
}
#[test]
fn second_compiler_failure_prevents_all_live_writes() {
    let mut f = Fixture::new();
    let script = f.temp.path().join("compile2");
    write(&script,b"#!/bin/sh\ncase \"$2\" in */fcitx5) exit 1;; esac\nmkdir -p \"$2/build\"\ntouch \"$2/build/quick_hk.schema.yaml\" \"$2/build/quick_hk.table.bin\"\n");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    f.d.deployer = Some(vec![script.to_str().unwrap().into()]);
    assert!(
        f.d.deploy("both", &Settings::default())
            .unwrap_err()
            .to_string()
            .contains("compilation failed")
    );
    assert!(!f.dir("ibus").exists());
    assert!(!f.dir("fcitx5").exists());
    assert!(!f.d.state.join("ibus.json").exists());
}
#[test]
fn failed_compiler_leaves_config_untouched() {
    let mut f = Fixture::new();
    let path = f.dir("ibus").join("default.custom.yaml");
    write(&path, b"patch: {}\n");
    f.d.deployer = Some(vec!["/bin/false".into()]);
    assert!(f.d.deploy("ibus", &Settings::default()).is_err());
    assert_eq!(fs::read(path).unwrap(), b"patch: {}\n");
    assert_eq!(fs::read_dir(f.dir("ibus")).unwrap().count(), 1);
}
#[test]
fn managed_edits_block_deploy_and_survive_uninstall() {
    let f = Fixture::new();
    f.deploy("ibus");
    let path = f.dir("ibus").join("quick_hk.custom.yaml");
    let mut raw = fs::read(&path).unwrap();
    raw.extend(b"# user edit\n");
    write(&path, &raw);
    assert!(
        f.d.deploy(
            "ibus",
            &Settings {
                page_size: 5,
                ..Settings::default()
            }
        )
        .unwrap_err()
        .to_string()
        .contains("changed outside")
    );
    f.d.uninstall("ibus").unwrap();
    assert_eq!(fs::read(&path).unwrap(), raw);
    assert!(f.manifest("ibus")["files"][path.to_str().unwrap()].is_object());
}
#[test]
fn missing_second_backup_prevents_partial_uninstall() {
    let f = Fixture::new();
    let path = f.dir("fcitx5").join("default.custom.yaml");
    write(&path, b"patch: {}\n");
    f.deploy("both");
    let manifest = f.manifest("fcitx5");
    fs::remove_file(
        manifest["files"][path.to_str().unwrap()]["backup"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let mut before = BTreeMap::new();
    for n in ["ibus", "fcitx5"] {
        let marker = f.d.state.join(format!("{n}.json"));
        before.insert(marker.clone(), fs::read(marker).unwrap());
        for name in f.manifest(n)["files"].as_object().unwrap().keys() {
            before.insert(PathBuf::from(name), fs::read(name).unwrap());
        }
    }
    assert!(
        f.d.uninstall("both")
            .unwrap_err()
            .to_string()
            .contains("backup missing")
    );
    for (p, b) in before {
        assert_eq!(fs::read(p).unwrap(), b);
    }
}
#[test]
fn harmless_default_comment_keeps_old_hash_and_survives() {
    let f = Fixture::new();
    f.deploy("ibus");
    let p = f.dir("ibus").join("default.custom.yaml");
    let mut b = fs::read(&p).unwrap();
    b.extend(b"# later user change\n");
    write(&p, &b);
    f.d.deploy(
        "ibus",
        &Settings {
            page_size: 5,
            ..Settings::default()
        },
    )
    .unwrap();
    f.d.uninstall("ibus").unwrap();
    assert_eq!(fs::read(p).unwrap(), b);
}
#[test]
fn uninstall_preserves_replacement_symlink_and_continues() {
    let f = Fixture::new();
    f.deploy("ibus");
    let path = f.dir("ibus").join("quick_hk.custom.yaml");
    fs::remove_file(&path).unwrap();
    let target = f.temp.path().join("user.yaml");
    write(&target, b"user config");
    symlink(&target, &path).unwrap();
    f.d.uninstall("ibus").unwrap();
    assert!(path.is_symlink());
    assert_eq!(fs::read(target).unwrap(), b"user config");
    assert!(!f.dir("ibus").join("quick_hk.schema.yaml").exists());
}
#[test]
fn missing_payload_and_target_symlinks_fail_safely() {
    let f = Fixture::new();
    let p = f.d.payload.join("quick_hk.dict.yaml");
    fs::remove_file(&p).unwrap();
    assert!(
        f.d.deploy("ibus", &Settings::default())
            .unwrap_err()
            .to_string()
            .contains("Incomplete Rime data")
    );
    write(p, b"dict");
    let path = f.dir("ibus").join("default.custom.yaml");
    let target = f.temp.path().join("original.yaml");
    write(&target, b"patch: {}\n");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    symlink(&target, &path).unwrap();
    assert!(
        f.d.deploy("ibus", &Settings::default())
            .unwrap_err()
            .to_string()
            .contains("symlink")
    );
    assert_eq!(fs::read(target).unwrap(), b"patch: {}\n");
}
#[test]
fn assets_and_classicui_restore_without_touching_sections() {
    let f = Fixture::new();
    let launcher = f.d.desktop.join("gnome/ibus-setup-rime.desktop");
    write(&launcher, b"[Desktop Entry]\nExec=quick-hk configure\n");
    let installed = f.d.data.join("applications/ibus-setup-rime.desktop");
    write(&installed, b"old launcher");
    write(
        f.d.desktop
            .join("gnome/quick-hk@quick-hk.local/metadata.json"),
        b"{}",
    );
    let classic = f.d.config.join("fcitx5/conf/classicui.conf");
    let old = b"# Keep comments\nTheme=original\nOther=unchanged\n[Section]\nFont=special\n";
    write(&classic, old);
    f.d.deploy(
        "both",
        &Settings {
            theme: "dark".into(),
            font_size: 24,
            ..Settings::default()
        },
    )
    .unwrap();
    let text = fs::read_to_string(&classic).unwrap();
    assert!(text.contains("Theme=quick-hk-dark\n"));
    assert!(text.contains("Font=Noto Sans CJK HK 24\n"));
    assert!(text.contains("[Section]\nFont=special\n"));
    f.d.uninstall("both").unwrap();
    assert_eq!(fs::read(classic).unwrap(), old);
    assert_eq!(fs::read(installed).unwrap(), b"old launcher");
}
#[test]
fn classicui_rejects_duplicate_root_options_and_bad_utf8() {
    assert!(merge_classicui(Some(b"Theme=a\nTheme=b\n"), &Settings::default()).is_err());
    assert!(merge_classicui(Some(&[255]), &Settings::default()).is_err());
    let text =
        String::from_utf8(merge_classicui(Some(b"Other=yes"), &Settings::default()).unwrap())
            .unwrap();
    assert!(text.starts_with("Other=yes\nTheme="));
}
#[test]
fn shared_assets_survive_partial_uninstall_and_restore_last_owner() {
    let f = Fixture::new();
    let source = f.d.desktop.join("icons/hicolor/32x32/apps/quick-hk.png");
    write(&source, b"icon");
    let installed = f.d.data.join("icons/hicolor/32x32/apps/quick-hk.png");
    write(&installed, b"original");
    f.deploy("ibus");
    f.deploy("fcitx5");
    f.d.uninstall("ibus").unwrap();
    assert_eq!(fs::read(&installed).unwrap(), b"icon");
    f.d.uninstall("fcitx5").unwrap();
    assert_eq!(fs::read(installed).unwrap(), b"original");
}
#[test]
fn state_lock_prevents_parallel_operation() {
    let f = Fixture::new();
    let _lock = f.d.lock().unwrap();
    assert!(
        f.d.deploy("ibus", &Settings::default())
            .unwrap_err()
            .to_string()
            .contains("Another quick-hk")
    );
    assert!(f.d.uninstall("ibus").is_err());
}
#[test]
fn reset_learning_preserves_backup_and_refuses_live_frontend() {
    let f = Fixture::new();
    let database = f.dir("ibus").join("quick_hk.userdb");
    write(database.join("CURRENT"), b"learned data");
    write(f.d.proc.join("1234/cmdline"), b"/usr/bin/ibus-daemon\0");
    assert!(
        f.d.reset_learning("ibus")
            .unwrap_err()
            .to_string()
            .contains("Stop ibus")
    );
    fs::remove_dir_all(f.d.proc.join("1234")).unwrap();
    let m = f.d.reset_learning("ibus").unwrap();
    assert!(!database.exists());
    let destination = m[0]
        .split("saved at ")
        .nth(1)
        .unwrap()
        .trim_end_matches('.');
    assert_eq!(
        fs::read(Path::new(destination).join("CURRENT")).unwrap(),
        b"learned data"
    );
}
#[test]
fn configured_frontends_override_desktop_and_ibus_ignores_xdg() {
    let f = Fixture::new();
    assert_eq!(f.dir("ibus"), f.temp.path().join(".config/ibus/rime"));
    assert_eq!(f.dir("fcitx5"), f.temp.path().join("data/fcitx5/rime"));
    f.deploy("both");
    assert_eq!(f.d.resolve("auto").unwrap(), ["ibus", "fcitx5"]);
    assert!(f.d.resolve("unknown").is_err());
}
#[test]
fn live_compiled_files_can_change_without_blocking_redeploy() {
    let f = Fixture::new();
    f.deploy("ibus");
    write(
        f.dir("ibus").join("build/quick_hk.schema.yaml"),
        b"daemon rebuild",
    );
    f.d.deploy(
        "ibus",
        &Settings {
            page_size: 5,
            ..Settings::default()
        },
    )
    .unwrap();
}
#[test]
fn leveldb_lock_child() {
    use std::{io::Write, os::fd::AsRawFd};
    let Some(path) = std::env::var_os("YUEKEY_TEST_LEVELDB_LOCK") else {
        return;
    };
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    lock.l_type = libc::F_WRLCK as _;
    lock.l_whence = libc::SEEK_SET as _;
    assert_ne!(
        unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &lock) },
        -1
    );
    println!("locked");
    std::io::stdout().flush().unwrap();
    let mut byte = [0];
    std::io::Read::read_exact(&mut std::io::stdin(), &mut byte).unwrap();
}
#[test]
fn reset_learning_respects_foreign_leveldb_record_lock() {
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Command, Stdio},
    };
    let f = Fixture::new();
    let database = f.dir("ibus").join("quick_hk.userdb");
    write(database.join("CURRENT"), b"learned data");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "leveldb_lock_child", "--nocapture"])
        .env("YUEKEY_TEST_LEVELDB_LOCK", database.join("LOCK"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    loop {
        let mut line = String::new();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        if line.trim() == "locked" {
            break;
        }
    }
    let error = f.d.reset_learning("ibus").unwrap_err();
    assert!(error.to_string().contains("dictionary is locked"));
    assert!(database.exists());
    child.stdin.take().unwrap().write_all(b"x").unwrap();
    assert!(child.wait().unwrap().success());
}
