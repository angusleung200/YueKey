use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};
static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "yuekey-download-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn server(reply: &'static [u8]) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/model", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let (mut client, _) = listener.accept().unwrap();
        client
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        let mut request = Vec::new();
        let mut byte = [0];
        while client.read_exact(&mut byte).is_ok() {
            request.push(byte[0]);
            if request.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        client.write_all(reply).unwrap();
        String::from_utf8(request).unwrap()
    });
    (url, handle)
}
#[test]
fn resumes_verified_partial_and_reuses_completed_download() {
    let tmp = Temp::new();
    let target = tmp.0.join("model");
    fs::write(tmp.0.join("model.part"), b"abc").unwrap();
    let(url,handle)=server(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-5/6\r\nContent-Length: 3\r\nConnection: close\r\n\r\ndef");
    yuekey_speech::download(&url, &target, &hash(b"abcdef")).unwrap();
    assert!(
        handle
            .join()
            .unwrap()
            .to_lowercase()
            .contains("range: bytes=3-")
    );
    assert_eq!(fs::read(&target).unwrap(), b"abcdef");
    yuekey_speech::download("http://127.0.0.1:1/unreachable", &target, &hash(b"abcdef")).unwrap();
}
#[test]
fn checksum_failure_preserves_existing_file() {
    let tmp = Temp::new();
    let target = tmp.0.join("model");
    fs::write(&target, b"existing").unwrap();
    let (url, handle) =
        server(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nbad");
    assert!(
        yuekey_speech::download(&url, &target, &hash(b"new expected"))
            .unwrap_err()
            .to_string()
            .contains("Checksum mismatch")
    );
    handle.join().unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"existing");
    assert!(!tmp.0.join("model.part").exists());
}
#[test]
fn rejects_incorrect_resumed_range() {
    let tmp = Temp::new();
    let target = tmp.0.join("model");
    fs::write(tmp.0.join("model.part"), b"abc").unwrap();
    let(url,handle)=server(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 2-5/6\r\nContent-Length: 3\r\nConnection: close\r\n\r\ndef");
    assert!(
        yuekey_speech::download(&url, &target, &hash(b"abcdef"))
            .unwrap_err()
            .to_string()
            .contains("invalid download range")
    );
    handle.join().unwrap();
    assert!(!target.exists());
    assert_eq!(fs::read(tmp.0.join("model.part")).unwrap(), b"abc");
}
#[test]
fn promotes_complete_partial_without_network() {
    let tmp = Temp::new();
    let target = tmp.0.join("model");
    fs::write(&target, b"old incomplete model").unwrap();
    fs::write(tmp.0.join("model.part"), b"complete").unwrap();
    yuekey_speech::download(
        "http://127.0.0.1:1/unreachable",
        &target,
        &hash(b"complete"),
    )
    .unwrap();
    assert_eq!(fs::read(target).unwrap(), b"complete");
}
#[test]
fn transient_http_error_retries_with_retry_after() {
    let tmp = Temp::new();
    let target = tmp.0.join("model");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/model", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        for reply in [b"HTTP/1.1 503 Service Unavailable\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".as_slice(),b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".as_slice()] {
            let(mut client,_)=listener.accept().unwrap();let mut request=Vec::new();let mut byte=[0];while client.read_exact(&mut byte).is_ok(){request.push(byte[0]);if request.ends_with(b"\r\n\r\n"){break;}}client.write_all(reply).unwrap();
        }
    });
    yuekey_speech::download(&url, &target, &hash(b"ok")).unwrap();
    handle.join().unwrap();
    assert_eq!(fs::read(target).unwrap(), b"ok");
}
#[test]
fn server_ignoring_range_restarts_download() {
    let tmp = Temp::new();
    let target = tmp.0.join("model");
    fs::write(tmp.0.join("model.part"), b"stale").unwrap();
    let (url, handle) =
        server(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabcdef");
    yuekey_speech::download(&url, &target, &hash(b"abcdef")).unwrap();
    handle.join().unwrap();
    assert_eq!(fs::read(target).unwrap(), b"abcdef");
}
