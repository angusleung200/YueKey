//! Loopback TLS exercises the real downloader without changing process trust stores.
use super::*;
use rustls::{
    ServerConfig, ServerConnection, StreamOwned,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
};
use std::{
    net::{SocketAddr, TcpListener},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

const CA: &[u8] = include_bytes!("../../../tests/fixtures/tls/ca.pem");
const CERT: &[u8] = include_bytes!("../../../tests/fixtures/tls/server.pem");
const KEY: &[u8] = include_bytes!("../../../tests/fixtures/tls/server.key");
const BODY: &[u8] = b"YueKey verified model fixture";
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "yuekey-tls-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct HttpsServer {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    connections: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<String>>>,
    handle: Option<thread::JoinHandle<()>>,
}
impl HttpsServer {
    fn new(failures: usize, retry_after: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        // The checked-in loopback fixture needs no post-quantum key exchange.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let config = ServerConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                CertificateDer::pem_slice_iter(CERT)
                    .collect::<std::result::Result<Vec<_>, _>>()
                    .unwrap(),
                PrivateKeyDer::from_pem_slice(KEY).unwrap(),
            )
            .unwrap();
        let config = Arc::new(config);
        let stop = Arc::new(AtomicBool::new(false));
        let connections = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let (thread_stop, thread_connections, thread_requests) =
            (stop.clone(), connections.clone(), requests.clone());
        let handle = thread::spawn(move || {
            let mut pending = failures;
            while !thread_stop.load(Ordering::Relaxed) {
                let (socket, _) = match listener.accept() {
                    Ok(pair) => pair,
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                        continue;
                    }
                    Err(error) => panic!("TLS test listener: {error}"),
                };
                thread_connections.fetch_add(1, Ordering::Relaxed);
                // Winsock inherits the listening socket's nonblocking mode.
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                socket
                    .set_write_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut stream =
                    StreamOwned::new(ServerConnection::new(config.clone()).unwrap(), socket);
                let mut request = Vec::new();
                let mut byte = [0];
                loop {
                    if let Err(error) = stream.read_exact(&mut byte) {
                        eprintln!("TLS test server closed before receiving headers: {error}");
                        break;
                    }
                    request.push(byte[0]);
                    if request.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                if !request.ends_with(b"\r\n\r\n") {
                    // Certificate rejection is expected in the negative cases.
                    continue;
                }
                let request = String::from_utf8(request).unwrap();
                thread_requests.lock().unwrap().push(request.clone());
                let (head, body) = if request.starts_with("GET /limited ") && pending > 0 {
                    pending -= 1;
                    (
                        format!(
                            "HTTP/1.1 429 Too Many Requests\r\nRetry-After: {retry_after}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        ),
                        &[][..],
                    )
                } else if request.starts_with("GET /redirect ") {
                    ("HTTP/1.1 302 Found\r\nLocation: /model\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(), &[][..])
                } else {
                    let offset = request
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("range: bytes=")
                                .and_then(|value| value.strip_suffix('-'))
                                .and_then(|value| value.parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    assert!(offset < BODY.len());
                    let body = &BODY[offset..];
                    let range = if offset > 0 {
                        format!(
                            "Content-Range: bytes {offset}-{}/{}\r\n",
                            BODY.len() - 1,
                            BODY.len()
                        )
                    } else {
                        String::new()
                    };
                    let status = if offset > 0 {
                        "206 Partial Content"
                    } else {
                        "200 OK"
                    };
                    (
                        format!(
                            "HTTP/1.1 {status}\r\n{range}Content-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        ),
                        body,
                    )
                };
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(body).unwrap();
                stream.conn.send_close_notify();
                stream.flush().unwrap();
            }
        });
        Self {
            address,
            stop,
            connections,
            requests,
            handle: Some(handle),
        }
    }

    fn url(&self, host: &str, path: &str) -> String {
        format!("https://{host}:{}{path}", self.address.port())
    }

    fn client(&self, trusted: bool) -> Result<Client> {
        let mut builder = Client::builder()
            .no_proxy()
            .resolve("localhost", self.address)
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(5));
        if trusted {
            builder = builder.add_root_certificate(reqwest::Certificate::from_pem(CA)?);
        }
        Ok(builder.build()?)
    }
}
impl Drop for HttpsServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.handle.take().unwrap().join().unwrap();
    }
}

fn checksum() -> String {
    format!("{:x}", Sha256::digest(BODY))
}

#[test]
fn verified_https_redirect_preserves_range_and_promotes_partial() {
    let server = HttpsServer::new(0, "0");
    let temp = Temp::new();
    let target = temp.0.join("model.onnx");
    fs::write(part_path(&target), &BODY[..7]).unwrap();
    download_using(
        &server.url("localhost", "/redirect"),
        &target,
        &checksum(),
        || server.client(true),
    )
    .unwrap();
    assert_eq!(fs::read(&target).unwrap(), BODY);
    assert!(!part_path(&target).exists());
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].starts_with("GET /redirect "));
    assert!(requests[1].starts_with("GET /model "));
    assert!(
        requests
            .iter()
            .all(|request| request.to_ascii_lowercase().contains("range: bytes=7-\r\n"))
    );
}

#[test]
fn untrusted_issuer_and_wrong_hostname_preserve_files_without_retries() {
    for (trusted, hostname) in [(false, "localhost"), (true, "127.0.0.1")] {
        let server = HttpsServer::new(0, "0");
        let temp = Temp::new();
        let target = temp.0.join("model.onnx");
        fs::write(&target, b"existing model").unwrap();
        fs::write(part_path(&target), b"partial model").unwrap();
        let error = download_using(
            &server.url(hostname, "/model"),
            &target,
            &checksum(),
            || server.client(trusted),
        )
        .unwrap_err();
        let message = format!("{error:#}");
        assert!(message.contains("model.onnx"), "{message}");
        assert!(message.contains(hostname), "{message}");
        assert!(error.chain().count() > 1);
        assert_eq!(fs::read(&target).unwrap(), b"existing model");
        assert_eq!(fs::read(part_path(&target)).unwrap(), b"partial model");
        assert_eq!(server.connections.load(Ordering::Relaxed), 1);
        assert!(server.requests.lock().unwrap().is_empty());
    }
}

#[test]
fn https_rate_limit_retries_resume_verified_partial() {
    let server = HttpsServer::new(2, "0");
    let temp = Temp::new();
    let target = temp.0.join("model.onnx");
    fs::write(part_path(&target), &BODY[..7]).unwrap();
    download_using(
        &server.url("localhost", "/limited"),
        &target,
        &checksum(),
        || server.client(true),
    )
    .unwrap();
    assert_eq!(fs::read(&target).unwrap(), BODY);
    assert!(!part_path(&target).exists());
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(
        requests
            .iter()
            .all(|request| request.to_ascii_lowercase().contains("range: bytes=7-\r\n"))
    );
}

#[test]
fn https_rate_limit_retry_ceiling_and_long_cooldown_preserve_files() {
    for (retry_after, attempts) in [("0", 4), ("120", 1)] {
        let server = HttpsServer::new(10, retry_after);
        let temp = Temp::new();
        let target = temp.0.join("model.onnx");
        fs::write(&target, b"existing model").unwrap();
        fs::write(part_path(&target), b"partial model").unwrap();
        let error = download_using(
            &server.url("localhost", "/limited"),
            &target,
            &checksum(),
            || server.client(true),
        )
        .unwrap_err();
        if retry_after == "120" {
            assert!(error.to_string().contains("long cooldown"));
        } else {
            assert!(error.to_string().contains("429"));
        }
        assert_eq!(server.requests.lock().unwrap().len(), attempts);
        assert_eq!(server.connections.load(Ordering::Relaxed), attempts);
        assert_eq!(fs::read(&target).unwrap(), b"existing model");
        assert_eq!(fs::read(part_path(&target)).unwrap(), b"partial model");
    }
}
