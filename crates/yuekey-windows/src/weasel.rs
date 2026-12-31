//! The official Weasel prerequisite is reused; only verified installers elevate.
use crate::setup;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_yaml_ng::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use yuekey_core::{Settings, digest, parse_yaml};
pub const VERSION: &str = "0.17.4";
pub const INSTALLER_NAME: &str = "weasel-0.17.4.0-installer.exe";
pub const INSTALLER_URL: &str =
    "https://github.com/rime/weasel/releases/download/0.17.4/weasel-0.17.4.0-installer.exe";
pub const INSTALLER_SHA256: &str =
    "cf509534a8f5f8af9c98ed7cbb8f135439f145a8cbe7e50ede42bb5b5ab45c29";
pub const WEASEL_KEY: &str = r"Software\Rime\Weasel";
pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Weasel";
pub const TIP_CLSID: &str = "{A3F4CDED-B1E9-41EE-9CA6-7B4D0DE6CB0A}";
pub const TIP_PROFILE: &str = "{3D02CAB6-2B8E-4781-BA20-1C9267529467}";
pub const ICON_INSTALLER: &str = "yuekey-keyboard-icon-installer.exe";
pub const ICON_KEY: &str = r"Software\YueKey\KeyboardIcon";
pub const LANGUAGES: &[&str] = &["0404", "0804", "0c04", "1004", "1404"];
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Installation {
    pub root: PathBuf,
    pub version: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryValue {
    Text(String),
    Number(u32),
}
#[derive(Debug, PartialEq, Eq)]
pub enum ServerState {
    Stopped,
    Starting,
    OtherSchema,
    Ready(u32),
}

pub trait System {
    fn key_exists(&self, machine: bool, key: &str, view: u32) -> Result<bool>;
    fn registry(
        &self,
        machine: bool,
        key: &str,
        name: &str,
        view: u32,
    ) -> Result<Option<RegistryValue>>;
    fn elevate(&self, path: &Path, parameters: &str, component: &str) -> Result<()>;
    fn deploy(&self, root: &Path) -> Result<()>;
    fn start_server(&self, root: &Path) -> Result<()>;
    fn enable_profile(&self, profile: &str) -> Result<()>;
    fn profile_enabled(&self, language: u16) -> Result<bool>;
    fn enable_language_profile(&self, language: u16) -> Result<()>;
    fn probe(&self, root: &Path) -> Result<ServerState>;
    fn pause(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}
pub fn registry_text(
    system: &impl System,
    machine: bool,
    key: &str,
    name: &str,
) -> Result<Option<String>> {
    for view in [0x200, 0x100] {
        if let Some(RegistryValue::Text(value)) = system.registry(machine, key, name, view)? {
            return Ok(Some(value));
        }
    }
    Ok(None)
}
pub fn validate_installation(root: PathBuf, version: String) -> Result<Installation> {
    ensure!(
        root.is_absolute()
            && [
                "WeaselServer.exe",
                "WeaselDeployer.exe",
                "WeaselSetup.exe",
                "rime.dll"
            ]
            .iter()
            .all(|s| root.join(s).is_file()),
        "小狼毫安裝不完整，請先修復。\nThe existing Weasel installation needs repair."
    );
    let parts = version.split('.').collect::<Vec<_>>();
    let numeric = parts
        .iter()
        .map(|v| {
            if !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) {
                v.parse::<u32>().ok()
            } else {
                None
            }
        })
        .collect::<Option<Vec<_>>>();
    ensure!(
        (3..=4).contains(&parts.len())
            && numeric.is_some_and(|v| v.as_slice() >= [0, 17, 4].as_slice()),
        "Update your existing Weasel to 0.17.4 or newer, then retry. YueKey will not silently replace an older installation."
    );
    Ok(Installation { root, version })
}
pub fn detect(system: &impl System) -> Result<Option<Installation>> {
    let Some(root) = registry_text(system, true, WEASEL_KEY, "WeaselRoot")? else {
        return Ok(None);
    };
    Ok(Some(validate_installation(
        PathBuf::from(root),
        registry_text(system, true, UNINSTALL_KEY, "DisplayVersion")?.unwrap_or_default(),
    )?))
}
pub fn verify_installer(path: &Path) -> Result<()> {
    let bytes =
        fs::read(path).context("The bundled typing installer is missing. Reinstall YueKey.")?;
    ensure!(
        digest(&bytes) == INSTALLER_SHA256,
        "Weasel installer checksum mismatch. Download YueKey again."
    );
    Ok(())
}
pub fn ensure_engine(system: &impl System, resources: &Path) -> Result<Installation> {
    if let Some(engine) = detect(system)? {
        return Ok(engine);
    }
    let path = resources.join("prerequisites").join(INSTALLER_NAME);
    verify_installer(&path)?;
    system.elevate(&path, "/S /T", "Weasel")?;
    detect(system)?.context("Weasel installation did not complete. Try again.")
}
pub fn profile_keys() -> Vec<String> {
    LANGUAGES
        .iter()
        .map(|lang| {
            format!(
                r"Software\Microsoft\CTF\TIP\{TIP_CLSID}\LanguageProfile\0x0000{lang}\{TIP_PROFILE}"
            )
        })
        .collect()
}
#[derive(Deserialize)]
struct IconAssets {
    installer_sha256: String,
    resource_sha256: String,
}
fn icon_assets(resources: &Path) -> Result<IconAssets> {
    let assets: IconAssets = serde_json::from_slice(&fs::read(
        resources.join("prerequisites/keyboard-icon.json"),
    )?)?;
    for hash in [&assets.installer_sha256, &assets.resource_sha256] {
        ensure!(
            hash.len() == 64
                && hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "Invalid bundled keyboard icon metadata. Reinstall YueKey."
        );
    }
    Ok(assets)
}
pub fn icon_ready(system: &impl System, checksum: &str) -> Result<bool> {
    let Some(path) = registry_text(system, true, ICON_KEY, "IconFile")? else {
        return Ok(false);
    };
    if !fs::read(&path).is_ok_and(|bytes| digest(&bytes) == checksum) {
        return Ok(false);
    }
    let mut found = false;
    for view in [0x200, 0x100] {
        for key in profile_keys() {
            if system.key_exists(true, &key, view)? {
                found = true;
                let Some(value) = system.registry(true, &key, "IconFile", view)? else {
                    return Ok(false);
                };
                if !matches!(value,RegistryValue::Text(text) if text.to_lowercase()==path.to_lowercase())
                    || system.registry(true, &key, "IconIndex", view)?
                        != Some(RegistryValue::Number(0))
                {
                    return Ok(false);
                }
            }
        }
    }
    Ok(found)
}
pub fn ensure_icon(
    system: &impl System,
    resources: &Path,
    install_missing: bool,
) -> Result<serde_json::Value> {
    let assets = icon_assets(resources)?;
    if !icon_ready(system, &assets.resource_sha256)? {
        ensure!(
            install_missing,
            "The keyboard identifier needs setup. Run the YueKey installer again."
        );
        let path = resources.join("prerequisites").join(ICON_INSTALLER);
        ensure!(
            digest(&fs::read(&path)?) == assets.installer_sha256,
            "Keyboard icon installer checksum mismatch. Reinstall YueKey."
        );
        system.elevate(
            &path,
            "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-",
            "YueKey Keyboard Icon",
        )?;
        ensure!(
            icon_ready(system, &assets.resource_sha256)?,
            "Windows keyboard icon setup did not complete. Choose Set up typing to retry."
        );
    }
    Ok(
        serde_json::json!({"ready":true,"glyph":"中","scope":"machine","resource_sha256":assets.resource_sha256}),
    )
}
fn registered_profile(system: &impl System) -> Result<u16> {
    let mut first = None;
    for lang in LANGUAGES {
        let key = format!(
            r"SOFTWARE\Microsoft\CTF\TIP\{TIP_CLSID}\LanguageProfile\0x0000{lang}\{TIP_PROFILE}"
        );
        for view in [0x200, 0x100] {
            if system.key_exists(true, &key, view)? {
                let id = u16::from_str_radix(lang, 16)?;
                first.get_or_insert(id);
                if system.profile_enabled(id)? {
                    return Ok(id);
                }
                break;
            }
        }
    }
    first.context(
        "Windows 未註冊小狼毫，請用小狼毫安裝選項修復。 · Weasel is not registered with Windows.",
    )
}

fn profile_name(lang: u16) -> String {
    format!("{lang:04x}:{TIP_CLSID}{TIP_PROFILE}")
}

fn verify_enabled(system: &impl System, lang: u16) -> Result<()> {
    ensure!(
        system.profile_enabled(lang)?,
        "小狼毫未在目前帳戶啟用。請到「設定 → 時間與語言 → 語言與地區 → 語言選項」加入小狼毫。 · Weasel is disabled for this user. Add the keyboard in Windows language options."
    );
    Ok(())
}

fn enable_user(system: &impl System, lang: u16) -> Result<()> {
    let install = system.enable_profile(&profile_name(lang));
    if !system.profile_enabled(lang)? {
        system
            .enable_language_profile(lang)
            .context("無法啟用小狼毫 · Could not enable the Weasel profile for this user")?;
    }
    for _ in 0..10 {
        if system.profile_enabled(lang)? {
            return Ok(());
        }
        system.pause(Duration::from_millis(100));
    }
    install?;
    verify_enabled(system, lang)
}
fn contains(actual: &Value, expected: &Value) -> bool {
    match expected {
        Value::Mapping(map) => actual.as_mapping().is_some_and(|a| {
            map.iter()
                .all(|(k, v)| a.get(k).is_some_and(|x| contains(x, v)))
        }),
        _ => actual == expected,
    }
}
pub fn verify_deployment(destination: &Path) -> Result<()> {
    for name in [
        "quick_hk.schema.yaml",
        "quick_hk.table.bin",
        "quick_hk.prism.bin",
    ] {
        ensure!(
            fs::metadata(destination.join("build").join(name))
                .is_ok_and(|m| m.is_file() && m.len() > 0),
            "Typing deployment is incomplete ({name}). Choose Set up typing to retry."
        );
    }
    let compiled_path = destination.join("build/quick_hk.schema.yaml");
    let compiled = Value::Mapping(parse_yaml(&fs::read(&compiled_path)?, &compiled_path)?);
    let custom_path = destination.join(setup::CUSTOM);
    let custom = parse_yaml(&fs::read(&custom_path)?, &custom_path)?;
    let patches = custom
        .get(Value::String("patch".into()))
        .and_then(Value::as_mapping)
        .context("Invalid YueKey customizations")?;
    for (key, expected) in patches {
        let key = key.as_str().context("Invalid customization path")?;
        let mut actual = Some(&compiled);
        for part in key.split('/') {
            actual = actual.and_then(|v| {
                if let Some(index) = part.strip_prefix('@') {
                    index
                        .parse::<usize>()
                        .ok()
                        .and_then(|n| v.as_sequence()?.get(n))
                } else {
                    v.as_mapping()?.get(Value::String(part.into()))
                }
            });
        }
        ensure!(
            actual.is_some_and(|v| contains(v, expected)),
            "Weasel has not applied the new settings ({key}). Try Save changes again."
        );
    }
    Ok(())
}
pub fn deploy(
    system: &impl System,
    engine: &Installation,
    destination: &Path,
    require_yuekey: bool,
) -> Result<()> {
    if require_yuekey {
        let destination = setup::canonical(destination)?;
        let path = setup::safe_path(&destination, "build/quick_hk.schema.yaml")?;
        match fs::remove_file(path) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    system.deploy(&engine.root)?;
    if require_yuekey {
        verify_deployment(destination)?;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Check,
    Repair,
    Deploy,
}

#[derive(Debug, Serialize)]
pub struct TypingHealth {
    pub input_profile: String,
    pub profile_enabled: bool,
    pub server_pid: u32,
    pub schema: &'static str,
    pub repairs: Vec<&'static str>,
}

fn wait_for_server(
    system: &impl System,
    engine: &Installation,
    mode: Mode,
    repairs: &mut Vec<&'static str>,
) -> Result<ServerState> {
    let mut started = false;
    for attempt in 0..40 {
        let state = system.probe(&engine.root)?;
        match state {
            ServerState::Ready(_) | ServerState::OtherSchema => return Ok(state),
            ServerState::Stopped if !started && mode != Mode::Check => {
                system
                    .start_server(&engine.root)
                    .context("無法啟動小狼毫 · Could not start WeaselServer")?;
                started = true;
                repairs.push("start_server");
            }
            _ => {}
        }
        if mode == Mode::Check || attempt == 39 {
            break;
        }
        system.pause(Duration::from_millis(200));
    }
    bail!(
        "小狼毫服務未能回應，請待部署完成後再按「檢查並修復」。 · WeaselServer did not respond. Retry after deployment."
    )
}

/// Called once during setup, on launch for a managed profile, and after applying settings.
pub fn check_typing(system: &impl System, destination: &Path, mode: Mode) -> Result<TypingHealth> {
    let engine =
        detect(system)?.context("未安裝小狼毫，請在總覽設定速成。 · Weasel is not installed.")?;
    setup::verify_managed(destination)?;
    let mut repairs = Vec::new();
    let lang = registered_profile(system)?;
    if mode != Mode::Check && (mode == Mode::Deploy || !system.profile_enabled(lang)?) {
        enable_user(system, lang)?;
        repairs.push("enable_profile");
    }
    verify_enabled(system, lang)?;
    let mut rebuild = mode == Mode::Deploy;
    if !rebuild && let Err(error) = verify_deployment(destination) {
        if mode == Mode::Check {
            return Err(error);
        }
        rebuild = true;
    }
    // One retry covers an incomplete first build or a server still serving the old schema.
    for pass in 0..=1 {
        if rebuild {
            repairs.push("deploy");
            if let Err(error) = deploy(system, &engine, destination, true) {
                if pass == 0 && error.downcast_ref::<std::io::Error>().is_none() {
                    system.pause(Duration::from_millis(500));
                    continue;
                }
                return Err(error).context("速成字典部署失敗 · Quick deployment failed");
            }
        }
        let state = wait_for_server(system, &engine, mode, &mut repairs)?;
        if let ServerState::Ready(server_pid) = state {
            verify_enabled(system, lang)?;
            return Ok(TypingHealth {
                input_profile: profile_name(lang),
                profile_enabled: true,
                server_pid,
                schema: "quick_hk",
                repairs,
            });
        }
        if mode == Mode::Check {
            break;
        }
        rebuild = true;
    }
    bail!("小狼毫未載入港式速成，請在總覽重新設定。 · Weasel has not loaded quick_hk.")
}

pub fn configure_typing(
    system: &impl System,
    resources: &Path,
    destination: &Path,
    settings: &Settings,
    install_missing: bool,
) -> Result<serde_json::Value> {
    let engine = if install_missing {
        ensure_engine(system, resources)?
    } else {
        detect(system)?
            .context("The bundled Weasel prerequisite did not finish. Run YueKey setup again.")?
    };
    let icon = ensure_icon(system, resources, install_missing)?;
    fs::create_dir_all(destination)?;
    let destination = setup::canonical(destination)?;
    let backup = setup::install(&destination, &resources.join("windows-data"), settings)?;
    let health = check_typing(system, &destination, Mode::Deploy)?;
    Ok(
        serde_json::json!({"ok":true,"engine_version":engine.version,"engine_root":engine.root,
            "user_directory":destination,"backup":backup,"input_profile":health.input_profile,
            "keyboard_icon":icon,"health":health}),
    )
}
