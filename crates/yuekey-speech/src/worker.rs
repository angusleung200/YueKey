use crate::{MAX_SECONDS, RATE, Recognizer, WINDOW};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
#[cfg(not(windows))]
use std::process::{Child, Command, Stdio};
use std::{
    fs::File,
    io::{self, BufRead, Read, Write},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

type Emit = Arc<dyn Fn(Value) + Send + Sync>;
#[derive(Deserialize)]
struct Request {
    action: String,
    #[serde(default)]
    id: Value,
    #[serde(default = "default_microphone")]
    microphone: String,
    #[serde(default = "default_true")]
    punctuation: bool,
}
fn default_microphone() -> String {
    "default".into()
}
fn default_true() -> bool {
    true
}

struct Job {
    id: Value,
    cancelled: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
    capture: Option<JoinHandle<()>>,
    decode: Option<JoinHandle<()>>,
    #[cfg(not(windows))]
    process: Arc<Mutex<Child>>,
}
impl Job {
    fn stop(&self, cancel: bool) {
        if cancel {
            self.cancelled.store(true, Ordering::Release);
        }
        self.stopped.store(true, Ordering::Release);
        #[cfg(not(windows))]
        if let Ok(mut child) = self.process.lock() {
            let _ = child.kill();
        }
    }
    fn complete(&self) -> bool {
        self.capture.as_ref().is_none_or(|t| t.is_finished())
            && self.decode.as_ref().is_none_or(|t| t.is_finished())
    }
    fn join(&mut self) {
        if let Some(t) = self.capture.take() {
            let _ = t.join();
        }
        if let Some(t) = self.decode.take() {
            let _ = t.join();
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop(true);
        self.join();
    }
}

#[cfg(not(windows))]
fn pipewire_command(microphone: &str) -> Command {
    let mut command = Command::new("pw-record");
    command.args([
        "--raw",
        "--rate",
        "16000",
        "--channels",
        "1",
        "--format",
        "s16",
        "--media-role",
        "Communication",
        "--sample-count",
        "1920000",
    ]);
    if microphone != "default" {
        command.args(["--target", microphone]);
    }
    command.arg("-");
    // pw-record uses system PipeWire libraries, never our private native runtime.
    if let Some(original) = std::env::var_os("LD_LIBRARY_PATH_ORIG") {
        command.env("LD_LIBRARY_PATH", original);
    } else {
        command.env_remove("LD_LIBRARY_PATH");
    }
    command.stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        // A forced worker shutdown must close the microphone too. This hook
        // uses only async-signal-safe syscalls between fork and exec.
        unsafe {
            command.pre_exec(|| {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::getppid() == 1 {
                    return Err(io::Error::other("Speech worker exited"));
                }
                Ok(())
            });
        }
    }
    command
}
fn start(recognizer: Arc<Mutex<Recognizer>>, request: Request, emit: Emit) -> Result<Job> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let stopped = Arc::new(AtomicBool::new(false));
    let (frames_tx, frames_rx) = mpsc::sync_channel::<Vec<u8>>(4096);
    #[cfg(not(windows))]
    let (mut input, process) = {
        let mut process = pipewire_command(&request.microphone)
            .spawn()
            .context("Could not start PipeWire microphone capture")?;
        let input = process.stdout.take().context("No PipeWire audio pipe")?;
        (input, Arc::new(Mutex::new(process)))
    };
    #[cfg(windows)]
    let (started_tx, started_rx) = mpsc::sync_channel(1);
    let capture_cancel = cancelled.clone();
    let capture_stop = stopped.clone();
    let capture_emit = emit.clone();
    let capture_id = request.id.clone();
    #[cfg(not(windows))]
    let capture_process = process.clone();
    let capture = thread::spawn(move || {
        #[cfg(windows)]
        let mut input = match crate::portaudio::Capture::new(&request.microphone) {
            Ok(c) => {
                let _ = started_tx.send(Ok(()));
                c
            }
            Err(e) => {
                let _ = started_tx.send(Err(e.to_string()));
                return;
            }
        };
        let mut total = 0;
        let capture_started = Instant::now();
        let mut last_level = Instant::now() - Duration::from_secs(1);
        let result = (|| -> Result<()> {
            while !capture_stop.load(Ordering::Acquire)
                && !capture_cancel.load(Ordering::Acquire)
                && total < RATE * MAX_SECONDS
            {
                let mut data = [0u8; WINDOW * 2];
                #[cfg(not(windows))]
                let n = {
                    let mut n = 0;
                    while n < data.len() {
                        if capture_stop.load(Ordering::Acquire)
                            || capture_cancel.load(Ordering::Acquire)
                        {
                            break;
                        }
                        if capture_started.elapsed() >= Duration::from_secs(MAX_SECONDS as u64) {
                            capture_stop.store(true, Ordering::Release);
                            break;
                        }
                        #[cfg(target_os = "linux")]
                        {
                            use std::os::fd::AsRawFd;
                            let mut poll = libc::pollfd {
                                fd: input.as_raw_fd(),
                                events: libc::POLLIN,
                                revents: 0,
                            };
                            let ready = unsafe { libc::poll(&mut poll, 1, 100) };
                            if ready == 0 {
                                continue;
                            }
                            if ready < 0 {
                                let error = io::Error::last_os_error();
                                if error.kind() == io::ErrorKind::Interrupted {
                                    continue;
                                }
                                return Err(error.into());
                            }
                        }
                        let size = input.read(&mut data[n..])?;
                        if size == 0 {
                            break;
                        }
                        n += size;
                    }
                    n
                };
                #[cfg(windows)]
                let n = input.read(&capture_stop, capture_started, &mut data)?;
                if n == 0 {
                    break;
                }
                ensure!(n % 2 == 0, "Incomplete microphone sample");
                total += n / 2;
                if last_level.elapsed() >= Duration::from_millis(100)
                    && !capture_cancel.load(Ordering::Acquire)
                {
                    let rms = (data[..n]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|p| {
                            let s = i16::from_le_bytes([p[0], p[1]]) as f64 / 32768.0;
                            s * s
                        })
                        .sum::<f64>()
                        / (n / 2) as f64)
                        .sqrt();
                    capture_emit(
                        json!({"event":"level","id":capture_id,"level":(rms*6.0).min(1.0),"elapsed":total as f64/RATE as f64}),
                    );
                    last_level = Instant::now();
                }
                match frames_tx.try_send(data[..n].to_vec()) {
                    Ok(()) => {}
                    Err(mpsc::TrySendError::Full(_)) => {
                        anyhow::bail!("Microphone audio queue overflow")
                    }
                    Err(mpsc::TrySendError::Disconnected(_)) => break,
                }
            }
            ensure!(
                capture_stop.load(Ordering::Acquire)
                    || capture_cancel.load(Ordering::Acquire)
                    || total >= RATE * (MAX_SECONDS - 1),
                "Microphone stopped. Check the selected input device."
            );
            Ok(())
        })();
        if let Err(error) = result
            && !capture_cancel.swap(true, Ordering::AcqRel)
        {
            capture_emit(json!({"event":"error","id":capture_id,"message":error.to_string()}));
        }
        capture_stop.store(true, Ordering::Release);
        #[cfg(not(windows))]
        if let Ok(mut process) = capture_process.lock() {
            let _ = process.kill();
            let _ = process.wait();
        }
        #[cfg(windows)]
        drop(input);
        if !capture_cancel.load(Ordering::Acquire) {
            capture_emit(json!({"event":"finishing","id":capture_id}));
        }
        // Dropping the bounded sender always unblocks the decoder, even when
        // cancellation happened while the queue was full.
    });
    #[cfg(windows)]
    if let Err(message) = started_rx
        .recv()
        .context("Microphone capture thread stopped")?
    {
        let _ = capture.join();
        anyhow::bail!(message);
    }
    emit(json!({"event":"recording","id":request.id}));
    let decode_cancel = cancelled.clone();
    let decode_stop = stopped.clone();
    let decode_emit = emit.clone();
    let decode_id = request.id.clone();
    #[cfg(not(windows))]
    let decode_process = process.clone();
    let punctuation = request.punctuation;
    let decode = thread::spawn(move || {
        let mut recognizer = match recognizer.lock() {
            Ok(r) => r,
            Err(_) => {
                decode_emit(
                    json!({"event":"error","id":decode_id,"message":"Speech engine stopped"}),
                );
                return;
            }
        };
        recognizer.reset();
        let mut parts = Vec::new();
        let result = (|| -> Result<()> {
            for pcm in frames_rx {
                if !decode_cancel.load(Ordering::Acquire) {
                    recognizer.accept_pcm(&pcm, &mut parts)?;
                }
            }
            if !decode_cancel.load(Ordering::Acquire) {
                let text = recognizer.finish(parts, punctuation)?;
                if !decode_cancel.load(Ordering::Acquire) {
                    decode_emit(json!({"event":"result","id":decode_id,"text":text}));
                }
            }
            Ok(())
        })();
        if let Err(error) = result {
            if !decode_cancel.swap(true, Ordering::AcqRel) {
                decode_emit(
                    json!({"event":"error","id":decode_id,"message":format!("Speech recognition failed: {error}")}),
                );
            }
            decode_stop.store(true, Ordering::Release);
            #[cfg(not(windows))]
            if let Ok(mut process) = decode_process.lock() {
                let _ = process.kill();
            }
        }
        recognizer.reset();
    });
    Ok(Job {
        id: request.id,
        cancelled,
        stopped,
        capture: Some(capture),
        decode: Some(decode),
        #[cfg(not(windows))]
        process,
    })
}

pub fn serve(models: &Path) -> Result<()> {
    let mut recognizer = Recognizer::new(models)?;
    anyhow::ensure!(
        recognizer.transcribe_pcm(&vec![0; 32000], true)?.is_empty(),
        "Silence check failed"
    );
    let recognizer = Arc::new(Mutex::new(recognizer));
    let output = Arc::new(Mutex::new(io::stdout()));
    let emit: Emit = Arc::new(move |message| {
        if let Ok(mut output) = output.lock() {
            let _ = serde_json::to_writer(&mut *output, &message);
            let _ = writeln!(output);
            let _ = output.flush();
        }
    });
    emit(json!({"event":"ready","provider":"cpu","model":"SenseVoice Small Yue INT8"}));
    let mut job: Option<Job> = None;
    let mut input = io::stdin().lock();
    let mut line = String::new();
    loop {
        line.clear();
        let n = input.by_ref().take(65537).read_line(&mut line)?;
        if n == 0 {
            break;
        }
        if n > 65536 {
            anyhow::bail!("Worker request exceeds 64 KiB");
        }
        let request: Request = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(_) => {
                emit(json!({"event":"error","message":"Invalid worker request"}));
                continue;
            }
        };
        match request.action.as_str() {
            "start" => {
                if job.as_ref().is_some_and(|j| !j.complete()) {
                    emit(
                        json!({"event":"error","id":request.id,"message":"Previous dictation is still stopping. Try again."}),
                    );
                    continue;
                }
                if let Some(mut previous) = job.take() {
                    previous.join();
                }
                let id = request.id.clone();
                match start(recognizer.clone(), request, emit.clone()) {
                    Ok(next) => job = Some(next),
                    Err(error) => {
                        emit(json!({"event":"error","id":id,"message":error.to_string()}))
                    }
                }
            }
            "stop" | "cancel" => {
                if let Some(job) = &job
                    && request.id == job.id
                {
                    job.stop(request.action == "cancel");
                }
            }
            _ => emit(json!({"event":"error","id":request.id,"message":"Unknown worker action"})),
        }
    }
    drop(job);
    Ok(())
}

pub fn transcribe_wav(models: &Path, path: &Path) -> Result<Value> {
    let pcm = read_wav(path)?;
    let before = Instant::now();
    let mut recognizer = Recognizer::new(models)?;
    let loaded = Instant::now();
    let text = recognizer.transcribe_pcm(&pcm, true)?;
    Ok(
        json!({"text":text,"provider":"cpu","load_seconds":(loaded-before).as_secs_f64(),"recognition_seconds":loaded.elapsed().as_secs_f64()}),
    )
}
fn read_wav(path: &Path) -> Result<Vec<u8>> {
    let mut input = File::open(path)?;
    let mut header = [0u8; 12];
    input.read_exact(&mut header)?;
    ensure!(
        &header[..4] == b"RIFF" && &header[8..] == b"WAVE",
        "Expected PCM WAV"
    );
    let mut format = false;
    let mut pcm = None;
    let mut remaining = u32::from_le_bytes(header[4..8].try_into()?) as u64;
    ensure!(remaining >= 4, "Invalid WAV size");
    remaining -= 4;
    while remaining >= 8 {
        let mut chunk = [0u8; 8];
        input.read_exact(&mut chunk)?;
        remaining -= 8;
        let size = u32::from_le_bytes(chunk[4..].try_into()?) as u64;
        ensure!(size <= remaining, "Truncated WAV chunk");
        if &chunk[..4] == b"fmt " {
            ensure!((16..=4096).contains(&size), "Invalid WAV format");
            let mut fmt = vec![0u8; size as usize];
            input.read_exact(&mut fmt)?;
            ensure!(
                u16::from_le_bytes(fmt[..2].try_into()?) == 1
                    && u16::from_le_bytes(fmt[2..4].try_into()?) == 1
                    && u32::from_le_bytes(fmt[4..8].try_into()?) == RATE as u32
                    && u16::from_le_bytes(fmt[14..16].try_into()?) == 16,
                "Expected 16 kHz mono 16-bit PCM WAV"
            );
            format = true;
        } else if &chunk[..4] == b"data" {
            ensure!(
                size <= (RATE * MAX_SECONDS * 2) as u64 && size % 2 == 0,
                "Maximum audio duration is 120 seconds"
            );
            ensure!(pcm.is_none(), "Multiple WAV data chunks");
            let mut data = vec![0u8; size as usize];
            input.read_exact(&mut data)?;
            pcm = Some(data);
        } else {
            io::copy(&mut Read::by_ref(&mut input).take(size), &mut io::sink())?;
        }
        remaining -= size;
        if size % 2 == 1 {
            let mut pad = [0];
            input.read_exact(&mut pad)?;
            ensure!(remaining > 0, "Missing WAV pad");
            remaining -= 1;
        }
    }
    ensure!(format, "Missing WAV format");
    pcm.context("Missing WAV audio")
}
