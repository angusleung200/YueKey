use crate::{
    native::{self, Badge, WindowsInput, WindowsSystem},
    setup,
    state::{DoubleControl, Request, RequestState},
    weasel,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use yuekey_core::{Settings, settings_path};
use yuekey_ui::{Action, Backend, Status};
struct Worker {
    child: Child,
    input: ChildStdin,
    events: Receiver<Value>,
}
impl Worker {
    fn start(models: &Path) -> Result<Self> {
        let mut child = Command::new(native::resources()?.join("yuekey-speech.exe"))
            .args(["--worker", "--models"])
            .arg(models)
            .env("CUDA_VISIBLE_DEVICES", "")
            .env("OMP_NUM_THREADS", "4")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x08000000)
            .spawn()
            .context("Could not start the local speech worker")?;
        let input = child
            .stdin
            .take()
            .context("Speech worker input is unavailable")?;
        let output = child
            .stdout
            .take()
            .context("Speech worker output is unavailable")?;
        let (tx, events) = mpsc::channel();
        let worker = Self {
            child,
            input,
            events,
        };
        std::thread::Builder::new().name("speech-events".into()).spawn(move || {
            for line in BufReader::new(output).lines() {
                match line.and_then(|text| serde_json::from_str::<Value>(&text).map_err(std::io::Error::other)) {
                    Ok(value) => if tx.send(value).is_err() { return; },
                    Err(error) => {
                        let _=tx.send(json!({"event":"worker-exit","message":format!("Speech worker protocol failed: {error}")}));
                        return;
                    }
                }
            }
            let _=tx.send(json!({"event":"worker-exit","message":"Speech worker stopped; enable dictation to retry"}));
        })?;
        let ready = worker
            .events
            .recv_timeout(Duration::from_secs(90))
            .context("Speech model initialization timed out")?;
        ensure!(
            ready["event"] == "ready",
            "{}",
            ready["message"]
                .as_str()
                .unwrap_or("Speech model initialization failed")
        );
        Ok(worker)
    }
    fn send(&mut self, value: Value) -> Result<()> {
        serde_json::to_writer(&mut self.input, &value)?;
        self.input.write_all(b"\n")?;
        self.input.flush()?;
        Ok(())
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
pub struct Application {
    settings: Settings,
    input: Option<WindowsInput>,
    badge: Option<Badge>,
    worker: Option<Worker>,
    request: Option<Request>,
    gesture: DoubleControl,
    enabled: bool,
    initialized: bool,
    message: String,
    folder: PathBuf,
    typing: Option<Result<(), String>>,
    microphones: Vec<(String, String)>,
    epoch: Instant,
    reported: Option<(String, bool, bool)>,
}
impl Application {
    pub fn new(settings: Settings) -> Result<Self> {
        Ok(Self {
            gesture: DoubleControl::new(if settings.effective_dictation_key() == "Control_L" {
                0xA2
            } else {
                0xA3
            }),
            settings,
            input: None,
            badge: None,
            worker: None,
            request: None,
            enabled: false,
            initialized: false,
            message: "準備就緒 · Ready".into(),
            folder: native::rime_directory()?,
            typing: None,
            microphones: Vec::new(),
            epoch: Instant::now(),
            reported: None,
        })
    }
    fn initialize(&mut self) {
        if self.initialized {
            return;
        }
        self.initialized = true;
        if self.folder.join(setup::MARKER).is_file() {
            match self.refresh_typing(weasel::Mode::Repair) {
                Ok(health) if !health.repairs.is_empty() => {
                    self.message = "已自動修復速成 · Typing repaired automatically.".into();
                }
                Err(_) => {
                    self.message =
                        "速成未就緒，請按「檢查並修復」。 · Typing needs attention.".into();
                }
                _ => {}
            }
        }
        match WindowsInput::new().and_then(|input| {
            self.input = Some(input);
            self.badge = Some(Badge::new()?);
            Ok(())
        }) {
            Ok(()) => {
                if self.settings.dictation_enabled {
                    if let Err(e) = self.enable() {
                        self.message = format!("設定失敗 · Setup failed: {e}");
                    }
                }
            }
            Err(e) => self.message = format!("Keyboard/accessibility initialization failed: {e}"),
        }
        self.refresh_microphones();
    }
    fn refresh_typing(&mut self, mode: weasel::Mode) -> Result<weasel::TypingHealth> {
        let result = weasel::check_typing(&WindowsSystem, &self.folder, mode);
        self.typing = Some(result.as_ref().map(|_| ()).map_err(|e| format!("{e:#}")));
        result
    }
    fn refresh_microphones(&mut self) {
        self.microphones = yuekey_speech::microphones()
            .unwrap_or_else(|_| vec![("default".into(), "系統預設 · System default".into())]);
        if !self
            .microphones
            .iter()
            .any(|(id, _)| id == &self.settings.dictation_microphone)
        {
            self.microphones.push((
                self.settings.dictation_microphone.clone(),
                format!("{} · unavailable", self.settings.dictation_microphone),
            ));
        }
    }
    fn enable(&mut self) -> Result<()> {
        ensure!(
            self.input.is_some(),
            "The keyboard/accessibility listener is unavailable. Restart YueKey."
        );
        if self.worker.is_none() {
            let models = native::data_directory()?.join("dictation/models");
            yuekey_speech::prepare_models(&models, |_| {})?;
            self.worker = Some(Worker::start(&models)?);
        }
        let mut settings = self.settings.clone();
        settings.dictation_enabled = true;
        settings.save(&settings_path())?;
        self.settings = settings;
        self.enabled = true;
        self.message = "語音已啟用 · Dictation ready · CPU".into();
        Ok(())
    }
    fn cancel(&mut self) {
        if let Some(request) = self.request.take() {
            if let Some(worker) = &mut self.worker {
                let _ = worker.send(json!({"action":"cancel","id":request.identifier}));
            }
        }
        if let Some(badge) = &self.badge {
            badge.hide();
        }
    }
    fn show_badge(&mut self, level: f64) {
        if let (Some(input), Some(request), Some(badge)) =
            (&self.input, &self.request, &mut self.badge)
        {
            let target = input.target();
            if target.as_ref() == Some(&request.target) {
                badge.show(target.as_ref(), request.state, level);
            } else {
                badge.hide();
            }
        }
    }
    fn toggle_recording(&mut self) -> Result<()> {
        if !self.enabled || self.input.as_ref().is_none_or(|i| i.modifiers_down()) {
            return Ok(());
        }
        if let Some(request) = &mut self.request {
            if request.state == RequestState::Recording {
                request.state = RequestState::Finishing;
                self.worker
                    .as_mut()
                    .context("Speech worker stopped")?
                    .send(json!({"action":"stop","id":request.identifier}))?;
                self.message = "正在辨識 · Recognizing…".into();
                self.show_badge(0.0);
            }
            return Ok(());
        }
        let target = self
            .input
            .as_ref()
            .and_then(|i| i.target())
            .context("請選擇一般文字欄 · Focus a supported, non-password text field")?;
        let identifier = format!(
            "{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        );
        self.worker.as_mut().context("Speech worker stopped")?.send(json!({"action":"start","id":identifier,"microphone":self.settings.dictation_microphone,"punctuation":self.settings.dictation_punctuation}))?;
        self.request = Some(Request::new(identifier, target));
        self.message = "正在收音 · Listening…  Ctrl × 2 / Esc".into();
        self.show_badge(0.0);
        Ok(())
    }
    fn event(&mut self, message: Value) {
        let kind = message["event"].as_str().unwrap_or_default();
        if kind == "worker-exit" {
            self.cancel();
            self.worker = None;
            self.enabled = false;
            self.message = message["message"]
                .as_str()
                .unwrap_or("Speech worker stopped")
                .into();
            return;
        }
        if self
            .request
            .as_ref()
            .is_none_or(|r| message["id"].as_str() != Some(r.identifier.as_str()))
        {
            return;
        }
        match kind {
            "finishing" => {
                self.request.as_mut().unwrap().state = RequestState::Finishing;
                self.message = "正在辨識 · Recognizing…".into();
                self.show_badge(0.0);
            }
            "level" => {
                let level = message["level"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0);
                self.message = format!(
                    "正在收音 · Listening… {:.0}s · {:.0}%",
                    message["elapsed"].as_f64().unwrap_or(0.0),
                    level * 100.0
                );
                self.show_badge(level);
            }
            "error" => {
                self.cancel();
                self.message = message["message"]
                    .as_str()
                    .unwrap_or("Microphone error")
                    .into();
            }
            "result" => {
                let target = self.input.as_ref().and_then(|i| i.target());
                let allowed = self
                    .request
                    .as_mut()
                    .unwrap()
                    .consume(message["id"].as_str().unwrap_or_default(), target.as_ref());
                let inserted = allowed
                    && target.as_ref().is_some_and(|t| {
                        self.input
                            .as_ref()
                            .unwrap()
                            .insert(message["text"].as_str().unwrap_or_default(), t)
                    });
                self.request = None;
                if let Some(badge) = &self.badge {
                    badge.hide();
                }
                self.message = if inserted {
                    "已輸入 · Inserted"
                } else {
                    "沒有插入文字 · No text inserted"
                }
                .into();
            }
            _ => (),
        }
    }
}
impl Backend for Application {
    fn status(&mut self) -> Status {
        self.initialize();
        let (typing_ready, hint) = match &self.typing {
            Some(Ok(())) => (
                true,
                "小狼毫已啟用，港式速成已載入。 · Weasel is enabled and Quick is loaded."
                    .to_owned(),
            ),
            Some(Err(reason)) => (false, reason.clone()),
            None => (false, String::new()),
        };
        Status {
            typing_ready,
            speech_ready: self.worker.is_some(),
            enabled: self.enabled,
            microphones: self.microphones.clone(),
            folder: self.folder.to_string_lossy().into_owned(),
            message: self.message.clone(),
            hint,
        }
    }
    fn perform(&mut self, action: Action, settings: Settings) -> Result<String> {
        self.initialize();
        settings.validate()?;
        if matches!(action, Action::OpenGuide) {
            native::open("https://github.com/angusleung200/YueKey/blob/main/docs/WINDOWS.md")?;
            return Ok(self.message.clone());
        }
        if matches!(action, Action::OpenFolder) {
            ensure!(
                self.folder.is_dir(),
                "Choose Set up typing on Overview first."
            );
            native::open(&self.folder)?;
            return Ok(self.message.clone());
        }
        self.cancel();
        let text = match action {
            Action::Setup => {
                if self.folder.join(setup::MARKER).is_file()
                    && setup::verify_managed(&self.folder).is_ok()
                    && weasel::detect(&WindowsSystem)?.is_some()
                {
                    let health = self.refresh_typing(weasel::Mode::Repair)?;
                    self.message = if health.repairs.is_empty() {
                        "檢查通過，毋須修復。 · Typing checks passed."
                    } else {
                        "已修復，按 Win + Space 選小狼毫。 · Typing repaired."
                    }
                    .into();
                    return Ok(self.message.clone());
                }
                let result = weasel::configure_typing(
                    &WindowsSystem,
                    &native::resources()?,
                    &self.folder,
                    &settings,
                    true,
                );
                self.typing = Some(result.as_ref().map(|_| ()).map_err(|e| format!("{e:#}")));
                result?;
                settings.save(&settings_path())?;
                "速成已就緒 · Typing is ready. Win + Space → 小狼毫 · 港式速成".into()
            }
            Action::Apply => {
                if self.folder.join(setup::MARKER).is_file() {
                    setup::apply_settings(&self.folder, &settings)?;
                    self.refresh_typing(weasel::Mode::Deploy)?;
                }
                settings.save(&settings_path())?;
                "設定已儲存並套用 · Your changes are saved.".into()
            }
            Action::ToggleVoice => {
                self.settings = settings.clone();
                if settings.dictation_enabled {
                    self.enable()?;
                    self.message.clone()
                } else {
                    self.enabled = false;
                    settings.save(&settings_path())?;
                    "語音已停用 · Dictation disabled".into()
                }
            }
            Action::Refresh => {
                self.refresh_microphones();
                "已重新整理 · Refreshed".into()
            }
            Action::ResetLearning => match setup::reset_learning(&self.folder)? {
                Some(path) => format!("學習備份 · Learning backup: {}", path.display()),
                None => "沒有學習資料 · No learned data".into(),
            },
            Action::Remove => {
                let preserved = setup::uninstall(&self.folder)?;
                self.typing = None;
                if let Some(engine) = weasel::detect(&WindowsSystem)? {
                    weasel::deploy(&WindowsSystem, &engine, &self.folder, false)?;
                }
                if preserved.is_empty() {
                    "速成方案已移除；學習資料保留。\nTyping removed; learned words retained.".into()
                } else {
                    format!("保留已修改檔案 · Preserved edits: {}", preserved.join(", "))
                }
            }
            Action::OpenGuide | Action::OpenFolder => unreachable!(),
        };
        if matches!(action, Action::Setup | Action::Apply) {
            self.settings = settings;
            self.gesture =
                DoubleControl::new(if self.settings.effective_dictation_key() == "Control_L" {
                    0xA2
                } else {
                    0xA3
                });
            self.refresh_microphones();
        }
        self.message = text;
        Ok(self.message.clone())
    }
    fn poll(&mut self) -> Option<Status> {
        let key = (self.message.clone(), self.enabled, self.worker.is_some());
        if self.reported.as_ref() == Some(&key) {
            return None;
        }
        self.reported = Some(key);
        Some(self.status())
    }
    fn tick(&mut self) {
        self.initialize();
        Badge::pump();
        let events = self
            .input
            .as_ref()
            .map(|i| i.events.try_iter().collect::<Vec<_>>())
            .unwrap_or_default();
        for event in events {
            if event.at.elapsed() > Duration::from_secs(1) {
                self.gesture.reset();
            } else if self.gesture.feed(
                event.key,
                event.down,
                event.at.duration_since(self.epoch).as_secs_f64(),
            ) {
                if let Err(e) = self.toggle_recording() {
                    self.cancel();
                    self.message = e.to_string();
                }
            }
        }
        if self.request.as_ref().is_some_and(|r| {
            self.input.as_ref().and_then(|i| i.target()).as_ref() != Some(&r.target)
        }) {
            self.cancel();
            self.message = "已取消 · Cancelled".into();
        }
        let messages = self
            .worker
            .as_ref()
            .map(|w| w.events.try_iter().collect::<Vec<_>>())
            .unwrap_or_default();
        for message in messages {
            self.event(message);
        }
        if let Some(error) = self.input.as_ref().and_then(|i| i.error()) {
            self.enabled = false;
            self.cancel();
            self.message = format!(
                "鍵盤監聽已停止；請重新開啟 · Keyboard listener stopped; restart YueKey. {error}"
            );
        }
    }
}
impl Drop for Application {
    fn drop(&mut self) {
        self.cancel();
    }
}
