use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
fn run(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quick-hk"))
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_STATE_HOME", home.join("state"))
        .env("QUICK_HK_DATA_DIR", home.join("missing-payload"))
        .env("QUICK_HK_CONFIG", home.join("config/settings.toml"))
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn set_show_and_home_isolation() {
    let t = tempfile::tempdir().unwrap();
    let result = run(
        t.path(),
        &[
            "configure",
            "--set",
            "learning=false",
            "--set",
            "theme=dark",
            "--no-deploy",
        ],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let output = run(t.path(), &["configure", "--show"]);
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("theme = \"dark\""));
    assert!(text.contains("learning = false"));
    let isolated = t.path().join("isolated");
    let result = run(
        t.path(),
        &[
            "configure",
            "--home",
            isolated.to_str().unwrap(),
            "--set",
            "page_size=7",
            "--no-deploy",
        ],
    );
    assert!(result.status.success());
    assert!(isolated.join(".config/quick-hk/settings.toml").is_file());
}
#[test]
fn failed_deploy_does_not_save_preferences() {
    let t = tempfile::tempdir().unwrap();
    assert!(
        run(
            t.path(),
            &["configure", "--set", "theme=light", "--no-deploy"]
        )
        .status
        .success()
    );
    let config = t.path().join("config/settings.toml");
    let before = fs::read(&config).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_quick-hk"))
        .env("QUICK_HK_CONFIG", &config)
        .env("QUICK_HK_DATA_DIR", t.path().join("missing"))
        .args(["configure", "--set", "theme=dark"])
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(fs::read(config).unwrap(), before);
}
#[test]
fn invalid_assignment_does_not_write() {
    let t = tempfile::tempdir().unwrap();
    for assignment in [
        "predicton=true",
        "page_size=true",
        "theme=auto",
        "dictation_microphone=bad\nnode",
    ] {
        let result = run(t.path(), &["configure", "--set", assignment, "--no-deploy"]);
        assert_eq!(result.status.code(), Some(1));
        assert!(!t.path().join("config/settings.toml").exists());
    }
}
#[test]
fn required_command_options_and_version() {
    let t = tempfile::tempdir().unwrap();
    assert_eq!(
        run(t.path(), &["configure", "--no-deploy"]).status.code(),
        Some(2)
    );
    assert_eq!(run(t.path(), &[]).status.code(), Some(2));
    let result = run(t.path(), &["--version"]);
    assert!(result.status.success());
    assert_eq!(result.stdout, include_bytes!("../../../VERSION"));
}
#[test]
fn missing_config_show_is_read_only() {
    let t = tempfile::tempdir().unwrap();
    assert!(run(t.path(), &["configure", "--show"]).status.success());
    assert!(!t.path().join("config").exists());
}
#[test]
fn doctor_json_keeps_status_shape_and_returns_failure() {
    let t = tempfile::tempdir().unwrap();
    let result = run(t.path(), &["doctor", "--json", "--frontend", "both"]);
    assert_eq!(result.status.code(), Some(1));
    let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(value["ok"], false);
    assert!(value["checks"]["preferences"]["ok"] == true);
    assert!(value["frontends"]["ibus"].is_object());
    assert!(value["frontends"]["fcitx5"].is_object());
}
