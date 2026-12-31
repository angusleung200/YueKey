#![allow(dead_code)]
use anyhow::{Context, Result, ensure};
use std::{
    env,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::DynamicType,
};
pub fn require_isolated() -> Result<()> {
    ensure!(
        env::var("QUICK_HK_ISOLATED_BUS").as_deref() == Ok("1")
            && env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some(),
        "Run only with QUICK_HK_ISOLATED_BUS=1 dbus-run-session -- this-example"
    );
    Ok(())
}
pub fn require_container() -> Result<()> {
    ensure!(
        Path::new("/.dockerenv").exists() && env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some(),
        "Run only in a disposable Docker container with dbus-run-session"
    );
    Ok(())
}
pub fn root() -> PathBuf {
    env::var_os("YUEKEY_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}
pub fn run(c: &mut Command) -> Result<()> {
    let status = c
        .status()
        .with_context(|| format!("Starting {:?}", c.get_program()))?;
    ensure!(
        status.success(),
        "Command {:?} failed ({status})",
        c.get_program()
    );
    Ok(())
}
pub struct Daemon(pub Child);
impl Daemon {
    pub fn spawn(c: &mut Command) -> Result<Self> {
        Ok(Self(c.spawn()?))
    }
}
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
pub fn bus() -> Result<Connection> {
    Ok(zbus::blocking::connection::Builder::session()?
        .method_timeout(Duration::from_secs(10))
        .build()?)
}
pub fn call<
    R: serde::de::DeserializeOwned + zbus::zvariant::Type,
    B: serde::Serialize + DynamicType,
>(
    bus: &Connection,
    name: &str,
    path: &str,
    interface: &str,
    method: &str,
    args: &B,
) -> Result<R> {
    Proxy::new(bus, name, path, interface)?
        .call_with_flags(method, zbus::proxy::MethodFlags::NoAutoStart.into(), args)?
        .context("No method reply")
}
pub fn signal_receiver(
    bus: &Connection,
    name: &str,
    path: &str,
    interface: &str,
) -> Result<Receiver<zbus::Message>> {
    let proxy = Proxy::new_owned(
        bus.clone(),
        name.to_string(),
        path.to_string(),
        interface.to_string(),
    )?;
    let mut signals = proxy.receive_all_signals()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for signal in &mut signals {
            if tx.send(signal).is_err() {
                break;
            }
        }
    });
    Ok(rx)
}
pub fn drain(
    rx: &Receiver<zbus::Message>,
    duration: Duration,
    mut visit: impl FnMut(zbus::Message),
) {
    let start = Instant::now();
    while start.elapsed() < duration {
        match rx.recv_timeout(duration.saturating_sub(start.elapsed())) {
            Ok(m) => visit(m),
            Err(_) => break,
        }
    }
}
pub fn copy_tree(source: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    for entry in std::fs::read_dir(source)? {
        let e = entry?;
        if e.path().is_dir() {
            copy_tree(&e.path(), &dest.join(e.file_name()))?;
        } else {
            std::fs::copy(e.path(), dest.join(e.file_name()))?;
        }
    }
    Ok(())
}
