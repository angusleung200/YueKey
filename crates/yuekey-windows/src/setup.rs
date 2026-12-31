//! Transactional managed files. User configuration and learned words survive removal.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use yuekey_core::{Settings, atomic_write, configure_schema_list, digest, schema_custom};
pub const FILES: &[&str] = &[
    "quick_hk.schema.yaml",
    "quick_hk.dict.yaml",
    "lua/quick_hk.lua",
    "lua/yuekey_predict.lua",
    "icons/yuekey-hk.ico",
    "icons/yuekey-en.ico",
];
pub const CUSTOM: &str = "quick_hk.windows.custom.yaml";
pub const MARKER: &str = "yuekey-install.json";
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    installed: String,
    existed: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    format: u8,
    backup: PathBuf,
    files: BTreeMap<String, Entry>,
}
pub fn allowed(name: &str) -> bool {
    FILES.contains(&name)
        || [CUSTOM, "default.custom.yaml"].contains(&name)
        || name
            .strip_prefix("yuekey-predict/")
            .and_then(|s| s.strip_suffix(".tsv"))
            .is_some_and(|s| {
                !s.is_empty()
                    && s.len() <= 4
                    && s.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
}
/// Reject symlinks and junctions at every component, including missing-file parents.
fn regular_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.as_os_str().to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{}", rest));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}
pub(crate) fn canonical(path: &Path) -> Result<PathBuf> {
    Ok(regular_path(&path.canonicalize()?))
}
pub fn safe_path(directory: &Path, name: impl AsRef<Path>) -> Result<PathBuf> {
    let name = name.as_ref();
    ensure!(
        name.components()
            .all(|c| matches!(c, std::path::Component::Normal(_))),
        "Unsafe managed path: {}",
        name.display()
    );
    let mut path = directory.to_path_buf();
    for part in name.components() {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) => {
                ensure!(
                    !meta.file_type().is_symlink(),
                    "Unsafe managed path: {}",
                    path.display()
                );
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    ensure!(
                        meta.file_attributes() & 0x400 == 0,
                        "Unsafe reparse point: {}",
                        path.display()
                    );
                }
                ensure!(
                    canonical(&path)?.starts_with(directory),
                    "Unsafe managed path: {}",
                    path.display()
                );
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(path)
}
fn optional_read(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
fn unique_name(prefix: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    format!(
        "{prefix}{}-{}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}
fn read_record(destination: &Path) -> Result<Record> {
    let mut record: Record = serde_json::from_slice(&fs::read(safe_path(destination, MARKER)?)?)
        .context("Invalid installation manifest")?;
    record.backup = regular_path(&record.backup);
    ensure!(record.format == 1, "Invalid installation manifest");
    let relative = record
        .backup
        .strip_prefix(destination.join("yuekey-backups"))
        .context("Invalid backup location")?;
    ensure!(!relative.as_os_str().is_empty(), "Invalid backup location");
    safe_path(destination, record.backup.strip_prefix(destination)?)?;
    for (name, entry) in &record.files {
        ensure!(
            allowed(name)
                && entry.installed.len() == 64
                && entry
                    .installed
                    .bytes()
                    .all(|x| x.is_ascii_hexdigit() && !x.is_ascii_uppercase()),
            "Invalid installation manifest"
        );
        safe_path(destination, name)?;
        safe_path(&record.backup, name)?;
    }
    Ok(record)
}

/// Automatic repair must never adopt a new profile or redeploy over local edits.
pub fn verify_managed(destination: &Path) -> Result<()> {
    let destination = canonical(destination)?;
    let record = read_record(&destination)?;
    for name in FILES.iter().copied().chain([CUSTOM, "default.custom.yaml"]) {
        let entry = record
            .files
            .get(name)
            .with_context(|| format!("Missing install record for {name}"))?;
        let bytes = fs::read(safe_path(&destination, name)?).with_context(|| {
            format!("缺少 {name}，請在總覽重新設定速成。 · Missing typing file.")
        })?;
        ensure!(
            digest(&bytes) == entry.installed,
            "保留你修改過的 {name}。 · Preserving your changed file: {name}"
        );
    }
    Ok(())
}
fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?;
    }
    atomic_write(path, bytes)
}
fn restore(path: &Path, bytes: Option<&[u8]>) -> Result<()> {
    if let Some(bytes) = bytes {
        write(path, bytes)
    } else {
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}
fn update(
    destination: &Path,
    payloads: BTreeMap<String, Vec<u8>>,
    mut record: Record,
) -> Result<PathBuf> {
    let marker = safe_path(destination, MARKER)?;
    let old_marker = optional_read(&marker)?;
    let mut previous = BTreeMap::new();
    for name in payloads.keys() {
        ensure!(allowed(name), "Invalid managed payload");
        let bytes = optional_read(&safe_path(destination, name)?)?;
        if let Some(entry) = record.files.get(name) {
            ensure!(
                match bytes.as_ref() {
                    Some(b) => digest(b) == entry.installed,
                    None => digest(&payloads[name]) == entry.installed,
                },
                "Preserving your changed file: {name}. Back it up and remove YueKey before reinstalling."
            );
            if entry.existed {
                fs::read(safe_path(&record.backup, name)?).context("Missing restore data")?;
            }
        }
        previous.insert(name.clone(), bytes);
    }
    fs::create_dir_all(&record.backup)?;
    for (name, content) in &payloads {
        let existed = if let Some(entry) = record.files.get(name) {
            entry.existed
        } else {
            if let Some(bytes) = &previous[name] {
                write(&safe_path(&record.backup, name)?, bytes)?;
            }
            previous[name].is_some()
        };
        record.files.insert(
            name.clone(),
            Entry {
                installed: digest(content),
                existed,
            },
        );
    }
    let result = (|| -> Result<()> {
        write(&marker, &serde_json::to_vec_pretty(&record)?)?;
        for (name, bytes) in &payloads {
            write(&safe_path(destination, name)?, bytes)?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        let mut failures = Vec::new();
        for (name, bytes) in previous {
            if let Err(e) = restore(&destination.join(name), bytes.as_deref()) {
                failures.push(e.to_string());
            }
        }
        if let Err(e) = restore(&marker, old_marker.as_deref()) {
            failures.push(e.to_string());
        }
        if !failures.is_empty() {
            bail!("{error}; rollback needs attention: {}", failures.join(", "));
        }
        return Err(error);
    }
    Ok(record.backup)
}
pub fn install(destination: &Path, source: &Path, settings: &Settings) -> Result<PathBuf> {
    settings.validate()?;
    let destination = canonical(destination)
        .context("The typing folder is missing. Choose Set up typing on Overview.")?;
    ensure!(destination.is_dir(), "The typing folder is not a directory");
    let config_path = safe_path(&destination, "default.custom.yaml")?;
    let config = configure_schema_list(optional_read(&config_path)?.as_deref(), &config_path)?;
    let mut payloads = BTreeMap::new();
    for name in FILES {
        payloads.insert(
            (*name).to_owned(),
            fs::read(source.join(name))
                .with_context(|| format!("Missing typing payload {name}"))?,
        );
    }
    let mut shards = 0;
    for item in fs::read_dir(source.join("yuekey-predict"))
        .context("The YueKey prediction data is missing. Reinstall the application package.")?
    {
        let item = item?;
        if item.path().extension().is_some_and(|s| s == "tsv") {
            let name = format!("yuekey-predict/{}", item.file_name().to_string_lossy());
            ensure!(allowed(&name), "Invalid prediction shard name");
            payloads.insert(name, fs::read(item.path())?);
            shards += 1;
        }
    }
    ensure!(
        shards > 0,
        "The YueKey prediction data is missing. Reinstall the application package."
    );
    payloads.insert(CUSTOM.to_owned(), schema_custom(settings, "windows"));
    payloads.insert("default.custom.yaml".to_owned(), config);
    let record = if destination.join(MARKER).try_exists()? {
        read_record(&destination)?
    } else {
        Record {
            format: 1,
            backup: safe_path(
                &destination,
                Path::new("yuekey-backups").join(unique_name("")),
            )?,
            files: BTreeMap::new(),
        }
    };
    update(&destination, payloads, record)
}
pub fn apply_settings(destination: &Path, settings: &Settings) -> Result<()> {
    settings.validate()?;
    let destination = canonical(destination)?;
    update(
        &destination,
        BTreeMap::from([(CUSTOM.to_owned(), schema_custom(settings, "windows"))]),
        read_record(&destination)?,
    )?;
    Ok(())
}
pub fn uninstall(destination: &Path) -> Result<Vec<String>> {
    let destination = canonical(destination)?;
    let record = read_record(&destination)?;
    let mut preserved = Vec::new();
    let mut changes = Vec::new();
    for (name, entry) in &record.files {
        let path = safe_path(&destination, name)?;
        let original = optional_read(&path)?;
        if original
            .as_ref()
            .is_none_or(|b| digest(b) != entry.installed)
        {
            preserved.push(name.clone());
        } else {
            let bytes = if entry.existed {
                Some(fs::read(safe_path(&record.backup, name)?).context("Missing restore data")?)
            } else {
                None
            };
            changes.push((path, bytes, original));
        }
    }
    let result = (|| -> Result<()> {
        for (path, bytes, _) in &changes {
            restore(path, bytes.as_deref())?;
        }
        fs::remove_file(destination.join(MARKER))?;
        Ok(())
    })();
    if let Err(error) = result {
        for (path, _, original) in &changes {
            restore(path, original.as_deref())?;
        }
        return Err(error);
    }
    Ok(preserved)
}
pub struct LearningLock {
    file: fs::File,
}
impl LearningLock {
    pub fn acquire(database: &Path) -> Result<Self> {
        let path = safe_path(&canonical(database)?, "LOCK")?;
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(7);
        }
        let file = options.open(path)?;
        #[cfg(windows)]
        unsafe {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Storage::FileSystem::*;
            let mut overlap = std::mem::zeroed();
            ensure!(
                LockFileEx(
                    file.as_raw_handle(),
                    LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
                    0,
                    u32::MAX,
                    u32::MAX,
                    &mut overlap
                ) != 0,
                "Learning is in use. Exit Weasel from its tray menu before resetting."
            );
        }
        #[cfg(unix)]
        unsafe {
            use std::os::fd::AsRawFd;
            ensure!(
                libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0,
                "Learning is in use. Exit Weasel before resetting."
            );
        }
        Ok(Self { file })
    }
}
impl Drop for LearningLock {
    fn drop(&mut self) {
        let _ = &self.file; /* Closing the handle releases its byte-range lock. */
    }
}
pub fn reset_learning(destination: &Path) -> Result<Option<PathBuf>> {
    let destination = canonical(destination)?;
    let database = safe_path(&destination, "quick_hk.userdb")?;
    if !database.try_exists()? {
        return Ok(None);
    }
    ensure!(
        database.is_dir(),
        "The learning database is not a directory."
    );
    let _lock = LearningLock::acquire(&database)?;
    let mut files = Vec::new();
    for item in fs::read_dir(&database)? {
        let item = item?;
        if item.file_name() == "LOCK" {
            continue;
        }
        ensure!(
            item.file_type()?.is_file(),
            "Unexpected learning database files; leaving the database unchanged."
        );
        safe_path(&database, item.file_name())?;
        files.push(item.path());
    }
    let backup = safe_path(
        &destination,
        Path::new("yuekey-backups").join(unique_name("learning-")),
    )?;
    fs::create_dir_all(&backup)?;
    for (moved, path) in files.iter().enumerate() {
        if let Err(error) = fs::rename(path, backup.join(path.file_name().unwrap())) {
            for old in files[..moved].iter().rev() {
                fs::rename(backup.join(old.file_name().unwrap()), old)?;
            }
            return Err(error.into());
        }
    }
    Ok(Some(backup))
}
