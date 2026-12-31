#![cfg(target_os = "linux")]

use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use yuekey_core::configure_schema_list;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_owned()
}
fn shared() -> PathBuf {
    std::env::var_os("QUICK_HK_RIME_SHARED_DIR")
        .map_or_else(|| "/usr/share/rime-data".into(), Into::into)
}
fn compile(profile: &Path) {
    let result = Command::new(root().join("build/native/quick-hk-deployer"))
        .arg("--build")
        .arg(profile)
        .arg(shared())
        .arg(profile.join("build"))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
fn seed() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path();
    duplicate(&root().join("build/data"), dest);
    let default = dest.join("default.custom.yaml");
    fs::write(&default, configure_schema_list(None, &default).unwrap()).unwrap();
    compile(dest);
    let compiled: Value =
        serde_yaml_ng::from_slice(&fs::read(dest.join("build/default.yaml")).unwrap()).unwrap();
    assert_eq!(
        compiled["schema_list"],
        serde_json::json!([{"schema":"quick_hk"}])
    );
    dir
}
fn duplicate(from: &Path, to: &Path) {
    for entry in walkdir::WalkDir::new(from) {
        let e = entry.unwrap();
        let target = to.join(e.path().strip_prefix(from).unwrap());
        if e.file_type().is_dir() {
            fs::create_dir_all(target).unwrap();
        } else {
            fs::copy(e.path(), target).unwrap();
        }
    }
}
struct Probe {
    child: Child,
    output: BufReader<std::process::ChildStdout>,
}
impl Probe {
    fn new(profile: &Path) -> Self {
        let native = root().join("build/native");
        let mut child = Command::new(native.join("quick-hk-probe"))
            .arg(profile)
            .arg(shared())
            .arg(native.join("librime-quick-hk-predict.so"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self { child, output }
    }
    fn send(&mut self, cmd: &str) -> Value {
        writeln!(self.child.stdin.as_mut().unwrap(), "{cmd}").unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line)
            .unwrap_or_else(|_| panic!("No valid response for {cmd}: {line}"))
    }
}
impl Drop for Probe {
    fn drop(&mut self) {
        self.child.stdin.take();
        let _ = self.child.wait();
    }
}

#[test]
#[ignore = "requires make prediction"]
fn replay_legacy_engine_sessions() {
    let seed = seed();
    let mut count = 0;
    for line in include_str!("engine.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let profile = tempfile::tempdir().unwrap();
        duplicate(seed.path(), profile.path());
        for session in case["sessions"].as_array().unwrap() {
            for name in ["user.yaml", "quick_hk.custom.yaml"] {
                if let Some(text) = session[name].as_str() {
                    fs::write(profile.path().join(name), text).unwrap();
                    if name == "quick_hk.custom.yaml" {
                        compile(profile.path());
                    }
                }
            }
            let mut probe = Probe::new(profile.path());
            for step in session["steps"].as_array().unwrap() {
                let got = probe.send(step[0].as_str().unwrap());
                for (key, expected) in step[1].as_object().unwrap() {
                    assert_eq!(&got[key], expected, "{} {}: {key}", case["name"], step[0]);
                }
            }
        }
        count += 1;
    }
    assert_eq!(count, 59);
}

#[test]
#[ignore = "requires make prediction"]
fn warm_two_key_latency() {
    let dir = seed();
    let mut p = Probe::new(dir.path());
    p.send("option prediction 0");
    let mut elapsed = Vec::new();
    for _ in 0..100 {
        p.send("clear");
        let start = Instant::now();
        p.send("key 114 0");
        let result = p.send("key 117 0");
        elapsed.push(start.elapsed());
        assert_eq!(result["input"], "ru");
        assert!(!result["candidates"].as_array().unwrap().is_empty());
    }
    elapsed.sort();
    let p95 = (elapsed[94] + elapsed[95] * 19) / 20;
    assert!(p95 < Duration::from_millis(20), "Warm two-key p95 {p95:?}");
}
