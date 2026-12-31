use crate::{
    deployment::{Deployment, atomic_write, which},
    process,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
#[cfg(test)]
use std::fs;
use std::{env, path::PathBuf, process::Command, time::Duration};

pub const MODEL: &str = "SenseVoice Small Yue INT8 (2025-09-09)";
#[derive(Clone, Debug)]
pub struct SpeechPaths {
    pub worker: PathBuf,
    pub models: PathBuf,
    pub root: PathBuf,
    pub bundled: bool,
}
impl SpeechPaths {
    pub fn from_env() -> Self {
        let root = Deployment::from_env().data.join("quick-hk/dictation");
        let installed = PathBuf::from("/usr/lib/yuekey/speech/yuekey-speech");
        let bundled = installed.is_file();
        let sibling = env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.join("yuekey-speech")))
            .filter(|p| p.is_file());
        let worker = env::var_os("QUICK_HK_SPEECH_WORKER")
            .map(PathBuf::from)
            .or_else(|| bundled.then_some(installed))
            .or(sibling)
            .or_else(|| which("yuekey-speech"))
            .unwrap_or_else(|| PathBuf::from("yuekey-speech"));
        let models = env::var_os("QUICK_HK_MODELS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                if bundled {
                    PathBuf::from("/usr/share/yuekey/models")
                } else {
                    root.join("models")
                }
            });
        Self {
            worker,
            models,
            root,
            bundled,
        }
    }
    pub fn status(&self, verify: bool) -> Result<Value> {
        self.status_with_hashes(verify, yuekey_speech::model_hashes())
    }
    fn status_with_hashes(
        &self,
        verify: bool,
        hashes: std::collections::BTreeMap<&str, &str>,
    ) -> Result<Value> {
        let checks: serde_json::Map<String, Value> = hashes
            .iter()
            .map(|(name, hash)| {
                let p = self.models.join(name);
                let good = p.is_file()
                    && (!verify || yuekey_speech::digest(&p).is_ok_and(|actual| actual == *hash));
                (name.to_string(), Value::Bool(good))
            })
            .collect();
        let ready = checks.values().all(|v| v == true) && self.worker.is_file();
        let mut value = json!({"ready":ready,"model":MODEL,"provider":"cpu","directory":if self.bundled{&self.models}else{&self.root},"models":checks});
        if self.bundled {
            value["bundled"] = true.into();
        }
        Ok(value)
    }
    pub fn worker_command(&self) -> Command {
        let mut c = Command::new(&self.worker);
        c.arg("--worker").arg("--models").arg(&self.models);
        worker_environment(&mut c);
        self.runtime_environment(&mut c);
        c
    }
    fn runtime_environment(&self, c: &mut Command) {
        let runtime = self.root.join("runtime");
        if !self.bundled
            && env::var_os("YUEKEY_RUNTIME_DIR").is_none()
            && runtime.join("libsherpa-onnx-c-api.so").is_file()
        {
            c.env("YUEKEY_RUNTIME_DIR", runtime);
        }
    }
    pub fn setup(&self) -> Result<Vec<String>> {
        ensure!(
            unsafe { libc::geteuid() } != 0,
            "Run dictation setup as your desktop user, without sudo."
        );
        let _lock = if self.bundled {
            None
        } else {
            Some(Deployment::from_env().lock()?)
        };
        if self.bundled {
            ensure!(
                self.status(true)?["ready"] == true,
                "Bundled speech models are missing or damaged. Reinstall the YueKey DEB."
            );
        } else {
            ensure!(
                self.worker.is_file(),
                "Rust speech worker is missing. Install yuekey-speech beside quick-hk or set QUICK_HK_SPEECH_WORKER."
            );
            yuekey_speech::prepare_models(&self.models, |m| println!("{m}"))?;
            if env::var_os("YUEKEY_RUNTIME_DIR").is_none() {
                let target = match env::consts::ARCH {
                    "x86_64" => "x86_64-unknown-linux-gnu",
                    "aarch64" => "aarch64-unknown-linux-gnu",
                    arch => anyhow::bail!("Unsupported speech runtime architecture {arch}"),
                };
                yuekey_speech::stage_runtime(
                    target,
                    &self.root.join("cache"),
                    &self.root.join("runtime"),
                    |m| println!("{m}"),
                )?;
            }
        }
        let mut command = Command::new(&self.worker);
        command.arg("--models").arg(&self.models).arg("--check");
        worker_environment(&mut command);
        self.runtime_environment(&mut command);
        let result = process::output(&mut command, Duration::from_secs(120))
            .context("CPU speech model initialization could not finish")?;
        ensure!(
            result.status.success(),
            "CPU speech model check failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        if !self.bundled {
            atomic_write(
                &self.root.join("ready.json"),
                &serde_json::to_vec_pretty(
                    &json!({"runtime":"rust","models":yuekey_speech::model_hashes()}),
                )?,
                0o600,
            )?;
        }
        Ok(vec![
            if self.bundled {
                "Bundled CPU speech is ready; no download is needed."
            } else {
                "SenseVoice Small Yue INT8 is ready. All recognition uses the CPU."
            }
            .into(),
            "Enable 語音輸入 in quick-hk configure, then reload Rime.".into(),
        ])
    }
}
pub fn status(verify: bool) -> Result<Value> {
    SpeechPaths::from_env().status(verify)
}
pub fn setup() -> Result<Vec<String>> {
    SpeechPaths::from_env().setup()
}
pub fn worker_environment(c: &mut Command) {
    c.env("CUDA_VISIBLE_DEVICES", "")
        .env("OMP_NUM_THREADS", "4");
    if let Some(original) = env::var_os("LD_LIBRARY_PATH_ORIG") {
        c.env("LD_LIBRARY_PATH", original);
    }
}
pub fn microphones() -> Vec<(String, String)> {
    let mut result = vec![("default".into(), "系統預設 · System default".into())];
    if let Ok(output) = process::output(&mut Command::new("pw-dump"), Duration::from_secs(3))
        && let Ok(nodes) = serde_json::from_slice::<Vec<Value>>(&output.stdout)
    {
        for node in nodes {
            let props = &node["info"]["props"];
            if props["media.class"] == "Audio/Source"
                && let Some(name) = props["node.name"].as_str()
            {
                result.push((
                    name.into(),
                    props["node.description"].as_str().unwrap_or(name).into(),
                ));
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_checks_are_offline_and_reject_corrupt_models() {
        let t = tempfile::tempdir().unwrap();
        let worker = t.path().join("yuekey-speech");
        let model = t.path().join("model");
        fs::write(&worker, b"worker").unwrap();
        fs::write(&model, b"verified").unwrap();
        let expected = yuekey_core::digest(b"verified");
        let paths = SpeechPaths {
            worker,
            models: t.path().into(),
            root: t.path().into(),
            bundled: true,
        };
        let hashes = std::collections::BTreeMap::from([("model", expected.as_str())]);
        assert_eq!(
            paths.status_with_hashes(true, hashes.clone()).unwrap()["ready"],
            true
        );
        fs::write(model, b"corrupt").unwrap();
        assert_eq!(
            paths.status_with_hashes(true, hashes.clone()).unwrap()["ready"],
            false
        );
        assert_eq!(
            paths.status_with_hashes(false, hashes).unwrap()["ready"],
            true
        );
    }
}
