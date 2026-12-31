use anyhow::{Context, Result, bail, ensure};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use serde_yaml_ng::{Mapping, Value as Yaml};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        io::AsRawFd,
    },
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use yuekey_core::{Settings, configure_schema_list, digest, parse_yaml, schema_custom};

pub const FRONTENDS: [&str; 2] = ["ibus", "fcitx5"];
pub const REQUIRED_DATA: [&str; 4] = [
    "quick_hk.schema.yaml",
    "quick_hk.dict.yaml",
    "quick_hk.predict.db",
    "lua/quick_hk.lua",
];
pub const EXTENSION_UUID: &str = "quick-hk@quick-hk.local";
pub const DICTATION_EXTENSION_UUID: &str = "quick-hk-dictation@quick-hk.local";
pub type Changes = BTreeMap<PathBuf, Vec<u8>>;
/// Explicit unlock also releases inherited fork descriptors before child exec.
pub struct StateLock(File);
impl Drop for StateLock {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.0);
    }
}
#[derive(Clone, Debug)]
pub struct Deployment {
    pub home: PathBuf,
    pub config: PathBuf,
    pub data: PathBuf,
    pub state: PathBuf,
    pub payload: PathBuf,
    pub desktop: PathBuf,
    pub shared: PathBuf,
    pub deployer: Option<Vec<String>>,
    pub system_lib: PathBuf,
    pub proc: PathBuf,
}
fn env_path(key: &str, fallback: PathBuf) -> PathBuf {
    env::var_os(key).map(PathBuf::from).unwrap_or(fallback)
}
pub fn expand_home(path: &Path) -> PathBuf {
    if let Ok(rest) = path.strip_prefix("~") {
        env_path("HOME", PathBuf::from("/")).join(rest)
    } else {
        path.into()
    }
}
impl Default for Deployment {
    fn default() -> Self {
        Self::from_env()
    }
}
impl Deployment {
    pub fn from_env() -> Self {
        let home = env_path("HOME", PathBuf::from("/"));
        let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let packaged = env::current_exe().is_ok_and(|p| {
            p.parent() == Some(Path::new("/usr/bin"))
                || p.parent() == Some(Path::new("/usr/local/bin"))
        });
        let fallback = |name: &str, installed: &str| {
            let p = checkout.join(name);
            if !packaged && p.is_dir() {
                p
            } else {
                PathBuf::from(installed)
            }
        };
        Self {
            config: env_path("XDG_CONFIG_HOME", home.join(".config")),
            data: env_path("XDG_DATA_HOME", home.join(".local/share")),
            state: env_path("XDG_STATE_HOME", home.join(".local/state")).join("quick-hk"),
            home,
            payload: expand_home(&env_path(
                "QUICK_HK_DATA_DIR",
                fallback("build/data", "/usr/share/quick-hk/rime"),
            )),
            desktop: expand_home(&env_path(
                "QUICK_HK_DESKTOP_DIR",
                fallback("desktop", "/usr/share/quick-hk/desktop"),
            )),
            shared: env_path(
                "QUICK_HK_RIME_SHARED_DIR",
                PathBuf::from("/usr/share/rime-data"),
            ),
            deployer: env::var("QUICK_HK_DEPLOYER")
                .ok()
                .map(|s| shell_words::split(&s).unwrap_or_default())
                .or_else(|| packaged.then(|| vec!["/usr/bin/quick-hk-deployer".into()])),
            system_lib: "/usr/lib".into(),
            proc: "/proc".into(),
        }
    }
    pub fn directory(&self, frontend: &str) -> Result<PathBuf> {
        match frontend {
            "ibus" => Ok(self.home.join(".config/ibus/rime")),
            "fcitx5" => Ok(self.data.join("fcitx5/rime")),
            _ => bail!("Unknown frontend: {frontend}"),
        }
    }
    pub fn resolve(&self, frontend: &str) -> Result<Vec<String>> {
        Ok(match frontend {
            "both" => FRONTENDS.iter().map(|s| s.to_string()).collect(),
            "ibus" | "fcitx5" => vec![frontend.into()],
            "auto" => {
                let configured: Vec<String> = FRONTENDS
                    .iter()
                    .filter(|n| self.state.join(format!("{n}.json")).exists())
                    .map(|n| n.to_string())
                    .collect();
                if configured.is_empty() {
                    let desktop = env::var("XDG_CURRENT_DESKTOP")
                        .unwrap_or_default()
                        .to_lowercase();
                    vec![
                        if desktop.contains("kde") || desktop.contains("plasma") {
                            "fcitx5"
                        } else {
                            "ibus"
                        }
                        .into(),
                    ]
                } else {
                    configured
                }
            }
            _ => bail!("Unknown frontend: {frontend}"),
        })
    }
    pub fn lock(&self) -> Result<StateLock> {
        fs::create_dir_all(&self.state)?;
        fs::set_permissions(&self.state, fs::Permissions::from_mode(0o700))?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.state.join("lock"))?;
        file.try_lock_exclusive()
            .context("Another quick-hk operation is running")?;
        Ok(StateLock(file))
    }
    fn manifest(&self, frontend: &str) -> Result<Manifest> {
        let path = self.state.join(format!("{frontend}.json"));
        match read(&path)? {
            None => Ok(Manifest {
                version: 1,
                frontend: frontend.into(),
                files: BTreeMap::new(),
            }),
            Some(raw) => {
                let m: Manifest = serde_json::from_slice(&raw)
                    .with_context(|| format!("Invalid deployment manifest {}", path.display()))?;
                ensure!(
                    m.version == 1 && m.frontend == frontend,
                    "Invalid deployment manifest {}: unsupported manifest",
                    path.display()
                );
                Ok(m)
            }
        }
    }
    fn deployer_command(&self) -> Result<Vec<String>> {
        if let Some(c) = &self.deployer {
            ensure!(!c.is_empty(), "QUICK_HK_DEPLOYER must not be empty");
            return Ok(c.clone());
        }
        for n in ["quick-hk-deployer", "rime_deployer"] {
            if let Some(path) = which(n) {
                return Ok(vec![path.to_string_lossy().into_owned()]);
            }
        }
        bail!("Rime deployer missing. Install yuekey (or librime-bin).")
    }
    fn compile(&self, stage: &Path) -> Result<()> {
        ensure!(
            self.shared.join("default.yaml").is_file(),
            "Shared Rime data missing: {}/default.yaml (install rime-data)",
            self.shared.display()
        );
        let args = self.deployer_command()?;
        let result = crate::process::output(
            Command::new(&args[0])
                .args(&args[1..])
                .arg("--build")
                .arg(stage)
                .arg(&self.shared)
                .arg(stage.join("build")),
            Duration::from_secs(300),
        )
        .context("Rime compilation could not finish")?;
        if !result.status.success() {
            let details = format!(
                "{}\n{}",
                String::from_utf8_lossy(&result.stderr),
                String::from_utf8_lossy(&result.stdout)
            );
            let tail = details
                .chars()
                .rev()
                .take(6000)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>();
            bail!(
                "Rime compilation failed; live files were not changed.\n{}",
                tail.trim()
            );
        }
        for name in ["quick_hk.schema.yaml", "quick_hk.table.bin"] {
            ensure!(
                stage.join("build").join(name).is_file(),
                "Rime compilation did not produce build/{name}; live files were not changed"
            );
        }
        Ok(())
    }
    fn managed_assets(&self, frontend: &str, s: &Settings) -> Result<Changes> {
        let mut changes = Changes::new();
        collect_tree(
            &self.desktop.join("icons/hicolor"),
            &self.data.join("icons/hicolor"),
            &mut changes,
            Some("png"),
        )?;
        let directory = self.directory(frontend)?;
        if frontend == "ibus" {
            let launcher = self.desktop.join("gnome/ibus-setup-rime.desktop");
            if launcher.is_file() {
                changes.insert(
                    self.data.join("applications/ibus-setup-rime.desktop"),
                    fs::read(launcher)?,
                );
            }
            collect_tree(
                &self.desktop.join("gnome").join(EXTENSION_UUID),
                &self
                    .data
                    .join("gnome-shell/extensions")
                    .join(EXTENSION_UUID),
                &mut changes,
                None,
            )?;
            changes.insert(self.config.join("quick-hk/presentation.json"),json_bytes(&json!({"theme":s.theme,"font_size":s.font_size,"dictation_enabled":s.dictation_enabled}))?);
            let path = directory.join("ibus_rime.custom.yaml");
            let mut doc = parse_yaml(read(&path)?.as_deref().unwrap_or(b""), &path)?;
            let patch = doc
                .entry(Yaml::String("patch".into()))
                .or_insert(Yaml::Mapping(Mapping::new()))
                .as_mapping_mut()
                .context("ibus_rime.custom.yaml: patch must be a mapping")?;
            patch.insert("style/horizontal".into(), Yaml::Bool(s.horizontal));
            patch.insert("style/preedit_style".into(), "composition".into());
            patch.insert("style/inline_preedit".into(), Yaml::Bool(false));
            changes.insert(path, serde_yaml_ng::to_string(&doc)?.into_bytes());
        } else {
            for theme in ["light", "dark"] {
                let name = format!("quick-hk-{theme}");
                collect_tree(
                    &self.desktop.join("fcitx5").join(&name),
                    &self.data.join("fcitx5/themes").join(&name),
                    &mut changes,
                    None,
                )?;
            }
            let path = self.config.join("fcitx5/conf/classicui.conf");
            changes.insert(path.clone(), merge_classicui(read(&path)?.as_deref(), s)?);
        }
        let speech = self.desktop.join("dictation");
        if speech.is_dir() {
            if frontend == "ibus" {
                collect_tree(
                    &speech.join(DICTATION_EXTENSION_UUID),
                    &self
                        .data
                        .join("gnome-shell/extensions")
                        .join(DICTATION_EXTENSION_UUID),
                    &mut changes,
                    None,
                )?;
            }
            changes.insert(
                self.data
                    .join("dbus-1/services/org.quick_hk.Dictation.service"),
                fs::read(speech.join("org.quick_hk.Dictation.service"))?,
            );
            let mut auto = fs::read_to_string(speech.join("quick-hk-dictation.desktop"))?;
            auto.push_str(&format!(
                "Hidden={}\nX-GNOME-Autostart-enabled={}\n",
                !s.dictation_enabled, s.dictation_enabled
            ));
            changes.insert(
                self.config.join("autostart/quick-hk-dictation.desktop"),
                auto.into_bytes(),
            );
        }
        Ok(changes)
    }
    pub fn deploy(&self, frontend: &str, s: &Settings) -> Result<Vec<String>> {
        s.validate()?;
        let missing: Vec<_> = REQUIRED_DATA
            .iter()
            .filter(|n| !self.payload.join(n).is_file())
            .copied()
            .collect();
        ensure!(
            missing.is_empty(),
            "Incomplete Rime data in {}: {}. Build or install yuekey first.",
            self.payload.display(),
            missing.join(", ")
        );
        let targets = self.resolve(frontend)?;
        if s.dictation_enabled {
            ensure!(
                crate::dictation_setup::status(false)?["ready"] == true,
                "Run quick-hk dictation setup before enabling dictation."
            );
            for target in &targets {
                let plugin = if target == "ibus" {
                    "rime-plugins/librime-quick-hk-dictation.so"
                } else {
                    "fcitx5/yuekey-dictation.so"
                };
                ensure!(
                    !self.plugin_locations(plugin).is_empty(),
                    "Install yuekey before enabling dictation."
                );
            }
        }
        let _lock = self.lock()?;
        let temporary = tempfile::Builder::new()
            .prefix("quick-hk-deploy-")
            .tempdir()?;
        let mut plans = BTreeMap::new();
        for name in &targets {
            let directory = self.directory(name)?;
            let stage = temporary.path().join(name);
            fs::create_dir(&stage)?;
            copy_config(&directory, &stage)?;
            let mut changes = Changes::new();
            for item in REQUIRED_DATA {
                changes.insert(directory.join(item), fs::read(self.payload.join(item))?);
            }
            changes.insert(
                directory.join("quick_hk.custom.yaml"),
                schema_custom(s, name),
            );
            let path = directory.join("default.custom.yaml");
            changes.insert(
                path.clone(),
                configure_schema_list(read(&path)?.as_deref(), &path)?,
            );
            changes.extend(self.managed_assets(name, s)?);
            for (path, contents) in &changes {
                if let Ok(relative) = path.strip_prefix(&directory) {
                    let target = stage.join(relative);
                    fs::create_dir_all(target.parent().unwrap())?;
                    fs::write(target, contents)?;
                }
            }
            self.compile(&stage)?;
            for entry in fs::read_dir(stage.join("build"))? {
                let entry = entry?;
                let n = entry.file_name();
                let name = n.to_string_lossy();
                if entry.path().is_file()
                    && (name.starts_with("quick_hk")
                        || name == "default.yaml"
                        || name == "ibus_rime.yaml")
                {
                    changes.insert(directory.join("build").join(n), fs::read(entry.path())?);
                }
            }
            plans.insert(name.clone(), changes);
        }
        self.commit(&plans)?;
        let mut messages = targets
            .iter()
            .map(|n| {
                Ok(format!(
                    "Deployed 港式速成 for {n}: {}",
                    self.directory(n)?.display()
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        messages.extend(activation_instructions(&targets, Some(s)));
        Ok(messages)
    }
    pub fn commit(&self, plans: &BTreeMap<String, Changes>) -> Result<()> {
        self.commit_with(plans, &mut atomic_write)
    }
    fn commit_with(
        &self,
        plans: &BTreeMap<String, Changes>,
        write: &mut impl FnMut(&Path, &[u8], u32) -> Result<()>,
    ) -> Result<()> {
        let mut manifests = BTreeMap::new();
        for name in FRONTENDS {
            manifests.insert(name.to_string(), self.manifest(name)?);
        }
        let backup_dir = self.state.join("backups").join(unique());
        let mut changes = Changes::new();
        let mut previous = BTreeMap::<PathBuf, (Option<Vec<u8>>, u32)>::new();
        for (frontend, plan) in plans {
            ensure!(
                FRONTENDS.contains(&frontend.as_str()),
                "Unknown frontend: {frontend}"
            );
            for (path, contents) in plan {
                let current = read(path)?;
                let mode = if current.is_some() {
                    fs::metadata(path)?.mode() & 0o777
                } else {
                    0o600
                };
                let mut record = manifests[frontend]
                    .files
                    .get(path)
                    .cloned()
                    .or_else(|| manifests.values().find_map(|m| m.files.get(path).cloned()));
                if let Some(existing) = changes.get(path) {
                    ensure!(
                        existing == contents,
                        "Conflicting shared frontend settings: {}",
                        path.display()
                    );
                    if let Some(r) = record {
                        manifests
                            .get_mut(frontend)
                            .unwrap()
                            .files
                            .insert(path.clone(), r);
                    }
                    continue;
                }
                let generated =
                    path.parent() == Some(self.directory(frontend)?.join("build").as_path());
                if let Some(r) = &record
                    && !generated
                    && current.as_ref() != Some(contents)
                    && current.as_ref().map(|b| digest(b)) != r.last_hash
                {
                    bail!(
                        "Managed file changed outside quick-hk: {}. Keep your edits, or restore the previous deployed version before retrying.",
                        path.display()
                    );
                }
                if record.is_none() {
                    let backup = if let Some(bytes) = &current {
                        let p = backup_dir.join(format!(
                            "{:04}-{}",
                            changes.len(),
                            path.file_name().unwrap().to_string_lossy()
                        ));
                        atomic_write(&p, bytes, mode)?;
                        Some(p)
                    } else {
                        None
                    };
                    record = Some(Record {
                        backup,
                        mode,
                        last_hash: None,
                    });
                }
                let mut record = record.unwrap();
                if current.as_ref() != Some(contents) || record.last_hash.is_none() {
                    record.last_hash = Some(digest(contents));
                }
                manifests
                    .get_mut(frontend)
                    .unwrap()
                    .files
                    .insert(path.clone(), record.clone());
                for m in manifests.values_mut() {
                    if m.files.contains_key(path) {
                        m.files.insert(path.clone(), record.clone());
                    }
                }
                previous.insert(path.clone(), (current, mode));
                changes.insert(path.clone(), contents.clone());
            }
        }
        // Manifests are written after payloads. A failed payload never advertises success.
        let mut ordered: Vec<_> = changes.into_iter().collect();
        for (name, m) in &manifests {
            if !plans.contains_key(name) && *m == self.manifest(name)? {
                continue;
            }
            let p = self.state.join(format!("{name}.json"));
            previous.insert(p.clone(), (read(&p)?, 0o600));
            ordered.push((p, json_bytes(m)?));
        }
        let mut written: Vec<PathBuf> = Vec::new();
        for (path, contents) in ordered {
            if previous[&path].0.as_ref() == Some(&contents) {
                continue;
            }
            if let Err(error) = write(&path, &contents, previous[&path].1) {
                let mut failures = Vec::new();
                for p in written.iter().rev() {
                    let (old, mode) = &previous[p];
                    let result = match old {
                        Some(raw) => atomic_write(p, raw, *mode),
                        None => fs::remove_file(p).map_err(Into::into),
                    };
                    if let Err(e) = result {
                        failures.push(format!("{}: {e}", p.display()));
                    }
                }
                if !failures.is_empty() {
                    bail!(
                        "Deployment failed ({error}); rollback needs attention: {}. Original backups remain in {}",
                        failures.join("; "),
                        self.state.join("backups").display()
                    );
                }
                bail!("Deployment failed and was rolled back: {error}");
            }
            written.push(path);
        }
        Ok(())
    }
    pub fn uninstall(&self, frontend: &str) -> Result<Vec<String>> {
        let _lock = self.lock()?;
        let targets = self.resolve(frontend)?;
        let mut retained = BTreeSet::new();
        for n in FRONTENDS {
            if !targets.iter().any(|s| s == n) {
                retained.extend(self.manifest(n)?.files.into_keys());
            }
        }
        let mut handled = BTreeSet::new();
        let mut changes = BTreeMap::<PathBuf, (Option<Vec<u8>>, u32)>::new();
        let mut messages = Vec::new();
        let mut manifests = Vec::new();
        for name in &targets {
            let mut m = self.manifest(name)?;
            for (path, r) in m.files.clone() {
                if retained.contains(&path) || handled.contains(&path) {
                    m.files.remove(&path);
                    continue;
                }
                if path.is_symlink() {
                    messages.push(format!("Preserved user symlink: {}", path.display()));
                    continue;
                }
                let current = read(&path)?;
                if current.as_ref().map(|b| digest(b)) != r.last_hash || current.is_none() {
                    messages.push(format!(
                        "Preserved changed or missing file: {}",
                        path.display()
                    ));
                    continue;
                }
                let original = if let Some(p) = r.backup {
                    ensure!(
                        p.is_file(),
                        "Original backup missing: {}; leaving {} untouched",
                        p.display(),
                        path.display()
                    );
                    Some(fs::read(p)?)
                } else {
                    None
                };
                changes.insert(path.clone(), (original, r.mode));
                m.files.remove(&path);
                handled.insert(path);
            }
            manifests.push((name, m));
        }
        for (path, (original, mode)) in changes {
            if let Some(raw) = original {
                atomic_write(&path, &raw, mode)?;
            } else {
                fs::remove_file(path)?;
            }
        }
        for (name, m) in manifests {
            let path = self.state.join(format!("{name}.json"));
            if m.files.is_empty() {
                remove_if_exists(&path)?;
            } else {
                atomic_write(&path, &json_bytes(&m)?, 0o600)?;
            }
            messages.push(format!("Removed unchanged managed files for {name}; learning databases and settings were preserved."));
        }
        messages.push("Reload Rime or sign out and back in to finish. Disable the GNOME extension if it was enabled.".into());
        Ok(messages)
    }
    pub fn active_frontends(&self) -> BTreeSet<String> {
        let mut active = BTreeSet::new();
        let Ok(entries) = fs::read_dir(&self.proc) else {
            return active;
        };
        for entry in entries.flatten() {
            if !entry
                .file_name()
                .to_string_lossy()
                .chars()
                .all(|c| c.is_ascii_digit())
            {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.uid() != unsafe { libc::getuid() } {
                continue;
            }
            let Ok(raw) = fs::read(entry.path().join("cmdline")) else {
                continue;
            };
            let command =
                String::from_utf8_lossy(raw.split(|b| *b == 0).next().unwrap_or_default());
            let name = Path::new(command.as_ref()).file_name().unwrap_or_default();
            if name == "ibus-daemon" || name == "ibus-engine-rime" {
                active.insert("ibus".into());
            }
            if name == "fcitx5" {
                active.insert("fcitx5".into());
            }
        }
        active
    }
    pub fn reset_learning(&self, frontend: &str) -> Result<Vec<String>> {
        let targets = self.resolve(frontend)?;
        let active: Vec<_> = self
            .active_frontends()
            .into_iter()
            .filter(|n| targets.contains(n))
            .collect();
        ensure!(
            active.is_empty(),
            "Stop {} before resetting learning, then rerun this command. Live learning databases are not safe to move or copy.",
            active.join(" and ")
        );
        let _lock = self.lock()?;
        let root = self.state.join("learning-backups").join(unique());
        let mut messages = Vec::new();
        for name in targets {
            let database = self.directory(&name)?.join("quick_hk.userdb");
            if !database.exists() {
                messages.push(format!("No learned dictionary found for {name}."));
                continue;
            }
            ensure!(
                database.is_dir() && !database.is_symlink(),
                "Expected a regular LevelDB directory: {}",
                database.display()
            );
            let lock = OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(database.join("LOCK"))?;
            let mut flock: libc::flock = unsafe { std::mem::zeroed() };
            flock.l_type = libc::F_WRLCK as _;
            flock.l_whence = libc::SEEK_SET as _;
            ensure!(
                unsafe { libc::fcntl(lock.as_raw_fd(), libc::F_SETLK, &flock) } != -1,
                "Learning dictionary is locked: {}. Stop its input frontend first.",
                database.display()
            );
            let dest = root.join(&name).join("quick_hk.userdb");
            fs::create_dir_all(dest.parent().unwrap())?;
            fs::rename(&database, &dest).context("Could not atomically move learning database")?;
            messages.push(format!(
                "Reset learning for {name}; original database saved at {}.",
                dest.display()
            ));
        }
        Ok(messages)
    }
    fn plugin_locations(&self, name: &str) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let direct = self.system_lib.join(name);
        if direct.is_file() {
            found.push(direct);
        }
        if let Ok(entries) = fs::read_dir(&self.system_lib) {
            for entry in entries.flatten() {
                let path = entry.path().join(name);
                if path.is_file() {
                    found.push(path);
                }
            }
        }
        found
    }
    pub fn doctor(&self, frontend: &str, settings_path: &Path) -> Result<Value> {
        let targets = self.resolve(frontend)?;
        let mut checks = serde_json::Map::new();
        let mut check = |name: &str, ok: bool, detail: String| {
            checks.insert(name.into(), json!({"ok":ok,"detail":detail}));
        };
        let command = self.deployer_command().unwrap_or_default();
        check(
            "deployer",
            command.first().is_some_and(|c| which(c).is_some()),
            if command.is_empty() {
                "Install yuekey".into()
            } else {
                command.join(" ")
            },
        );
        check(
            "rime_data",
            REQUIRED_DATA.iter().all(|n| self.payload.join(n).is_file()),
            self.payload.display().to_string(),
        );
        check(
            "shared_data",
            self.shared.join("default.yaml").is_file(),
            self.shared.display().to_string(),
        );
        let plugins = self.plugin_locations("rime-plugins/librime-quick-hk-predict.so");
        check(
            "prediction_plugin",
            !plugins.is_empty(),
            if plugins.is_empty() {
                "Install yuekey".into()
            } else {
                plugins
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            },
        );
        let settings = Settings::load(settings_path);
        match &settings {
            Ok(s) => {
                check("preferences", true, "Settings are valid".into());
                if s.dictation_enabled {
                    let speech = crate::dictation_setup::status(true)?;
                    check(
                        "dictation_models",
                        speech["ready"] == true,
                        format!(
                            "{} — CPU only",
                            speech["model"].as_str().unwrap_or_default()
                        ),
                    );
                    check(
                        "dictation_microphone",
                        which("pw-record").is_some(),
                        s.dictation_microphone.clone(),
                    );
                    let plugins: Vec<_> = targets
                        .iter()
                        .flat_map(|n| {
                            self.plugin_locations(if n == "ibus" {
                                "rime-plugins/librime-quick-hk-dictation.so"
                            } else {
                                "fcitx5/yuekey-dictation.so"
                            })
                        })
                        .collect();
                    check(
                        "dictation_bridge",
                        !plugins.is_empty(),
                        if plugins.is_empty() {
                            "Install yuekey".into()
                        } else {
                            plugins
                                .iter()
                                .map(|p| p.display().to_string())
                                .collect::<Vec<_>>()
                                .join(", ")
                        },
                    );
                }
            }
            Err(e) => check("preferences", false, e.to_string()),
        }
        let mut status = serde_json::Map::new();
        for n in &targets {
            let directory = self.directory(n)?;
            let registration = if n == "ibus" {
                "/usr/share/ibus/component/rime.xml"
            } else {
                "/usr/share/fcitx5/inputmethod/rime.conf"
            };
            check(
                n,
                which(if n == "ibus" { "ibus" } else { "fcitx5" }).is_some()
                    && Path::new(registration).is_file(),
                format!("{registration}; install {n}-rime if absent"),
            );
            status.insert(n.clone(),json!({"directory":directory,"managed":self.state.join(format!("{n}.json")).is_file(),"compiled":directory.join("build/quick_hk.schema.yaml").is_file()}));
        }
        Ok(
            json!({"ok":checks.values().all(|v|v["ok"]==true),"checks":checks,"frontends":status,"active_frontends":self.active_frontends(),"desktop":env::var("XDG_CURRENT_DESKTOP").unwrap_or("unknown".into()),"session_type":env::var("XDG_SESSION_TYPE").unwrap_or("unknown".into()),"notes":activation_instructions(&targets,settings.as_ref().ok())}),
        )
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Record {
    backup: Option<PathBuf>,
    mode: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_hash: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Manifest {
    version: u32,
    frontend: String,
    files: BTreeMap<PathBuf, Record>,
}
pub fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    ensure!(
        !path.is_symlink(),
        "Refusing to replace a symlink: {}",
        path.display()
    );
    match fs::read(path) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub fn atomic_write(path: &Path, data: &[u8], mode: u32) -> Result<()> {
    let parent = path.parent().context("File requires a parent directory")?;
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".quick-hk.")
        .tempfile_in(parent)?;
    tmp.write_all(data)?;
    tmp.flush()?;
    tmp.as_file().sync_all()?;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}
fn json_bytes(value: &impl Serialize) -> Result<Vec<u8>> {
    let mut raw = serde_json::to_vec_pretty(value)?;
    raw.push(b'\n');
    Ok(raw)
}
fn unique() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}
fn remove_if_exists(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}
pub fn which(name: &str) -> Option<PathBuf> {
    let executable = |p: &Path| p.is_file() && fs::metadata(p).is_ok_and(|m| m.mode() & 0o111 != 0);
    if name.contains('/') {
        let p = PathBuf::from(name);
        return executable(&p).then_some(p);
    }
    env::var_os("PATH").and_then(|path| {
        env::split_paths(&path)
            .map(|p| p.join(name))
            .find(|p| executable(p))
    })
}
fn collect_tree(
    source: &Path,
    target: &Path,
    changes: &mut Changes,
    extension: Option<&str>,
) -> Result<()> {
    if !source.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let src = entry.path();
        let dest = target.join(entry.file_name());
        if src.is_dir() {
            collect_tree(&src, &dest, changes, extension)?;
        } else if src.is_file()
            && extension.is_none_or(|ext| src.extension().is_some_and(|s| s == ext))
        {
            changes.insert(dest, fs::read(src)?);
        }
    }
    Ok(())
}
fn copy_config(source: &Path, target: &Path) -> Result<()> {
    if !source.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let p = entry.path();
        let n = entry.file_name();
        let name = n.to_string_lossy();
        if p.is_file()
            && name.ends_with(".yaml")
            && !name.starts_with("user.")
            && !name.starts_with("installation.")
        {
            fs::copy(p, target.join(n))?;
        }
    }
    for name in ["lua", "opencc"] {
        let mut copies = Changes::new();
        collect_tree(&source.join(name), &target.join(name), &mut copies, None)?;
        for (p, b) in copies {
            fs::create_dir_all(p.parent().unwrap())?;
            fs::write(p, b)?;
        }
    }
    Ok(())
}
pub fn merge_classicui(raw: Option<&[u8]>, s: &Settings) -> Result<Vec<u8>> {
    let text = std::str::from_utf8(raw.unwrap_or_default())
        .context("Fcitx5 classicui.conf must be UTF-8")?;
    let options = [
        ("Theme", format!("quick-hk-{}", s.theme)),
        ("Font", format!("Noto Sans CJK HK {}", s.font_size)),
        ("UseDarkTheme", "False".into()),
        (
            "Vertical Candidate List",
            if s.horizontal { "False" } else { "True" }.into(),
        ),
    ];
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    let first = lines
        .iter()
        .position(|l| l.trim_start().starts_with('['))
        .unwrap_or(lines.len());
    let mut found = BTreeSet::new();
    for line in &mut lines[..first] {
        if let Some((key, _)) = line.split_once('=') {
            let key = key.trim();
            if key.starts_with(['#', ';']) {
                continue;
            }
            if let Some((name, value)) = options.iter().find(|(name, _)| *name == key) {
                ensure!(
                    found.insert(name.to_string()),
                    "Duplicate Fcitx5 ClassicUI option: {name}"
                );
                *line = format!("{name}={value}\n");
            }
        }
    }
    if first > 0 && !lines[first - 1].ends_with('\n') {
        lines[first - 1].push('\n');
    }
    let additions = options
        .iter()
        .filter(|(key, _)| !found.contains(*key))
        .map(|(k, v)| format!("{k}={v}\n"));
    lines.splice(first..first, additions);
    Ok(lines.concat().into_bytes())
}
pub fn activation_instructions(frontends: &[String], settings: Option<&Settings>) -> Vec<String> {
    let mut m=vec!["Input daemons were not restarted. Finish current composition, then reload Rime or sign out and back in.".into()];
    if frontends.iter().any(|s| s == "ibus") {
        m.extend(["GNOME: add Chinese (Rime) in Settings → Keyboard → Input Sources. Switch to Rime to type with 港式速成, the default and only scheme.".into(),"Configure YueKey with quick-hk configure or Rime's Preferences in GNOME Settings.".into(),format!("GNOME 50 appearance: enable {EXTENSION_UUID} in Extensions after signing in again.")]);
        if settings.is_some_and(|s| s.dictation_enabled) {
            m.push(format!("Dictation: sign out and back in after first installation, then enable {DICTATION_EXTENSION_UUID} in Extensions. Double Ctrl starts/stops recording."));
        }
    }
    if frontends.iter().any(|s| s == "fcitx5") {
        m.extend(["KDE: open Fcitx 5 Configuration, add Rime; 港式速成 is the default and only scheme.".into(),"For the supplied appearance, use Fcitx5 Classic User Interface and select a quick-hk theme; disable Kimpanel if it owns your candidate window.".into()]);
        if settings.is_some_and(|s| s.dictation_enabled) {
            m.push("KDE dictation: restart Fcitx5 after first installation, then run quick-hk dictation serve --frontend fcitx5. Double Ctrl starts/stops; Esc cancels.".into());
        }
    }
    m
}
#[cfg(test)]
mod transaction_tests {
    use super::*;
    #[test]
    fn injected_mid_write_failure_rolls_back_payload_and_manifest() {
        let temp = tempfile::tempdir().unwrap();
        let mut d = Deployment::from_env();
        d.home = temp.path().into();
        d.state = temp.path().join("state");
        let dir = d.directory("ibus").unwrap();
        let schema = dir.join("quick_hk.schema.yaml");
        atomic_write(&schema, b"prior schema", 0o640).unwrap();
        let mut changes = Changes::new();
        changes.insert(schema.clone(), b"new schema".to_vec());
        changes.insert(dir.join("lua/quick_hk.lua"), b"lua".to_vec());
        changes.insert(dir.join("quick_hk.dict.yaml"), b"dict".to_vec());
        let plans = BTreeMap::from([("ibus".into(), changes)]);
        let mut failed = false;
        let error = d
            .commit_with(&plans, &mut |path, data, mode| {
                if path == dir.join("quick_hk.schema.yaml") && !failed {
                    failed = true;
                    bail!("simulated full disk");
                }
                atomic_write(path, data, mode)
            })
            .unwrap_err();
        assert!(error.to_string().contains("rolled back"));
        assert_eq!(fs::read(schema).unwrap(), b"prior schema");
        assert!(!dir.join("quick_hk.dict.yaml").exists());
        assert!(!dir.join("lua/quick_hk.lua").exists());
        assert!(!d.state.join("ibus.json").exists());
    }
}
