use crate::{deployment::Deployment, dictation_service, dictation_setup};
use anyhow::{Result, ensure};
use std::{path::PathBuf, process::Command, time::Duration};
use yuekey_core::Settings;
use yuekey_ui::{Action, Backend, Status};

pub struct LinuxBackend {
    pub deployment: Deployment,
    pub config: PathBuf,
    pub frontend: String,
}
impl LinuxBackend {
    pub fn new(config: PathBuf, frontend: String) -> Self {
        Self {
            deployment: Deployment::from_env(),
            config,
            frontend,
        }
    }
}
impl Backend for LinuxBackend {
    fn status(&mut self) -> Status {
        let targets = self.deployment.resolve(&self.frontend).unwrap_or_default();
        let typing_ready = !targets.is_empty()
            && targets.iter().all(|n| {
                self.deployment.state.join(format!("{n}.json")).is_file()
                    && self
                        .deployment
                        .directory(n)
                        .is_ok_and(|p| p.join("build/quick_hk.schema.yaml").is_file())
            });
        let enabled = Settings::load(&self.config).is_ok_and(|s| s.dictation_enabled);
        let speech_ready = dictation_setup::status(false).is_ok_and(|s| s["ready"] == true);
        let folder = targets
            .iter()
            .filter_map(|n| self.deployment.directory(n).ok())
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let message = if !speech_ready {
            "模型尚未準備 · Models need setup"
        } else if !enabled {
            "未啟用 · Not enabled"
        } else {
            let live = dictation_service::live_status();
            if ["ready", "desktop_ready", "rime_ready"]
                .iter()
                .all(|k| live[*k] == true)
            {
                "已啟用 · Ready for dictation"
            } else {
                "已啟用 · Reload the input method"
            }
        };
        let hint = if dictation_service::gnome_extension_status()["update_pending"] == true {
            "語音提示更新待載入：下次登入後生效。 · Microphone UI update pending: takes effect at the next login."
        } else {
            ""
        };
        Status {
            typing_ready,
            speech_ready,
            enabled,
            microphones: dictation_setup::microphones(),
            folder,
            message: message.into(),
            hint: hint.into(),
        }
    }
    fn perform(&mut self, action: Action, settings: Settings) -> Result<String> {
        match action {
            Action::Refresh => Ok("完成 · Done".into()),
            Action::OpenGuide => {
                open("https://github.com/angusleung200/YueKey/blob/main/docs/INSTALL.md")?;
                Ok(String::new())
            }
            Action::OpenFolder => {
                let targets = self.deployment.resolve(&self.frontend)?;
                let paths = targets
                    .iter()
                    .map(|name| self.deployment.directory(name))
                    .collect::<Result<Vec<_>>>()?;
                ensure!(
                    !paths.is_empty() && paths.iter().all(|path| path.is_dir()),
                    "請先在總覽設定速成。 · Choose Set up typing on Overview first."
                );
                for path in paths {
                    open(path.to_str().unwrap_or_default())?;
                }
                Ok(String::new())
            }
            Action::Remove => {
                ensure_user()?;
                Ok(self.deployment.uninstall(&self.frontend)?.join("\n"))
            }
            Action::ResetLearning => {
                ensure_user()?;
                Ok(self.deployment.reset_learning(&self.frontend)?.join("\n"))
            }
            Action::Setup | Action::Apply | Action::ToggleVoice => {
                ensure_user()?;
                settings.validate()?;
                if settings.dictation_enabled
                    && !dictation_setup::status(false).is_ok_and(|s| s["ready"] == true)
                {
                    if action == Action::ToggleVoice {
                        dictation_setup::setup()?;
                    } else {
                        anyhow::bail!("Prepare speech models before enabling dictation.");
                    }
                }
                settings.save(&self.config)?;
                Ok(self
                    .deployment
                    .deploy(&self.frontend, &settings)?
                    .join("\n"))
            }
        }
    }
}
fn ensure_user() -> Result<()> {
    ensure!(
        unsafe { libc::geteuid() } != 0,
        "Open YueKey Settings as your desktop user, without sudo."
    );
    Ok(())
}
fn open(target: &str) -> Result<()> {
    let output = crate::process::output(
        Command::new("xdg-open").arg(target),
        Duration::from_secs(10),
    )?;
    ensure!(
        output.status.success(),
        "未能開啟 · Could not open: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}
pub fn run_gui(config: PathBuf, frontend: &str) -> Result<()> {
    let (settings, error) = match Settings::load(&config) {
        Ok(s) => (s, None),
        Err(e) => (Settings::default(), Some(e.to_string())),
    };
    yuekey_ui::run(
        LinuxBackend::new(config, frontend.into()),
        settings,
        error,
        false,
    )
}
