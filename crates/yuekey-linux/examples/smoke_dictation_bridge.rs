mod common;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Write},
    process::{ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};
use yuekey_linux::dictation_service::{BRIDGE, BRIDGE_PATH, NAME, PATH};
use zbus::{
    blocking::{Connection, connection::Builder},
    interface,
};
struct Controller(Sender<(String, String)>);
#[interface(name = "org.quick_hk.Dictation")]
impl Controller {
    fn toggle(&self, id: &str) {
        let _ = self.0.send(("Toggle".into(), id.into()));
    }
    fn cancel(&self, id: &str) {
        let _ = self.0.send(("Cancel".into(), id.into()));
    }
    fn committed(&self, id: &str) {
        let _ = self.0.send(("Committed".into(), id.into()));
    }
}
struct Probe {
    child: common::Daemon,
    input: ChildStdin,
    lines: Receiver<String>,
}
impl Probe {
    fn send(&mut self, command: &str) -> Result<Value> {
        writeln!(self.input, "{command}")?;
        self.input.flush()?;
        let line = self
            .lines
            .recv_timeout(Duration::from_secs(5))
            .context("Rime probe did not reply")?;
        Ok(serde_json::from_str(&line)?)
    }
    fn key(&mut self, sym: u32, mods: u32) -> Result<Value> {
        self.send(&format!("key {sym} {mods}"))
    }
}
fn drain(rx: &Receiver<(String, String)>, requests: &mut Vec<String>, commits: &mut Vec<String>) {
    std::thread::sleep(Duration::from_millis(60));
    for (kind, id) in rx.try_iter() {
        if kind == "Toggle" {
            requests.push(id);
        } else if kind == "Committed" {
            commits.push(id);
        }
    }
}
fn double(
    p: &mut Probe,
    rx: &Receiver<(String, String)>,
    requests: &mut Vec<String>,
    commits: &mut Vec<String>,
) -> Result<String> {
    let before = requests.len();
    for _ in 0..2 {
        p.key(0xffe3, 0)?;
        p.key(0xffe3, 1 << 30)?;
    }
    drain(rx, requests, commits);
    ensure!(
        requests.len() == before + 1,
        "Double Ctrl not detected: {requests:?}"
    );
    Ok(requests.last().unwrap().clone())
}
fn queue(bus: &Connection, id: &str, text: &str) -> Result<bool> {
    common::call(bus, BRIDGE, BRIDGE_PATH, BRIDGE, "QueueResult", &(id, text))
}
fn main() -> Result<()> {
    common::require_isolated()?;
    let (tx, rx) = mpsc::channel();
    let bus = Builder::session()?
        .method_timeout(Duration::from_secs(2))
        .name(NAME)?
        .serve_at(PATH, Controller(tx))?
        .build()?;
    let root = common::root();
    let native = std::env::var_os("QUICK_HK_NATIVE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("build/native"));
    let shared = std::env::var_os("QUICK_HK_RIME_SHARED_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "/usr/share/rime-data".into());
    let temp = tempfile::tempdir()?;
    let stage = temp.path();
    common::copy_tree(&root.join("build/data"), stage)?;
    std::fs::write(
        stage.join("default.custom.yaml"),
        "patch:\n  schema_list:\n    - schema: quick_hk\n",
    )?;
    std::fs::write(
        stage.join("quick_hk.custom.yaml"),
        "patch:\n  engine/processors/@before 0: quick_hk_dictation\n  quick_hk/dictation_enabled: true\n  quick_hk/dictation_key: Control_L\n",
    )?;
    common::run(
        Command::new(native.join("quick-hk-deployer"))
            .arg("--build")
            .arg(stage)
            .arg(&shared)
            .arg(stage.join("build"))
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    )?;
    let mut child = common::Daemon::spawn(
        Command::new(native.join("quick-hk-probe"))
            .arg(stage)
            .arg(&shared)
            .arg(native.join("librime-quick-hk-predict.so"))
            .arg(native.join("librime-quick-hk-dictation.so"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit()),
    )?;
    let input = child.0.stdin.take().unwrap();
    let out = child.0.stdout.take().unwrap();
    let (tx, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(out)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut p = Probe {
        child,
        input,
        lines,
    };
    let (mut requests, mut commits) = (Vec::new(), Vec::new());
    p.send("option prediction 0")?;
    drain(&rx, &mut requests, &mut commits);
    let id = double(&mut p, &rx, &mut requests, &mut commits)?;
    ensure!(
        double(&mut p, &rx, &mut requests, &mut commits)? == id,
        "Stop changed request"
    );
    ensure!(!queue(&bus, "stale", "wrong")?, "Stale request accepted");
    ensure!(
        queue(&bus, &id, "我哋喺呢度測試。")?,
        "Valid result rejected"
    );
    ensure!(!queue(&bus, &id, "duplicate")?, "Duplicate accepted");
    ensure!(
        p.key(0xffe4, 0)?["commit"] == "我哋喺呢度測試。",
        "Unicode commit failed"
    );
    drain(&rx, &mut requests, &mut commits);
    ensure!(commits == [id], "Matching commit not acknowledged");
    ensure!(p.key(0xffe4, 0)?["commit"] == "", "Duplicate commit");
    let id = double(&mut p, &rx, &mut requests, &mut commits)?;
    ensure!(queue(&bus, &id, "must not appear")?, "Queue rejected");
    p.send("clear")?;
    ensure!(
        p.key(0xffe4, 0)?["commit"] == "",
        "Reset inserted stale text"
    );
    ensure!(
        !queue(&bus, &id, "stale after reset")?,
        "Reset retained target"
    );
    let id = double(&mut p, &rx, &mut requests, &mut commits)?;
    p.key(0xff1b, 0)?;
    ensure!(
        !queue(&bus, &id, "stale after Escape")?,
        "Escape retained target"
    );
    let count = requests.len();
    p.key(0xffe3, 0)?;
    p.key('c' as u32, 4)?;
    p.key(0xffe3, 1 << 30)?;
    p.key(0xffe3, 0)?;
    p.key(0xffe3, 1 << 30)?;
    drain(&rx, &mut requests, &mut commits);
    ensure!(requests.len() == count, "Ctrl+C triggered recording");
    p.send("option ascii_mode 1")?;
    for _ in 0..2 {
        p.key(0xffe3, 0)?;
        p.key(0xffe3, 1 << 30)?;
    }
    drain(&rx, &mut requests, &mut commits);
    ensure!(requests.len() == count, "English mode triggered recording");
    p.send("quit").ok();
    let _ = p.child.0.wait();
    println!(
        "PASS native bridge: double Ctrl, stop, Unicode commit once, stale IDs, reset/focus, Escape, Ctrl+C, English mode"
    );
    Ok(())
}
