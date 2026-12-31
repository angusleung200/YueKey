use serde_yaml_ng::Value;
use std::{fs, path::Path};
use yuekey_core::*;

#[test]
fn settings_match_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested/settings.toml");
    let mut s = Settings::load(&path).unwrap();
    assert!(!path.exists());
    assert_eq!(s.text(), include_str!("fixtures/default.toml"));
    for item in [
        "horizontal=false",
        "learning=false",
        "prediction=false",
        "page_size=1",
        "font_size=36",
        "show_candidates=false",
        "ascii_punctuation=true",
        "theme=dark",
        "switch_key=Control_L",
        "dictation_enabled=true",
        "dictation_key=Control_L",
        "dictation_microphone=咪高峰",
        "dictation_punctuation=false",
    ] {
        s.set(item).unwrap();
    }
    assert_eq!(s.effective_dictation_key(), "Control_R");
    s.save(&path).unwrap();
    assert_eq!(s, Settings::load(&path).unwrap());
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let link = dir.path().join("link");
        symlink(&path, &link).unwrap();
        assert!(Settings::default().save(&link).is_err());
        assert_eq!(s, Settings::load(&path).unwrap());
    }
}

#[test]
fn invalid_assignments_leave_settings_untouched() {
    let mut s = Settings::default();
    for item in [
        "predicton=true",
        "font_size=9",
        "font_size=37",
        "page_size=0",
        "page_size=10",
        "page_size=true",
        "learning=\"true\"",
        "theme=auto",
        "switch_key=Alt_L",
        "dictation_microphone=",
        "dictation_key=Shift_L",
    ] {
        assert!(s.set(item).is_err(), "{item}");
        assert_eq!(s, Settings::default());
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    for bad in ["theme = [", "predicton = true", "page_size = 0"] {
        fs::write(&path, bad).unwrap();
        assert!(Settings::load(&path).is_err());
    }
}

#[test]
fn platform_patches_match_legacy() {
    let s = Settings {
        dictation_enabled: true,
        switch_key: "Control_L".into(),
        page_size: 7,
        theme: "dark".into(),
        horizontal: false,
        ..Settings::default()
    };
    for (front, expected) in [
        ("ibus", include_str!("fixtures/ibus.yaml")),
        ("fcitx5", include_str!("fixtures/fcitx5.yaml")),
        ("windows", include_str!("fixtures/windows.yaml")),
    ] {
        assert_eq!(
            serde_yaml_ng::from_slice::<Value>(&schema_custom(&s, front)).unwrap(),
            serde_yaml_ng::from_str::<Value>(expected).unwrap()
        );
    }
}

#[test]
fn reject_lossy_patches_and_keep_unrelated_keys() {
    let apply =
        |s: &str| configure_schema_list(Some(s.as_bytes()), Path::new("default.custom.yaml"));
    for raw in [
        "patch: {a: 5, a: 6}",
        "patch: {1: true}",
        "patch: {schema_list: [], schema_list/+: []}",
        "patch: {schema_list/@0: 1}",
        "patch: {schema_list: [x]}",
        "patch: []",
        "[x]",
        "patch: !foo hello",
    ] {
        assert!(apply(raw).is_err(), "{raw}");
    }
    let raw = "# mine\npatch: {schema_list: [{schema: quick_hk}]}";
    assert_eq!(apply(raw).unwrap(), raw.as_bytes());
    let new = apply("patch: {menu/page_size: 4, schema_list/+: [{schema: other}]}").unwrap();
    let v: Value = serde_yaml_ng::from_slice(&new).unwrap();
    assert_eq!(v["patch"]["menu/page_size"], 4);
    assert_eq!(v["patch"]["schema_list"][0]["schema"], "quick_hk");
    assert!(v["patch"].get("schema_list/+").is_none());
}
