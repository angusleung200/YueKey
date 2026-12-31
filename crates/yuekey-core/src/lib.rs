mod rime;
pub use rime::{configure_schema_list, parse_yaml, schema_custom};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub horizontal: bool,
    pub page_size: u8,
    pub font_size: u8,
    pub learning: bool,
    pub prediction: bool,
    pub show_candidates: bool,
    pub ascii_punctuation: bool,
    pub theme: String,
    pub switch_key: String,
    pub dictation_enabled: bool,
    pub dictation_key: String,
    pub dictation_microphone: String,
    pub dictation_punctuation: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            horizontal: true,
            page_size: 9,
            font_size: 18,
            learning: true,
            prediction: true,
            show_candidates: true,
            ascii_punctuation: false,
            theme: "light".into(),
            switch_key: "Shift_L".into(),
            dictation_enabled: false,
            dictation_key: "Control_L".into(),
            dictation_microphone: "default".into(),
            dictation_punctuation: true,
        }
    }
}

pub fn settings_path() -> PathBuf {
    if let Some(path) = env::var_os("QUICK_HK_CONFIG").filter(|p| !p.is_empty()) {
        let path = PathBuf::from(path);
        if let Ok(rest) = path.strip_prefix("~")
            && let Some(home) = env::home_dir()
        {
            return home.join(rest);
        }
        return path;
    }
    #[cfg(windows)]
    {
        PathBuf::from(env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA is required"))
            .join("YueKey/settings.toml")
    }
    #[cfg(not(windows))]
    {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| env::home_dir().expect("HOME is required").join(".config"))
            .join("quick-hk/settings.toml")
    }
}

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    ensure!(
        !path.is_symlink(),
        "Refusing to replace a symlink: {}",
        path.display()
    );
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    file.persist(path)
        .with_context(|| format!("Cannot save {}", path.display()))?;
    Ok(())
}

impl Settings {
    pub fn effective_dictation_key(&self) -> &str {
        if self.switch_key == self.dictation_key {
            "Control_R"
        } else {
            &self.dictation_key
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=9).contains(&self.page_size),
            "page_size must be an integer from 1 to 9"
        );
        ensure!(
            (10..=36).contains(&self.font_size),
            "font_size must be an integer from 10 to 36"
        );
        ensure!(
            matches!(self.theme.as_str(), "light" | "dark"),
            "theme must be 'light' or 'dark'"
        );
        ensure!(
            matches!(
                self.switch_key.as_str(),
                "Shift_L" | "Shift_R" | "Control_L" | "none"
            ),
            "switch_key must be Shift_L, Shift_R, Control_L, or none"
        );
        ensure!(
            matches!(self.dictation_key.as_str(), "Control_L" | "Control_R"),
            "dictation_key must be Control_L or Control_R"
        );
        let mic = &self.dictation_microphone;
        ensure!(
            (1..=512).contains(&mic.chars().count()) && !mic.chars().any(|c| c < ' '),
            "dictation_microphone must be a microphone name or default"
        );
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self> {
        let raw = match fs::read_to_string(path) {
            Ok(v) => v,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let s: Self = toml::from_str(&raw)
            .map_err(|e| anyhow::anyhow!("Invalid TOML in {}: {}", path.display(), e))?;
        s.validate()?;
        Ok(s)
    }

    pub fn text(&self) -> String {
        format!(
            "# 粵鍵 YueKey settings. Run quick-hk deploy after editing.\n{}",
            toml::to_string(self).expect("scalar settings")
        )
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        atomic_write(path, self.text().as_bytes())
    }

    pub fn set(&mut self, assignment: &str) -> Result<()> {
        let (key, value) = assignment.split_once('=').context("Expected KEY=VALUE")?;
        let mut table = toml::Table::try_from(&*self)?;
        let field = table
            .get_mut(key)
            .with_context(|| format!("Unknown setting: {key}"))?;
        *field = if field.is_str() {
            toml::Value::String(value.trim_matches('"').into())
        } else {
            let mut input = format!("value = {value}").parse::<toml::Table>()?;
            ensure!(input.len() == 1, "Expected a single setting");
            input.remove("value").context("Missing value")?
        };
        let next: Self = table.try_into()?;
        next.validate()?;
        *self = next;
        Ok(())
    }
}
