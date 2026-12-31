use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::TempDir;
use yuekey_core::Settings;
use yuekey_windows::{
    setup::{self, CUSTOM, FILES},
    state::*,
    weasel::{self, Installation, Mode, RegistryValue, ServerState, System},
};
fn payload(source: &Path) {
    for name in FILES.iter().copied().chain(["yuekey-predict/4f.tsv"]) {
        let path = source.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, name).unwrap();
    }
}
fn fixture() -> (TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("source");
    let target = tmp.path().join("user");
    fs::create_dir(&target).unwrap();
    payload(&source);
    (tmp, source, target)
}
#[test]
fn two_complete_short_control_taps_toggle_only_once() {
    let mut gesture = DoubleControl::new(0xA2);
    for (down, t, expected) in [
        (true, 1., false),
        (false, 1.1, false),
        (true, 1.2, false),
        (false, 1.3, true),
        (false, 1.35, false),
    ] {
        assert_eq!(gesture.feed(0xA2, down, t), expected);
    }
}
#[test]
fn chords_repeats_holds_and_slow_taps_do_not_toggle() {
    let cases = vec![
        vec![(0xA2, true, 0.), (65, true, 0.1), (0xA2, false, 0.2)],
        vec![
            (0xA2, true, 0.),
            (0xA2, true, 0.1),
            (0xA2, true, 0.2),
            (0xA2, false, 0.3),
        ],
        vec![(0xA2, true, 0.), (0xA2, false, 0.6)],
        vec![
            (0xA2, true, 0.),
            (0xA2, false, 0.1),
            (0xA2, true, 0.8),
            (0xA2, false, 0.9),
        ],
    ];
    for events in cases {
        let mut gesture = DoubleControl::new(0xA2);
        assert!(!events.into_iter().any(|(k, d, t)| gesture.feed(k, d, t)));
    }
    let mut right = DoubleControl::new(0xA3);
    assert!(
        ![(true, 1.), (false, 1.1), (true, 1.2), (false, 1.3)]
            .into_iter()
            .any(|(d, t)| right.feed(0xA2, d, t))
    );
    assert!(
        [(true, 2.), (false, 2.1), (true, 2.2), (false, 2.3)]
            .into_iter()
            .any(|(d, t)| right.feed(0xA3, d, t))
    );
}
fn target() -> Target {
    Target {
        window: 10,
        process: 20,
        runtime_id: vec![1, 2],
        activity: 5,
        anchor: Some(Rect {
            x: 10.,
            y: 20.,
            width: 0.,
            height: 10.,
        }),
    }
}
#[test]
fn result_requires_same_focus_process_activity_and_identifier_once() {
    let t = target();
    let mut request = Request::new("id".into(), t.clone());
    assert!(!request.consume("id", Some(&t)));
    request.state = RequestState::Finishing;
    assert!(!request.consume("old", Some(&t)));
    assert!(!request.consume("id", None));
    for bad in [
        Target {
            window: 11,
            ..t.clone()
        },
        Target {
            process: 21,
            ..t.clone()
        },
        Target {
            runtime_id: vec![1, 3],
            ..t.clone()
        },
        Target {
            activity: 6,
            ..t.clone()
        },
    ] {
        assert!(!request.consume("id", Some(&bad)));
    }
    let moved = Target {
        anchor: None,
        ..t.clone()
    };
    assert!(request.consume("id", Some(&moved)));
    assert!(!request.consume("id", Some(&t)));
}
#[test]
fn only_known_focused_enabled_non_password_editors_are_allowed() {
    assert!(editable(Some(50004), Some(false), Some(true), Some(true)));
    assert!(editable(Some(50030), Some(false), Some(true), Some(true)));
    for props in [
        (Some(50000), Some(false), Some(true), Some(true)),
        (None, Some(false), Some(true), Some(true)),
        (Some(50004), None, Some(true), Some(true)),
        (Some(50004), Some(true), Some(true), Some(true)),
        (Some(50004), Some(false), None, Some(true)),
        (Some(50004), Some(false), Some(true), None),
    ] {
        assert!(!editable(props.0, props.1, props.2, props.3));
    }
}
#[test]
fn old_accessibility_snapshot_fails_even_with_unchanged_identity() {
    let target = target();
    assert!(snapshot_valid(&target, Duration::from_millis(100), 5, 10));
    assert!(!snapshot_valid(&target, Duration::from_millis(406), 5, 10));
    assert!(!snapshot_valid(&target, Duration::ZERO, 6, 10));
    assert!(!snapshot_valid(&target, Duration::ZERO, 5, 11));
}
#[test]
fn badge_positions_follow_caret_on_negative_coordinate_monitors() {
    let area = Rect {
        x: -1920.,
        y: 0.,
        width: 1920.,
        height: 1080.,
    };
    assert_eq!(
        indicator_position(
            Rect {
                x: -1000.,
                y: 500.,
                width: 0.,
                height: 20.
            },
            area,
            64.,
            24.,
            6.
        ),
        (-1032, 526)
    );
    let (_, y) = indicator_position(
        Rect {
            x: -1000.,
            y: 1050.,
            width: 0.,
            height: 20.,
        },
        area,
        64.,
        24.,
        6.,
    );
    assert_eq!(y, 1020);
    assert!(
        !Rect {
            x: f64::NAN,
            y: 0.,
            width: 0.,
            height: 1.
        }
        .valid()
    );
}
#[test]
fn install_upgrade_restore_original_configuration_and_preserve_learning() {
    let (_tmp, source, target) = fixture();
    let original = b"# Before YueKey\npatch: {}\n";
    fs::write(target.join("default.custom.yaml"), original).unwrap();
    fs::write(target.join("quick_hk.userdb"), b"learned").unwrap();
    let backup = setup::install(&target, &source, &Settings::default()).unwrap();
    let settings = Settings {
        page_size: 5,
        theme: "dark".into(),
        switch_key: "Control_L".into(),
        ..Default::default()
    };
    assert_eq!(setup::install(&target, &source, &settings).unwrap(), backup);
    setup::apply_settings(&target, &settings).unwrap();
    let patch: serde_yaml_ng::Value =
        serde_yaml_ng::from_slice(&fs::read(target.join(CUSTOM)).unwrap()).unwrap();
    assert_eq!(patch["patch"]["menu/page_size"].as_u64(), Some(5));
    assert_eq!(
        patch["patch"]["quick_hk/dictation_key"].as_str(),
        Some("Control_R")
    );
    assert!(setup::uninstall(&target).unwrap().is_empty());
    assert_eq!(
        fs::read(target.join("default.custom.yaml")).unwrap(),
        original
    );
    assert_eq!(
        fs::read(target.join("quick_hk.userdb")).unwrap(),
        b"learned"
    );
    assert!(!target.join("quick_hk.schema.yaml").exists());
}
#[test]
fn original_backup_survives_upgrade_from_old_manifest() {
    let (_tmp, source, target) = fixture();
    fs::write(target.join("default.custom.yaml"), b"patch: {}\n").unwrap();
    let backup = setup::install(&target, &source, &Settings::default()).unwrap();
    let marker = target.join("yuekey-install.json");
    let mut record: serde_json::Value =
        serde_json::from_slice(&fs::read(&marker).unwrap()).unwrap();
    let old = [
        "quick_hk.schema.yaml",
        "quick_hk.dict.yaml",
        "lua/quick_hk.lua",
        "default.custom.yaml",
    ];
    record["files"].as_object_mut().unwrap().retain(|name, _| {
        if old.contains(&name.as_str()) {
            true
        } else {
            fs::remove_file(target.join(name)).unwrap();
            false
        }
    });
    fs::write(marker, serde_json::to_vec(&record).unwrap()).unwrap();
    assert_eq!(
        setup::install(&target, &source, &Settings::default()).unwrap(),
        backup
    );
    assert!(setup::uninstall(&target).unwrap().is_empty());
    assert_eq!(
        fs::read(target.join("default.custom.yaml")).unwrap(),
        b"patch: {}\n"
    );
}
#[test]
fn user_edits_block_reinstall_before_any_writes_and_survive_removal() {
    let (_tmp, source, target) = fixture();
    setup::install(&target, &source, &Settings::default()).unwrap();
    let marker = fs::read(target.join("yuekey-install.json")).unwrap();
    fs::write(target.join("lua/quick_hk.lua"), b"user edit").unwrap();
    assert!(
        setup::install(&target, &source, &Settings::default())
            .unwrap_err()
            .to_string()
            .contains("Preserving")
    );
    assert_eq!(
        fs::read(target.join("yuekey-install.json")).unwrap(),
        marker
    );
    assert_eq!(setup::uninstall(&target).unwrap(), ["lua/quick_hk.lua"]);
    assert_eq!(
        fs::read(target.join("lua/quick_hk.lua")).unwrap(),
        b"user edit"
    );
}
#[test]
fn duplicate_and_ambiguous_config_fail_before_copying_payload() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path();
    for original in [
        "patch:\n  menu/page_size: 5\n  menu/page_size: 7\n",
        "patch:\n  schema_list: []\n  schema_list/+: []\n",
        "patch:\n  schema_list/@0: {schema: other}\n",
        "patch:\n  schema_list: [invalid]\n",
    ] {
        fs::write(target.join("default.custom.yaml"), original).unwrap();
        assert!(setup::install(target, &target.join("missing"), &Settings::default()).is_err());
        assert_eq!(
            fs::read_to_string(target.join("default.custom.yaml")).unwrap(),
            original
        );
        assert_eq!(fs::read_dir(target).unwrap().count(), 1);
    }
}
#[test]
fn missing_restore_data_and_bad_manifest_do_not_partially_remove() {
    let (_tmp, source, target) = fixture();
    fs::write(target.join("default.custom.yaml"), b"patch: {}\n").unwrap();
    let backup = setup::install(&target, &source, &Settings::default()).unwrap();
    fs::remove_file(backup.join("default.custom.yaml")).unwrap();
    assert!(setup::uninstall(&target).is_err());
    for name in FILES {
        assert!(target.join(name).is_file());
    }
    let marker = target.join("yuekey-install.json");
    let mut record: serde_json::Value =
        serde_json::from_slice(&fs::read(&marker).unwrap()).unwrap();
    record["files"]["unmanaged"] = serde_json::json!({"existed":false,"installed":"invalid"});
    fs::write(&marker, serde_json::to_vec(&record).unwrap()).unwrap();
    assert!(setup::uninstall(&target).is_err());
    assert!(marker.is_file());
    for name in FILES {
        assert!(target.join(name).is_file());
    }
}
#[cfg(unix)]
#[test]
fn symlinked_payload_or_backup_paths_never_modify_external_files() {
    use std::os::unix::fs::symlink;
    let (tmp, source, target) = fixture();
    let external = tmp.path().join("external");
    fs::create_dir(&external).unwrap();
    fs::write(external.join("quick_hk.lua"), b"sentinel").unwrap();
    symlink(&external, target.join("lua")).unwrap();
    assert!(setup::install(&target, &source, &Settings::default()).is_err());
    assert_eq!(
        fs::read(external.join("quick_hk.lua")).unwrap(),
        b"sentinel"
    );
    assert!(!target.join("yuekey-install.json").exists());
}
#[test]
fn learning_reset_requires_exclusive_lock_and_preserves_exact_backup() {
    let tmp = tempfile::tempdir().unwrap();
    let database = tmp.path().join("quick_hk.userdb");
    fs::create_dir(&database).unwrap();
    fs::write(database.join("data.ldb"), b"learned words").unwrap();
    {
        let _lock = setup::LearningLock::acquire(&database).unwrap();
        assert!(setup::reset_learning(tmp.path()).is_err());
        assert_eq!(
            fs::read(database.join("data.ldb")).unwrap(),
            b"learned words"
        );
    }
    let backup = setup::reset_learning(tmp.path()).unwrap().unwrap();
    assert_eq!(fs::read(backup.join("data.ldb")).unwrap(), b"learned words");
    assert_eq!(fs::read_dir(database).unwrap().count(), 1);
}
#[test]
fn unexpected_learning_entries_leave_database_unchanged() {
    let tmp = tempfile::tempdir().unwrap();
    let database = tmp.path().join("quick_hk.userdb");
    fs::create_dir_all(database.join("unexpected")).unwrap();
    fs::write(database.join("data.ldb"), b"learned words").unwrap();
    assert!(setup::reset_learning(tmp.path()).is_err());
    assert_eq!(
        fs::read(database.join("data.ldb")).unwrap(),
        b"learned words"
    );
}
#[derive(Default)]
struct Fake {
    registry: BTreeMap<(bool, String, String, u32), RegistryValue>,
    calls: RefCell<Vec<String>>,
    compiled: Option<(PathBuf, String)>,
    enabled: Cell<Option<u16>>,
    refuse_enable: bool,
    probes: RefCell<VecDeque<ServerState>>,
}
impl Fake {
    fn text(&mut self, key: &str, name: &str, value: String) {
        self.registry.insert(
            (true, key.into(), name.into(), 0x200),
            RegistryValue::Text(value),
        );
    }
}
impl System for Fake {
    fn key_exists(&self, m: bool, k: &str, v: u32) -> anyhow::Result<bool> {
        Ok(self
            .registry
            .keys()
            .any(|(machine, key, _, view)| *machine == m && key == k && *view == v))
    }
    fn registry(&self, m: bool, k: &str, n: &str, v: u32) -> anyhow::Result<Option<RegistryValue>> {
        Ok(self.registry.get(&(m, k.into(), n.into(), v)).cloned())
    }
    fn elevate(&self, _: &Path, p: &str, c: &str) -> anyhow::Result<()> {
        self.calls.borrow_mut().push(format!("elevate {p} {c}"));
        Ok(())
    }
    fn deploy(&self, _: &Path) -> anyhow::Result<()> {
        self.calls.borrow_mut().push("deploy".into());
        if let Some((path, text)) = &self.compiled {
            assert!(!path.exists(), "Stale schema survived deployment");
            fs::write(path, text)?;
        }
        Ok(())
    }
    fn start_server(&self, _: &Path) -> anyhow::Result<()> {
        self.calls.borrow_mut().push("server".into());
        Ok(())
    }
    fn enable_profile(&self, p: &str) -> anyhow::Result<()> {
        self.calls.borrow_mut().push(p.into());
        Ok(())
    }
    fn profile_enabled(&self, language: u16) -> anyhow::Result<bool> {
        Ok(self.enabled.get() == Some(language))
    }
    fn enable_language_profile(&self, language: u16) -> anyhow::Result<()> {
        self.calls
            .borrow_mut()
            .push(format!("enable {language:04x}"));
        if !self.refuse_enable {
            self.enabled.set(Some(language));
        }
        Ok(())
    }
    fn probe(&self, _: &Path) -> anyhow::Result<ServerState> {
        Ok(self
            .probes
            .borrow_mut()
            .pop_front()
            .unwrap_or(ServerState::Stopped))
    }
    fn pause(&self, _: Duration) {}
}
fn engine(root: &Path) -> Installation {
    for name in [
        "WeaselServer.exe",
        "WeaselDeployer.exe",
        "WeaselSetup.exe",
        "rime.dll",
    ] {
        fs::write(root.join(name), b"fixture").unwrap();
    }
    Installation {
        root: root.into(),
        version: "0.17.4.0".into(),
    }
}
#[test]
fn existing_weasel_reused_without_elevating_and_broken_or_old_install_not_replaced() {
    let tmp = tempfile::tempdir().unwrap();
    let engine = engine(tmp.path());
    let mut system = Fake::default();
    system.text(
        weasel::WEASEL_KEY,
        "WeaselRoot",
        engine.root.to_string_lossy().into(),
    );
    system.text(
        weasel::UNINSTALL_KEY,
        "DisplayVersion",
        engine.version.clone(),
    );
    assert_eq!(
        weasel::ensure_engine(&system, &tmp.path().join("no-installer")).unwrap(),
        engine
    );
    assert!(system.calls.borrow().is_empty());
    for version in ["0.16.0", "0.17.3.9", "garbage", "0.17", "0.17.4.0.1"] {
        system.text(weasel::UNINSTALL_KEY, "DisplayVersion", version.into());
        assert!(weasel::ensure_engine(&system, tmp.path()).is_err());
    }
    system.text(weasel::UNINSTALL_KEY, "DisplayVersion", "0.17.4.0".into());
    fs::remove_file(tmp.path().join("rime.dll")).unwrap();
    assert!(
        weasel::ensure_engine(&system, tmp.path())
            .unwrap_err()
            .to_string()
            .contains("needs repair")
    );
    assert!(system.calls.borrow().is_empty());
}
#[test]
fn corrupt_bundled_installer_never_elevates() {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir(tmp.path().join("prerequisites")).unwrap();
    fs::write(
        tmp.path()
            .join("prerequisites")
            .join(weasel::INSTALLER_NAME),
        b"not an installer",
    )
    .unwrap();
    let system = Fake::default();
    assert!(
        weasel::ensure_engine(&system, tmp.path())
            .unwrap_err()
            .to_string()
            .contains("checksum mismatch")
    );
    assert!(system.calls.borrow().is_empty());
}
#[test]
fn deployed_schema_and_every_customization_must_match() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("build")).unwrap();
    for name in ["quick_hk.table.bin", "quick_hk.prism.bin"] {
        fs::write(root.join("build").join(name), b"compiled").unwrap();
    }
    fs::write(
        root.join(CUSTOM),
        b"patch: {menu/page_size: 5, switches/@0/reset: 1}",
    )
    .unwrap();
    let schema = root.join("build/quick_hk.schema.yaml");
    let engine = engine(root);
    fs::write(&schema, "stale").unwrap();
    let mut system = Fake {
        compiled: Some((schema.clone(), "menu: {page_size: 9}".into())),
        ..Default::default()
    };
    assert!(
        weasel::deploy(&system, &engine, root, true)
            .unwrap_err()
            .to_string()
            .contains("not applied")
    );
    system.compiled = Some((
        schema,
        "menu: {page_size: 5}\nswitches: [{reset: 1}]".into(),
    ));
    weasel::deploy(&system, &engine, root, true).unwrap();
    fs::remove_file(root.join("build/quick_hk.table.bin")).unwrap();
    assert!(
        weasel::verify_deployment(root)
            .unwrap_err()
            .to_string()
            .contains("incomplete")
    );
}
fn managed_profile() -> (TempDir, PathBuf, Fake) {
    let (tmp, source, target) = fixture();
    let engine = engine(tmp.path());
    let mut system = Fake::default();
    system.text(
        weasel::WEASEL_KEY,
        "WeaselRoot",
        engine.root.to_string_lossy().into_owned(),
    );
    system.text(weasel::UNINSTALL_KEY, "DisplayVersion", engine.version);
    setup::install(&target, &source, &Settings::default()).unwrap();
    let custom = target.join(CUSTOM);
    let patch = b"patch: {menu/page_size: 9}";
    fs::write(&custom, patch).unwrap();
    let marker = target.join(setup::MARKER);
    let mut record: serde_json::Value =
        serde_json::from_slice(&fs::read(&marker).unwrap()).unwrap();
    record["files"][CUSTOM]["installed"] = yuekey_core::digest(patch).into();
    fs::write(marker, serde_json::to_vec(&record).unwrap()).unwrap();
    let build = target.join("build");
    fs::create_dir(&build).unwrap();
    for file in ["quick_hk.table.bin", "quick_hk.prism.bin"] {
        fs::write(build.join(file), b"fixture").unwrap();
    }
    let path = build.join("quick_hk.schema.yaml");
    let config = "menu: {page_size: 9}".to_string();
    fs::write(&path, &config).unwrap();
    system.compiled = Some((path, config));
    let key = format!(
        r"SOFTWARE\Microsoft\CTF\TIP\{}\LanguageProfile\0x00000404\{}",
        weasel::TIP_CLSID,
        weasel::TIP_PROFILE
    );
    system.registry.insert(
        (true, key, "".into(), 0x100),
        RegistryValue::Text(String::new()),
    );
    (tmp, target, system)
}

#[test]
fn current_user_profile_enabling_checks_both_registry_views_and_preserves_default() {
    let (_tmp, target, system) = managed_profile();
    system.probes.borrow_mut().extend([
        ServerState::Stopped,
        ServerState::Starting,
        ServerState::Ready(42),
    ]);
    let status = weasel::check_typing(&system, &target, Mode::Repair).unwrap();
    assert!(status.input_profile.starts_with("0404:"));
    assert_eq!(status.server_pid, 42);
    assert_eq!(
        *system.calls.borrow(),
        [status.input_profile, "enable 0404".into(), "server".into()]
    );
    system.probes.borrow_mut().push_back(ServerState::Ready(42));
    assert!(
        weasel::check_typing(&system, &target, Mode::Repair)
            .unwrap()
            .repairs
            .is_empty()
    );
    assert_eq!(system.calls.borrow().len(), 3);
}

#[test]
fn no_false_ready_when_registration_succeeds_but_tsf_remains_disabled() {
    let (_tmp, target, mut system) = managed_profile();
    system.refuse_enable = true;
    assert!(weasel::check_typing(&system, &target, Mode::Check).is_err());
    assert!(system.calls.borrow().is_empty());
    assert!(
        weasel::check_typing(&system, &target, Mode::Repair)
            .unwrap_err()
            .to_string()
            .contains("disabled")
    );
    assert_eq!(system.calls.borrow().len(), 2);
}

#[test]
fn missing_schema_and_stale_live_session_each_trigger_one_redeploy() {
    for missing in [false, true] {
        let (_tmp, target, system) = managed_profile();
        system.enabled.set(Some(0x404));
        if missing {
            fs::remove_file(target.join("build/quick_hk.schema.yaml")).unwrap();
        } else {
            system
                .probes
                .borrow_mut()
                .push_back(ServerState::OtherSchema);
        }
        system.probes.borrow_mut().push_back(ServerState::Ready(9));
        assert_eq!(
            weasel::check_typing(&system, &target, Mode::Repair)
                .unwrap()
                .repairs,
            ["deploy"]
        );
        assert_eq!(*system.calls.borrow(), ["deploy"]);
    }
}

#[test]
fn no_mutations_on_unmanaged_or_changed_profile() {
    let (_tmp, target, system) = managed_profile();
    fs::write(target.join(CUSTOM), b"user preference").unwrap();
    assert!(weasel::check_typing(&system, &target, Mode::Repair).is_err());
    assert_eq!(fs::read(target.join(CUSTOM)).unwrap(), b"user preference");
    fs::remove_file(target.join(setup::MARKER)).unwrap();
    assert!(weasel::check_typing(&system, &target, Mode::Repair).is_err());
    assert!(system.calls.borrow().is_empty());
}

#[test]
fn absent_server_never_reports_ready_or_loops_starting_processes() {
    let (_tmp, target, system) = managed_profile();
    system.enabled.set(Some(0x404));
    assert!(weasel::check_typing(&system, &target, Mode::Check).is_err());
    assert!(system.calls.borrow().is_empty());
    assert!(weasel::check_typing(&system, &target, Mode::Repair).is_err());
    assert_eq!(*system.calls.borrow(), ["server"]);
}

#[test]
fn setup_can_restore_a_missing_unchanged_bundled_file() {
    let (_tmp, source, target) = fixture();
    let backup = setup::install(&target, &source, &Settings::default()).unwrap();
    fs::remove_file(target.join(FILES[0])).unwrap();
    assert_eq!(
        setup::install(&target, &source, &Settings::default()).unwrap(),
        backup
    );
    assert_eq!(
        fs::read(target.join(FILES[0])).unwrap(),
        fs::read(source.join(FILES[0])).unwrap()
    );
}

#[test]
fn keyboard_identifier_reuses_verified_registration_and_rejects_later_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let resource = tmp.path().join("keyboard.dll");
    fs::write(&resource, b"icon resource").unwrap();
    let checksum = yuekey_core::digest(b"icon resource");
    let mut system = Fake::default();
    system.text(
        weasel::ICON_KEY,
        "IconFile",
        resource.to_string_lossy().into(),
    );
    let key = weasel::profile_keys()[0].clone();
    system.text(&key, "", String::new());
    system.text(&key, "IconFile", resource.to_string_lossy().into());
    system.registry.insert(
        (true, key.clone(), "IconIndex".into(), 0x200),
        RegistryValue::Number(0),
    );
    let prerequisites = tmp.path().join("prerequisites");
    fs::create_dir(&prerequisites).unwrap();
    fs::write(
        prerequisites.join("keyboard-icon.json"),
        serde_json::to_vec(
            &serde_json::json!({"installer_sha256":"a".repeat(64),"resource_sha256":checksum}),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(weasel::icon_ready(&system, &checksum).unwrap());
    assert_eq!(
        weasel::ensure_icon(&system, tmp.path(), true).unwrap()["glyph"],
        "中"
    );
    assert!(system.calls.borrow().is_empty());
    system
        .registry
        .remove(&(true, key.clone(), "IconIndex".into(), 0x200));
    assert!(!weasel::icon_ready(&system, &checksum).unwrap());
    assert!(
        weasel::ensure_icon(&system, tmp.path(), false)
            .unwrap_err()
            .to_string()
            .contains("needs setup")
    );
    fs::write(
        prerequisites.join(weasel::ICON_INSTALLER),
        b"corrupted installer",
    )
    .unwrap();
    assert!(
        weasel::ensure_icon(&system, tmp.path(), true)
            .unwrap_err()
            .to_string()
            .contains("checksum mismatch")
    );
    assert!(system.calls.borrow().is_empty());
    fs::write(resource, b"later user customization").unwrap();
    assert!(!weasel::icon_ready(&system, &checksum).unwrap());
}
#[test]
fn malformed_icon_hash_metadata_cannot_trigger_elevation() {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir(tmp.path().join("prerequisites")).unwrap();
    for hash in ["", "../unsafe", &"A".repeat(64)] {
        fs::write(
            tmp.path().join("prerequisites/keyboard-icon.json"),
            serde_json::to_vec(
                &serde_json::json!({"installer_sha256":hash,"resource_sha256":"b".repeat(64)}),
            )
            .unwrap(),
        )
        .unwrap();
        let system = Fake::default();
        assert!(weasel::ensure_icon(&system, tmp.path(), true).is_err());
        assert!(system.calls.borrow().is_empty());
    }
}
#[test]
fn manifest_cannot_restore_files_from_outside_managed_backup() {
    let (tmp, source, target) = fixture();
    setup::install(&target, &source, &Settings::default()).unwrap();
    let marker = target.join("yuekey-install.json");
    let mut record: serde_json::Value =
        serde_json::from_slice(&fs::read(&marker).unwrap()).unwrap();
    record["backup"] = serde_json::json!(tmp.path());
    fs::write(&marker, serde_json::to_vec(&record).unwrap()).unwrap();
    let before = fs::read(target.join("quick_hk.schema.yaml")).unwrap();
    assert!(
        setup::uninstall(&target)
            .unwrap_err()
            .to_string()
            .contains("Invalid backup location")
    );
    assert_eq!(
        fs::read(target.join("quick_hk.schema.yaml")).unwrap(),
        before
    );
    assert!(marker.is_file());
}
