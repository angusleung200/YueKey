//! Explicit opt-in checks using pinned public models. No live audio is opened.
use std::{path::PathBuf, process::Command};
fn paths() -> (PathBuf, PathBuf) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build");
    (root.join("speech-models"), root.join("public-yue-test.wav"))
}
#[test]
#[ignore = "requires staged native runtime and pinned public models; never opens a microphone"]
fn cpu_silence_and_public_cantonese_fixture() {
    let (models, wav) = paths();
    let exe = env!("CARGO_BIN_EXE_yuekey-speech");
    let check = Command::new(exe)
        .arg("--models")
        .arg(&models)
        .arg("--check")
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&check.stdout).unwrap();
    assert_eq!(report["provider"], "cpu");
    assert_eq!(report["ready"], true);
    let result = Command::new(exe)
        .arg("--models")
        .arg(models)
        .arg("--wav")
        .arg(wav)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["provider"], "cpu");
    assert!(
        report["text"].as_str().unwrap().contains("企鵝"),
        "{report}"
    );
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires staged native runtime/models; capture is a fake sleeping process, never a microphone"]
fn worker_cancellation_and_eof_close_fake_capture() {
    use std::{
        fs,
        io::{BufRead, BufReader, Write},
        os::unix::fs::PermissionsExt,
        process::Stdio,
        sync::mpsc,
        thread,
        time::Duration,
    };
    let (models, _) = paths();
    let temporary =
        std::env::temp_dir().join(format!("yuekey-fake-capture-{}", std::process::id()));
    fs::create_dir_all(&temporary).unwrap();
    let recorder = temporary.join("pw-record");
    fs::write(&recorder, "#!/bin/sh\nexec /bin/sleep 30\n").unwrap();
    fs::set_permissions(&recorder, fs::Permissions::from_mode(0o755)).unwrap();
    let mut worker = Command::new(env!("CARGO_BIN_EXE_yuekey-speech"))
        .arg("--models")
        .arg(models)
        .arg("--worker")
        .env("PATH", &temporary)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let output = worker.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(output).lines() {
            let _ = tx.send(serde_json::from_str::<serde_json::Value>(&line.unwrap()).unwrap());
        }
    });
    let receive = || {
        rx.recv_timeout(Duration::from_secs(15))
            .expect("worker event timeout")
    };
    assert_eq!(receive()["event"], "ready");
    let mut input = worker.stdin.take().unwrap();
    writeln!(input, "{{\"action\":\"start\",\"id\":\"cancelled\"}}").unwrap();
    input.flush().unwrap();
    assert_eq!(receive()["event"], "recording");
    writeln!(input, "{{\"action\":\"cancel\",\"id\":\"cancelled\"}}").unwrap();
    input.flush().unwrap();
    thread::sleep(Duration::from_millis(200));
    writeln!(input, "{{\"action\":\"start\",\"id\":\"next\"}}").unwrap();
    input.flush().unwrap();
    let event = receive();
    assert_eq!(event["event"], "recording", "{event}");
    assert_eq!(event["id"], "next");
    drop(input);
    for _ in 0..100 {
        if let Some(status) = worker.try_wait().unwrap() {
            assert!(status.success());
            fs::remove_dir_all(temporary).unwrap();
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    worker.kill().unwrap();
    let _ = worker.wait();
    let _ = fs::remove_dir_all(temporary);
    panic!("Worker did not cancel recording on EOF");
}
