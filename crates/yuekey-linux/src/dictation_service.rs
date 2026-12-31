use crate::{
    dictation_setup::SpeechPaths,
    dictation_state::{Session, State, Target},
};
use anyhow::{Context, Result, ensure};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env,
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};
use yuekey_core::{Settings, settings_path};
use zbus::{
    blocking::{Connection, Proxy, connection::Builder},
    interface,
    message::Header,
    zvariant::{DynamicType, OwnedObjectPath, OwnedValue},
};

pub const NAME: &str = "org.quick_hk.Dictation";
pub const PATH: &str = "/org/quick_hk/Dictation";
pub const BRIDGE: &str = "org.quick_hk.RimeDictation";
pub const BRIDGE_PATH: &str = "/org/quick_hk/RimeDictation";
pub const DESKTOP: &str = "org.quick_hk.DictationDesktop";
pub const DESKTOP_PATH: &str = "/org/quick_hk/DictationDesktop";
pub const FCITX: &str = "org.quick_hk.FcitxDictation";
pub const FCITX_PATH: &str = "/org/quick_hk/FcitxDictation";

pub fn desktop_frontend() -> &'static str {
    if env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_uppercase()
        .split(':')
        .any(|s| s == "KDE")
    {
        "fcitx5"
    } else {
        "ibus"
    }
}
fn session_bus() -> Result<Connection> {
    Ok(Builder::session()?
        .method_timeout(Duration::from_secs(1))
        .build()?)
}
fn call<R: DeserializeOwned + zbus::zvariant::Type, B: serde::Serialize + DynamicType>(
    bus: &Connection,
    name: &str,
    path: &str,
    method: &str,
    args: &B,
) -> Result<R> {
    let proxy = Proxy::new(bus, name, path, name)?;
    // Do not activate desktop extensions or restart an input daemon implicitly.
    proxy
        .call_with_flags(method, zbus::proxy::MethodFlags::NoAutoStart.into(), args)?
        .context("DBus method returned no reply")
}
fn name_owner(bus: &Connection, name: &str) -> Option<String> {
    call::<String, _>(
        bus,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "GetNameOwner",
        &(name,),
    )
    .ok()
}
#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.quick_hk.Error")]
enum ServiceError {
    Unauthorized(String),
    #[zbus(error)]
    ZBus(zbus::Error),
}
#[derive(Debug)]
enum Request {
    Toggle(String),
    Cancel(String),
    Committed(String),
    Invalidated,
}
struct Service {
    sender: Sender<Request>,
    status: Arc<Mutex<String>>,
    bridge: &'static str,
}
impl Service {
    async fn authorize(
        &self,
        connection: &zbus::Connection,
        header: &Header<'_>,
    ) -> std::result::Result<(), ServiceError> {
        let proxy = zbus::fdo::DBusProxy::new(connection).await?;
        let owner = proxy
            .get_name_owner(self.bridge.try_into().unwrap())
            .await
            .ok();
        if owner.as_ref().map(|n| n.as_str()) != header.sender().map(|n| n.as_str()) {
            return Err(ServiceError::Unauthorized("Rime bridge required".into()));
        }
        Ok(())
    }
}
#[interface(name = "org.quick_hk.Dictation")]
impl Service {
    async fn toggle(
        &self,
        id: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &zbus::Connection,
    ) -> std::result::Result<(), ServiceError> {
        self.authorize(connection, &header).await?;
        let _ = self.sender.send(Request::Toggle(id.into()));
        Ok(())
    }
    async fn cancel(
        &self,
        id: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &zbus::Connection,
    ) -> std::result::Result<(), ServiceError> {
        self.authorize(connection, &header).await?;
        let _ = self.sender.send(Request::Cancel(id.into()));
        Ok(())
    }
    async fn committed(
        &self,
        id: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &zbus::Connection,
    ) -> std::result::Result<(), ServiceError> {
        self.authorize(connection, &header).await?;
        let _ = self.sender.send(Request::Committed(id.into()));
        Ok(())
    }
    fn get_status(&self) -> String {
        self.status.lock().unwrap().clone()
    }
}
struct Worker {
    child: Child,
    input: ChildStdin,
    events: Receiver<Value>,
    started: Instant,
    closed: Arc<AtomicBool>,
}
impl Worker {
    fn spawn(paths: &SpeechPaths) -> Result<Self> {
        ensure!(
            paths.status(true)?["ready"] == true,
            "Run quick-hk dictation setup to prepare the CPU models."
        );
        Self::spawn_command(&mut paths.worker_command())
    }
    fn spawn_command(command: &mut Command) -> Result<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().context("Speech worker has no input")?;
        let output = child.stdout.take().context("Speech worker has no output")?;
        let (tx, events) = mpsc::channel();
        let closed = Arc::new(AtomicBool::new(false));
        let ended = closed.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                match reader.by_ref().take(131073).read_until(b'\n', &mut line) {
                    Ok(0) | Err(_) => break,
                    _ => {
                        if line.len() > 131072 {
                            break;
                        }
                        let Ok(event) = serde_json::from_slice::<Value>(&line) else {
                            break;
                        };
                        if tx.send(event).is_err() {
                            break;
                        }
                    }
                }
            }
            ended.store(true, Ordering::Release);
        });
        Ok(Self {
            closed,
            child,
            input,
            events,
            started: Instant::now(),
        })
    }
    fn send(&mut self, event: Value) -> Result<()> {
        ensure!(
            self.child.try_wait()?.is_none(),
            "Speech worker is unavailable. Try again."
        );
        serde_json::to_writer(&mut self.input, &event)?;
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
struct Controller {
    config: std::path::PathBuf,
    bus: Connection,
    ibus: Option<Connection>,
    kde: bool,
    bridge: &'static str,
    bridge_path: &'static str,
    desktop: &'static str,
    desktop_path: &'static str,
    worker: Option<Worker>,
    ready: bool,
    session: Option<Session>,
    session_started: Instant,
    error: String,
}
impl Controller {
    fn new(bus: Connection, kde: bool) -> Self {
        Self {
            config: settings_path(),
            bus,
            ibus: None,
            kde,
            bridge: if kde { FCITX } else { BRIDGE },
            bridge_path: if kde { FCITX_PATH } else { BRIDGE_PATH },
            desktop: if kde { FCITX } else { DESKTOP },
            desktop_path: if kde { FCITX_PATH } else { DESKTOP_PATH },
            worker: None,
            ready: false,
            session: None,
            session_started: Instant::now(),
            error: String::new(),
        }
    }
    fn settings(&self) -> Result<Settings> {
        Settings::load(&self.config)
    }
    fn configure_bridge(&self) -> Result<()> {
        if self.kde && name_owner(&self.bus, self.bridge).is_some() {
            let s = self.settings()?;
            let _: bool = call(
                &self.bus,
                self.bridge,
                self.bridge_path,
                "Configure",
                &(s.dictation_enabled, s.effective_dictation_key()),
            )?;
        }
        Ok(())
    }
    fn desktop(&mut self) -> Result<Target> {
        let raw: String = call(&self.bus, self.desktop, self.desktop_path, "Snapshot", &())?;
        let snapshot: Value = serde_json::from_str(&raw)?;
        ensure!(
            snapshot["allowed"] == true,
            "Focus a text field with 港式速成 selected."
        );
        let context = if self.kde {
            snapshot["context"]
                .as_str()
                .context("Snapshot has no context")?
                .into()
        } else {
            if self.ibus.is_none() {
                let address = if let Ok(address) = env::var("IBUS_ADDRESS") {
                    address
                } else {
                    let output = crate::process::output(
                        Command::new("ibus").arg("address"),
                        Duration::from_secs(3),
                    )?;
                    ensure!(output.status.success(), "IBus is unavailable");
                    String::from_utf8(output.stdout)?.trim().to_string()
                };
                self.ibus = Some(
                    Builder::address(address.as_str())?
                        .method_timeout(Duration::from_secs(1))
                        .build()?,
                );
            }
            let path: Result<OwnedObjectPath> = call(
                self.ibus.as_ref().unwrap(),
                "org.freedesktop.IBus",
                "/org/freedesktop/IBus",
                "CurrentInputContext",
                &(),
            );
            match path {
                Ok(path) => path.to_string(),
                Err(error) => {
                    self.ibus = None;
                    return Err(error);
                }
            }
        };
        ensure!(
            !context.is_empty() && context != "/",
            "No active input-method text field."
        );
        Ok(Target {
            context,
            generation: u32::try_from(
                snapshot["generation"]
                    .as_u64()
                    .context("Snapshot has no generation")?,
            )?,
            window: u32::try_from(
                snapshot["window"]
                    .as_u64()
                    .context("Snapshot has no window")?,
            )?,
        })
    }
    fn show(&self, state: &str, level: f64, elapsed: f64) {
        let _ = call::<(), _>(
            &self.bus,
            self.desktop,
            self.desktop_path,
            "Show",
            &(state, level, elapsed),
        );
    }
    fn send(&mut self, event: Value) -> Result<()> {
        self.worker
            .as_mut()
            .context("Speech worker is unavailable. Try again.")?
            .send(event)
    }
    fn clear_bridge(&self, id: &str) {
        let _ = call::<(), _>(&self.bus, self.bridge, self.bridge_path, "Cancel", &(id,));
    }
    fn cancel(&mut self) {
        if let Some(mut s) = self.session.take() {
            s.consumed = true;
            let _ = self.send(json!({"action":"cancel","id":s.request_id}));
            self.clear_bridge(&s.request_id);
        }
        self.show("idle", 0., 0.);
    }
    fn fail(&mut self, message: &str) {
        self.error = message.into();
        self.cancel();
        if let Ok(mut notification) = Command::new("notify-send")
            .arg("粵鍵 YueKey · 語音輸入")
            .arg(message)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            std::thread::spawn(move || {
                let _ = notification.wait();
            });
        }
    }
    fn start_worker(&mut self) -> Result<()> {
        if let Some(w) = &mut self.worker
            && w.child.try_wait()?.is_none()
        {
            return Ok(());
        }
        self.worker = None;
        self.ready = false;
        self.worker = Some(Worker::spawn(&SpeechPaths::from_env())?);
        Ok(())
    }
    fn start_recording(&mut self) -> Result<()> {
        let Some(s) = self.session.as_ref() else {
            return Ok(());
        };
        let target = s.target.clone();
        let id = s.request_id.clone();
        if self.desktop()? != target {
            self.cancel();
            return Ok(());
        }
        let settings = self.settings()?;
        if !settings.dictation_enabled {
            self.cancel();
            return Ok(());
        }
        self.send(json!({"action":"start","id":id,"microphone":settings.dictation_microphone,"punctuation":settings.dictation_punctuation}))
    }
    fn toggle(&mut self, id: String) -> Result<()> {
        if let Some(s) = &mut self.session
            && s.request_id == id
        {
            match s.state {
                State::Recording => {
                    s.state = State::Finishing;
                    self.show("finishing", 0., 0.);
                    self.send(json!({"action":"stop","id":id}))?;
                }
                State::Preparing => self.cancel(),
                _ => {}
            }
            return Ok(());
        }
        self.cancel();
        if !self.settings()?.dictation_enabled {
            self.clear_bridge(&id);
            return Ok(());
        }
        let target = self.desktop()?;
        self.session = Some(Session::new(id, target));
        self.session_started = Instant::now();
        self.error.clear();
        self.show("preparing", 0., 0.);
        self.start_worker()?;
        if self.ready {
            self.start_recording()?;
        }
        Ok(())
    }
    fn event(&mut self, event: Value) -> Result<()> {
        let kind = event["event"].as_str().unwrap_or_default();
        if kind == "ready" {
            self.ready = true;
            if self.session.is_some() {
                self.start_recording()?;
            }
            return Ok(());
        }
        let Some(id) = event["id"].as_str() else {
            return Ok(());
        };
        if !self.session.as_ref().is_some_and(|s| s.request_id == id) {
            return Ok(());
        }
        match kind {
            "error" => self.fail(event["message"].as_str().unwrap_or("Dictation failed.")),
            "recording" => {
                self.session.as_mut().unwrap().state = State::Recording;
                self.show("recording", 0., 0.);
            }
            "level" => self.show(
                self.session.as_ref().unwrap().state.as_str(),
                event["level"].as_f64().unwrap_or_default(),
                event["elapsed"].as_f64().unwrap_or_default(),
            ),
            "finishing" => {
                self.session.as_mut().unwrap().state = State::Finishing;
                self.show("finishing", 0., 0.);
            }
            "result" => {
                let target = self.desktop()?;
                let text = event["text"].as_str().unwrap_or_default();
                if text.is_empty() || !self.session.as_mut().unwrap().consume(id, &target) {
                    self.cancel();
                    return Ok(());
                }
                let accepted: bool = call(
                    &self.bus,
                    self.bridge,
                    self.bridge_path,
                    "QueueResult",
                    &(id, text),
                )?;
                if self.kde {
                    self.cancel();
                    if !accepted {
                        self.error = "Input field changed; no text was inserted.".into();
                    }
                    return Ok(());
                }
                if !accepted || self.desktop()? != target {
                    self.cancel();
                    return Ok(());
                }
                self.session.as_mut().unwrap().state = State::Committing;
                self.session_started = Instant::now();
                let sent: bool = call(
                    &self.bus,
                    DESKTOP,
                    DESKTOP_PATH,
                    "Wake",
                    &(target.generation, target.window, target.context),
                )?;
                if !sent {
                    self.cancel();
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn tick(&mut self) -> Result<bool> {
        self.configure_bridge()?;
        if !self.settings()?.dictation_enabled {
            self.cancel();
            self.worker = None;
            return Ok(false);
        }
        if let Some(s) = self.session.as_ref() {
            let target = s.target.clone();
            let limit = if s.state == State::Committing { 5 } else { 180 };
            if self.desktop()? != target
                || self.session_started.elapsed() > Duration::from_secs(limit)
            {
                self.cancel();
            }
        }
        if self
            .worker
            .as_ref()
            .is_some_and(|w| !self.ready && w.started.elapsed() > Duration::from_secs(30))
        {
            self.worker = None;
            self.ready = false;
            self.fail("CPU models took too long to start. Check dictation setup.");
        }
        let events: Vec<_> = self
            .worker
            .as_ref()
            .map(|w| w.events.try_iter().collect())
            .unwrap_or_default();
        for event in events {
            if self.event(event).is_err() {
                self.fail("Dictation stopped because the text field or input service changed.");
            }
        }
        if let Some(w) = &mut self.worker
            && (w.child.try_wait()?.is_some() || w.closed.load(Ordering::Acquire))
        {
            self.worker = None;
            self.ready = false;
            if self.session.is_some() {
                self.fail("Speech worker stopped. Double-tap Ctrl to try again.");
            }
        }
        Ok(true)
    }
    fn status(&self) -> String {
        json!({"ready":self.ready,"state":self.session.as_ref().map(|s|s.state.as_str()).unwrap_or("idle"),"provider":"cpu","frontend":if self.kde{"fcitx5"}else{"ibus"},"error":self.error,"desktop_ready":name_owner(&self.bus,self.desktop).is_some(),"rime_ready":name_owner(&self.bus,self.bridge).is_some()}).to_string()
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        self.cancel();
        self.worker = None;
    }
}
pub fn serve(frontend: &str) -> Result<()> {
    let frontend = if frontend == "auto" {
        desktop_frontend()
    } else {
        frontend
    };
    ensure!(
        frontend == "ibus" || frontend == "fcitx5",
        "Unsupported dictation frontend"
    );
    let kde = frontend == "fcitx5";
    let (sender, requests) = mpsc::channel();
    let status = Arc::new(Mutex::new(
        json!({"ready":false,"state":"idle","provider":"cpu","frontend":frontend}).to_string(),
    ));
    let bus = Builder::session()?
        .method_timeout(Duration::from_secs(1))
        .name(NAME)?
        .serve_at(
            PATH,
            Service {
                sender: sender.clone(),
                status: status.clone(),
                bridge: if kde { FCITX } else { BRIDGE },
            },
        )?
        .build()?;
    let mut controller = Controller::new(bus.clone(), kde);
    // Subscribe before recording so even a focus change that returns to the same field cancels.
    let watch_bus = bus.clone();
    let watch_name = controller.desktop;
    let watch_path = controller.desktop_path;
    std::thread::spawn(move || {
        if let Ok(proxy) = Proxy::new(&watch_bus, watch_name, watch_path, watch_name)
            && let Ok(mut stream) = proxy.receive_signal("Invalidated")
        {
            for _ in &mut stream {
                if sender.send(Request::Invalidated).is_err() {
                    break;
                }
            }
        }
    });
    controller.configure_bridge().ok();
    if controller.settings()?.dictation_enabled
        && SpeechPaths::from_env().status(false)?["ready"] == true
        && controller.start_worker().is_err()
    {
        controller.fail("Could not load CPU speech models. Run quick-hk dictation setup.");
    }
    let stopped = Arc::new(AtomicBool::new(false));
    signal_hook::flag::register(signal_hook::consts::SIGINT, stopped.clone())?;
    signal_hook::flag::register(signal_hook::consts::SIGTERM, stopped.clone())?;
    while !stopped.load(Ordering::Relaxed) {
        if name_owner(&bus, NAME).as_deref() != bus.unique_name().map(|n| n.as_str()) {
            break;
        }
        for request in requests.try_iter() {
            match request {
                Request::Toggle(id) => {
                    if controller.toggle(id.clone()).is_err() {
                        controller.clear_bridge(&id);
                        let error = if kde {
                            "Dictation is unavailable. Check quick-hk dictation status and restart Fcitx5."
                        } else {
                            "Dictation is unavailable. Check quick-hk dictation status and enable YueKey Dictation in Extensions."
                        };
                        controller.fail(error);
                    }
                }
                Request::Cancel(id) => {
                    if controller
                        .session
                        .as_ref()
                        .is_some_and(|s| s.request_id == id)
                    {
                        controller.cancel();
                    }
                }
                Request::Committed(id) => {
                    if controller
                        .session
                        .as_ref()
                        .is_some_and(|s| s.request_id == id && s.state == State::Committing)
                    {
                        controller.cancel();
                    }
                }
                Request::Invalidated => controller.cancel(),
            }
        }
        match controller.tick() {
            Ok(false) => break,
            Err(_) => controller.cancel(),
            _ => {}
        }
        *status.lock().unwrap() = controller.status();
        std::thread::sleep(Duration::from_millis(150));
    }
    drop(controller);
    let _ = bus.close();
    Ok(())
}
pub fn live_status() -> Value {
    match session_bus().and_then(|bus| {
        let raw: String = call(&bus, NAME, PATH, "GetStatus", &())?;
        Ok(serde_json::from_str(&raw)?)
    }) {
        Ok(v) => v,
        Err(_) => json!({"ready":false,"state":"not running"}),
    }
}
pub fn gnome_extension_status() -> Value {
    fn inspect() -> Result<Value> {
        let bus = session_bus()?;
        let info: HashMap<String, OwnedValue> = Proxy::new(
            &bus,
            "org.gnome.Shell",
            "/org/gnome/Shell",
            "org.gnome.Shell.Extensions",
        )?
        .call_with_flags(
            "GetExtensionInfo",
            zbus::proxy::MethodFlags::NoAutoStart.into(),
            &(crate::deployment::DICTATION_EXTENSION_UUID,),
        )?
        .context("No extension reply")?;
        let path = <&str>::try_from(info.get("path").context("No extension path")?)?;
        let value = info.get("version").context("No extension version")?;
        let loaded = u64::try_from(value)
            .ok()
            .or_else(|| u32::try_from(value).ok().map(u64::from))
            .or_else(|| {
                i32::try_from(value)
                    .ok()
                    .and_then(|n| u64::try_from(n).ok())
            })
            .or_else(|| {
                f64::try_from(value)
                    .ok()
                    .filter(|n| n.is_finite() && *n >= 0.0)
                    .map(|n| n as u64)
            })
            .or_else(|| <&str>::try_from(value).ok().and_then(|s| s.parse().ok()))
            .context("Invalid extension version")?;
        let metadata: Value = serde_json::from_slice(&std::fs::read(
            std::path::Path::new(path).join("metadata.json"),
        )?)?;
        let installed = metadata["version"]
            .as_u64()
            .context("No installed version")?;
        Ok(
            json!({"loaded_version":loaded,"installed_version":installed,"update_pending":installed>loaded}),
        )
    }
    inspect().unwrap_or_else(|_| json!({}))
}
#[cfg(test)]
mod tests {
    use super::*;
    use zbus::blocking::connection::Builder;
    struct PrivateBus(Child, String);
    impl PrivateBus {
        fn new() -> Self {
            let mut child = Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--print-address=1"])
                .stdout(Stdio::piped())
                .stderr(Stdio::inherit())
                .spawn()
                .unwrap();
            let mut address = String::new();
            BufReader::new(child.stdout.take().unwrap())
                .read_line(&mut address)
                .unwrap();
            assert!(!address.trim().is_empty(), "dbus-daemon failed to start");
            Self(child, address.trim().into())
        }
        fn connect(&self) -> Connection {
            Builder::address(self.1.as_str())
                .unwrap()
                .method_timeout(Duration::from_secs(2))
                .build()
                .unwrap()
        }
    }
    impl Drop for PrivateBus {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    struct FakeBridge {
        snapshot: Arc<Mutex<Value>>,
        commits: Arc<Mutex<Vec<String>>>,
    }
    #[interface(name = "org.quick_hk.FcitxDictation")]
    impl FakeBridge {
        fn snapshot(&self) -> String {
            self.snapshot.lock().unwrap().to_string()
        }
        fn queue_result(&self, _id: &str, text: &str) -> bool {
            self.commits.lock().unwrap().push(text.into());
            true
        }
        fn cancel(&self, _id: &str) {}
        fn show(&self, _state: &str, _level: f64, _elapsed: f64) {}
        fn configure(&self, _enabled: bool, _key: &str) -> bool {
            true
        }
    }
    #[test]
    fn only_the_current_bridge_owner_can_control_dictation() {
        let private = PrivateBus::new();
        let (tx, rx) = mpsc::channel();
        let service = Builder::address(private.1.as_str())
            .unwrap()
            .name(NAME)
            .unwrap()
            .serve_at(
                PATH,
                Service {
                    sender: tx,
                    status: Arc::new(Mutex::new("{}".into())),
                    bridge: FCITX,
                },
            )
            .unwrap()
            .build()
            .unwrap();
        let stranger = private.connect();
        assert!(call::<(), _>(&stranger, NAME, PATH, "Toggle", &("id",)).is_err());
        assert!(rx.try_recv().is_err());
        let owner = Builder::address(private.1.as_str())
            .unwrap()
            .name(FCITX)
            .unwrap()
            .build()
            .unwrap();
        call::<(), _>(&owner, NAME, PATH, "Toggle", &("id",)).unwrap();
        assert!(
            matches!(rx.recv_timeout(Duration::from_secs(2)).unwrap(),Request::Toggle(id)if id=="id")
        );
        owner.release_name(FCITX).unwrap();
        assert!(call::<(), _>(&owner, NAME, PATH, "Toggle", &("id",)).is_err());
        let _: String = call(&stranger, NAME, PATH, "GetStatus", &()).unwrap();
        drop(service);
    }
    #[test]
    fn worker_result_is_committed_once_only_to_the_same_snapshot() {
        let private = PrivateBus::new();
        let snapshot = Arc::new(Mutex::new(
            json!({"allowed":true,"context":"/field","generation":1,"window":2}),
        ));
        let commits = Arc::new(Mutex::new(Vec::new()));
        let _bridge = Builder::address(private.1.as_str())
            .unwrap()
            .name(FCITX)
            .unwrap()
            .serve_at(
                FCITX_PATH,
                FakeBridge {
                    snapshot: snapshot.clone(),
                    commits: commits.clone(),
                },
            )
            .unwrap()
            .build()
            .unwrap();
        let mut controller = Controller::new(private.connect(), true);
        let target = controller.desktop().unwrap();
        let mut session = Session::new("first".into(), target.clone());
        session.state = State::Finishing;
        controller.session = Some(session);
        controller
            .event(json!({"event":"result","id":"stale","text":"wrong"}))
            .unwrap();
        assert!(commits.lock().unwrap().is_empty());
        controller
            .event(json!({"event":"result","id":"first","text":"我，𨋢"}))
            .unwrap();
        controller
            .event(json!({"event":"result","id":"first","text":"duplicate"}))
            .unwrap();
        assert_eq!(*commits.lock().unwrap(), ["我，𨋢"]);
        let mut session = Session::new("second".into(), target);
        session.state = State::Finishing;
        controller.session = Some(session);
        snapshot.lock().unwrap()["generation"] = 2.into();
        controller
            .event(json!({"event":"result","id":"second","text":"old field"}))
            .unwrap();
        assert!(controller.session.is_none());
        assert_eq!(commits.lock().unwrap().len(), 1);
    }
    #[test]
    fn production_controller_drives_worker_start_stop_and_exactly_once_commit() {
        let private = PrivateBus::new();
        let snapshot = Arc::new(Mutex::new(
            json!({"allowed":true,"context":"/field","generation":1,"window":2}),
        ));
        let commits = Arc::new(Mutex::new(Vec::new()));
        let _bridge = Builder::address(private.1.as_str())
            .unwrap()
            .name(FCITX)
            .unwrap()
            .serve_at(
                FCITX_PATH,
                FakeBridge {
                    snapshot,
                    commits: commits.clone(),
                },
            )
            .unwrap()
            .build()
            .unwrap();
        let temp = tempfile::tempdir().unwrap();
        let config = temp.path().join("settings.toml");
        Settings {
            dictation_enabled: true,
            ..Settings::default()
        }
        .save(&config)
        .unwrap();
        let script = r#"echo '{"event":"ready"}'
while IFS= read -r line; do
case "$line" in
*start*) echo '{"event":"recording","id":"request"}' ;;
*stop*) echo '{"event":"finishing","id":"request"}'; echo '{"event":"result","id":"request","text":"廣東話，測試。"}' ;;
esac
done"#;
        let mut controller = Controller::new(private.connect(), true);
        controller.config = config;
        controller.worker =
            Some(Worker::spawn_command(Command::new("/bin/sh").arg("-c").arg(script)).unwrap());
        let ready = controller
            .worker
            .as_ref()
            .unwrap()
            .events
            .recv_timeout(Duration::from_secs(2))
            .unwrap();
        controller.event(ready).unwrap();
        controller.toggle("request".into()).unwrap();
        let recording = controller
            .worker
            .as_ref()
            .unwrap()
            .events
            .recv_timeout(Duration::from_secs(2))
            .unwrap();
        controller.event(recording).unwrap();
        assert_eq!(controller.session.as_ref().unwrap().state, State::Recording);
        controller.toggle("request".into()).unwrap();
        for _ in 0..2 {
            let event = controller
                .worker
                .as_ref()
                .unwrap()
                .events
                .recv_timeout(Duration::from_secs(2))
                .unwrap();
            controller.event(event).unwrap();
        }
        assert!(controller.session.is_none());
        assert_eq!(*commits.lock().unwrap(), ["廣東話，測試。"]);
    }
    struct GnomeDesktop {
        wakes: Arc<Mutex<Vec<(u32, u32, String)>>>,
    }
    #[interface(name = "org.quick_hk.DictationDesktop")]
    impl GnomeDesktop {
        fn snapshot(&self) -> String {
            json!({"allowed":true,"generation":7,"window":42}).to_string()
        }
        fn show(&self, _state: &str, _level: f64, _elapsed: f64) {}
        fn wake(&self, generation: u32, window: u32, context: &str) -> bool {
            self.wakes
                .lock()
                .unwrap()
                .push((generation, window, context.into()));
            true
        }
    }
    struct IbusContext;
    #[interface(name = "org.freedesktop.IBus")]
    impl IbusContext {
        fn current_input_context(&self) -> OwnedObjectPath {
            "/field".try_into().unwrap()
        }
    }
    struct NativeBridge;
    #[interface(name = "org.quick_hk.RimeDictation")]
    impl NativeBridge {
        fn queue_result(&self, _id: &str, _text: &str) -> bool {
            true
        }
        fn cancel(&self, _id: &str) {}
    }
    #[test]
    fn ibus_result_waits_for_matching_desktop_wake_and_recovers_bus_loss() {
        let private = PrivateBus::new();
        let wakes = Arc::new(Mutex::new(Vec::new()));
        let provider = Builder::address(private.1.as_str())
            .unwrap()
            .name(DESKTOP)
            .unwrap()
            .name(BRIDGE)
            .unwrap()
            .name("org.freedesktop.IBus")
            .unwrap()
            .serve_at(
                DESKTOP_PATH,
                GnomeDesktop {
                    wakes: wakes.clone(),
                },
            )
            .unwrap()
            .serve_at(BRIDGE_PATH, NativeBridge)
            .unwrap()
            .serve_at("/org/freedesktop/IBus", IbusContext)
            .unwrap()
            .build()
            .unwrap();
        let mut controller = Controller::new(private.connect(), false);
        controller.ibus = Some(private.connect());
        let target = controller.desktop().unwrap();
        assert_eq!(target.context, "/field");
        let mut session = Session::new("request".into(), target);
        session.state = State::Finishing;
        controller.session = Some(session);
        controller
            .event(json!({"event":"result","id":"request","text":"我，𨋢"}))
            .unwrap();
        assert_eq!(
            controller.session.as_ref().unwrap().state,
            State::Committing
        );
        assert!(controller.session.as_ref().unwrap().consumed);
        assert_eq!(*wakes.lock().unwrap(), [(7, 42, "/field".into())]);
        provider.release_name("org.freedesktop.IBus").unwrap();
        assert!(controller.desktop().is_err());
        assert!(controller.ibus.is_none());
    }
}
