use anyhow::{Context, Result, bail, ensure};
use reqwest::{
    StatusCode,
    blocking::Client,
    header::{CONTENT_RANGE, RANGE, RETRY_AFTER},
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, SystemTime},
};

const BASE: &str = "https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2025-09-09/resolve/355f4d4884d8afd08aef04b9007a8556d7b463b2/";
const PUNCT_HASH: &str = "65a3fb9f5ad7bfb96bf69e0dc4481df97f6ee60513c1d94ce981ba6effd524b1";
pub const SHERPA_VERSION: &str = "1.13.8";
pub const SAMPLE_SHA256: &str = "d029018f0dcaf6bbd66f1f9c1633dc30846e809f4b698a14b70b0849cf77a266";

pub fn model_hashes() -> BTreeMap<&'static str, &'static str> {
    BTreeMap::from([
        (
            "sensevoice.int8.onnx",
            "12ca1a2ae7ecf3e0019ef2822307ee0b5cadc9196569e379b4c4026f8205276d",
        ),
        (
            "tokens.txt",
            "f449eb28dc567533d7fa59be34e2abca8784f771850c78a47fb731a31429a1dc",
        ),
        (
            "silero_vad.onnx",
            "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6",
        ),
        ("punctuation.int8.onnx", PUNCT_HASH),
    ])
}

pub fn digest(path: &Path) -> Result<String> {
    let mut source = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
fn verified(path: &Path, expected: &str) -> bool {
    path.is_file() && digest(path).is_ok_and(|h| h == expected)
}
fn part_path(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".part");
    p.into()
}
fn install(partial: &Path, target: &Path) -> Result<()> {
    // Both paths share a directory. Rust's rename replaces the destination,
    // preserving the old file until the complete verified file is ready.
    fs::rename(partial, target)?;
    Ok(())
}

/// Uses the native Windows certificate chain engine (Schannel) on Windows and
/// rustls on Unix. Certificate verification is never disabled.
pub fn download(url: &str, destination: &Path, expected: &str) -> Result<()> {
    download_using(url, destination, expected, || {
        Ok(Client::builder()
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(600))
            .user_agent("YueKey/0.6.9")
            .build()?)
    })
}

fn download_using(
    url: &str,
    destination: &Path,
    expected: &str,
    make_client: impl FnOnce() -> Result<Client>,
) -> Result<()> {
    ensure!(
        expected.len() == 64 && expected.bytes().all(|c| c.is_ascii_hexdigit()),
        "Invalid SHA-256"
    );
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    if verified(destination, expected) {
        return Ok(());
    }
    let partial = part_path(destination);
    if verified(&partial, expected) {
        return install(&partial, destination);
    }
    let client = make_client()?;
    for attempt in 0..4 {
        let offset = fs::metadata(&partial).map(|m| m.len()).unwrap_or(0);
        let mut request = client.get(url);
        if offset > 0 {
            request = request.header(RANGE, format!("bytes={offset}-"));
        }
        let response = request.send();
        let mut response = match response {
            Ok(r) => r,
            Err(error) => {
                if attempt < 3
                    && (error.is_timeout()
                        || error.is_connect()
                            && !format!("{error:?}").to_lowercase().contains("certificate"))
                {
                    thread::sleep(Duration::from_secs(1 << attempt));
                    continue;
                }
                return Err(error).with_context(|| format!("Could not authenticate/download {}. Check system date/time and trusted certificates.", destination.display()));
            }
        };
        let status = response.status();
        if matches!(status.as_u16(), 429 | 500 | 502 | 503 | 504) && attempt < 3 {
            let delay = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| {
                    v.parse::<u64>().ok().map(Duration::from_secs).or_else(|| {
                        httpdate::parse_http_date(v)
                            .ok()
                            .map(|t| t.duration_since(SystemTime::now()).unwrap_or_default())
                    })
                })
                .unwrap_or(Duration::from_secs(1 << attempt));
            ensure!(
                delay <= Duration::from_secs(60),
                "Server requested a long cooldown. Retry later."
            );
            thread::sleep(delay);
            continue;
        }
        if status == StatusCode::RANGE_NOT_SATISFIABLE && offset > 0 {
            fs::remove_file(&partial)?;
            if attempt < 3 {
                continue;
            }
        }
        response.error_for_status_ref()?;
        let append = offset > 0 && status == StatusCode::PARTIAL_CONTENT;
        if append {
            let range = response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            ensure!(
                range.starts_with(&format!("bytes {offset}-")),
                "Server returned an invalid download range"
            );
        } else {
            ensure!(
                status != StatusCode::PARTIAL_CONTENT,
                "Unrequested partial response"
            );
        }
        let mut output = OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .open(&partial)?;
        if let Err(error) = io::copy(&mut response, &mut output) {
            if attempt < 3 {
                thread::sleep(Duration::from_secs(1 << attempt));
                continue;
            }
            return Err(error.into());
        }
        output.flush()?;
        output.sync_all()?;
        drop(output);
        if !verified(&partial, expected) {
            fs::remove_file(&partial)?;
            bail!(
                "Checksum mismatch for {}; file was not installed",
                destination.display()
            );
        }
        return install(&partial, destination);
    }
    bail!("Download retry limit reached")
}

#[cfg(test)]
#[path = "assets_download_tests.rs"]
mod download_tests;

pub fn prepare_sample(path: &Path) -> Result<()> {
    download(&format!("{BASE}test_wavs/yue-0.wav"), path, SAMPLE_SHA256)
}
pub fn prepare_models(models: &Path, mut progress: impl FnMut(&str)) -> Result<()> {
    fs::create_dir_all(models)?;
    let hashes = model_hashes();
    for (name, url) in [
        ("sensevoice.int8.onnx", format!("{BASE}model.int8.onnx")),
        ("tokens.txt", format!("{BASE}tokens.txt")),
        (
            "silero_vad.onnx",
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx"
                .into(),
        ),
    ] {
        progress(&format!("Preparing {name}…"));
        download(&url, &models.join(name), hashes[name])?;
    }
    let target = models.join("punctuation.int8.onnx");
    if !verified(&target, PUNCT_HASH) {
        progress("Preparing punctuation.int8.onnx…");
        let archive = models.join("punctuation.tar.bz2");
        download(
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/punctuation-models/sherpa-onnx-punct-ct-transformer-zh-en-vocab272727-2024-04-12-int8.tar.bz2",
            &archive,
            "c0d5aa5f8eeb686032345e180bedf39319dc2e0556781c6264bcadba8328a6e1",
        )?;
        let mut tar = tar::Archive::new(bzip2::read::BzDecoder::new(File::open(archive)?));
        for entry in tar.entries()? {
            let mut entry = entry?;
            if entry.header().entry_type().is_file() && entry.path()?.ends_with("model.int8.onnx") {
                let partial = part_path(&target);
                let mut output = File::create(&partial)?;
                io::copy(&mut entry, &mut output)?;
                output.sync_all()?;
                drop(output);
                ensure!(
                    verified(&partial, PUNCT_HASH),
                    "Punctuation model checksum mismatch"
                );
                install(&partial, &target)?;
                break;
            }
        }
        ensure!(
            verified(&target, PUNCT_HASH),
            "Punctuation archive did not contain the verified model"
        );
    }
    Ok(())
}

pub fn runtime_asset(target: &str) -> Result<(&'static str, &'static str)> {
    Ok(match target {
        "x86_64-unknown-linux-gnu" => (
            "sherpa-onnx-v1.13.8-linux-x64-shared-no-tts-lib.tar.bz2",
            "bf2d998c8b07012cd5098f3b92673bc1333fd9b927767d7cb664be8190d8bc0b",
        ),
        "aarch64-unknown-linux-gnu" => (
            "sherpa-onnx-v1.13.8-linux-aarch64-shared-cpu-lib.tar.bz2",
            "fb98b80628a383909bf83626daca2e0d0ffc93bf1f7d222eaaa4282b388f072f",
        ),
        "x86_64-pc-windows-msvc" => (
            "sherpa-onnx-v1.13.8-win-x64-shared-MT-Release-no-tts-lib.tar.bz2",
            "a1253e665c4f236119c443c8932a8acfca32a546c78c05962d483c9a0eae21b7",
        ),
        "i686-pc-windows-msvc" => (
            "sherpa-onnx-v1.13.8-win-x86-shared-MT-Release-no-tts-lib.tar.bz2",
            "7de92543d7c92608802b913c0e5f2f68e851e2edaa6e5b2b7fe2e22a88b2d9d0",
        ),
        "aarch64-pc-windows-msvc" => (
            "sherpa-onnx-v1.13.8-win-arm64-shared-MT-Release-no-tts-lib.tar.bz2",
            "99dfc042b3d8038cdada8f952faf09d4635c3707c174d2ecf4c16bd8c0e71feb",
        ),
        _ => bail!("Unsupported speech runtime target {target}"),
    })
}

pub fn prepare_portaudio_source(cache: &Path, destination: &Path) -> Result<()> {
    fs::create_dir_all(cache)?;
    let source = cache.join("portaudio-v19.7.0.tar.gz");
    download(
        "https://codeload.github.com/PortAudio/portaudio/tar.gz/refs/tags/v19.7.0",
        &source,
        "5af29ba58bbdbb7bbcefaaecc77ec8fc413f0db6f4c4e286c40c3e1b83174fa0",
    )?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(File::open(source)?));
    fs::create_dir_all(destination)?;
    archive.unpack(destination)?;
    Ok(())
}

/// Stage only native runtime files. Python modules and interpreter files never
/// enter the output. The same pinned CPU runtime is used by tests and packages.
pub fn stage_runtime(
    target: &str,
    cache: &Path,
    destination: &Path,
    mut progress: impl FnMut(&str),
) -> Result<()> {
    let (name, hash) = runtime_asset(target)?;
    fs::create_dir_all(cache)?;
    fs::create_dir_all(destination)?;
    progress(&format!(
        "Preparing sherpa-onnx {SHERPA_VERSION} for {target}…"
    ));
    let archive = cache.join(name);
    download(
        &format!(
            "https://github.com/k2-fsa/sherpa-onnx/releases/download/v{SHERPA_VERSION}/{name}"
        ),
        &archive,
        hash,
    )?;
    let mut tar = tar::Archive::new(bzip2::read::BzDecoder::new(File::open(archive)?));
    for entry in tar.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if (name.contains(".so") || name.ends_with(".dll")) && entry.header().entry_type().is_file()
        {
            io::copy(&mut entry, &mut File::create(destination.join(name))?)?;
        }
    }
    // Official Unix archives use symlinks for sonames. Materialize their targets
    // so relocatable bundles and Windows-hosted packaging retain every soname.
    let archive = cache.join(runtime_asset(target)?.0);
    let mut tar = tar::Archive::new(bzip2::read::BzDecoder::new(File::open(archive)?));
    for entry in tar.entries()? {
        let entry = entry?;
        if entry.header().entry_type().is_symlink() {
            let path = entry.path()?;
            let link = entry
                .link_name()?
                .context("Missing runtime symlink target")?;
            if let (Some(name), Some(source)) = (path.file_name(), link.file_name())
                && destination.join(source).is_file()
            {
                fs::copy(destination.join(source), destination.join(name))?;
            }
        }
    }
    if target.ends_with("windows-msvc") {
        ensure!(
            cfg!(windows),
            "PortAudio for Windows must be staged on a Windows MSVC build host"
        );
        progress("Building native PortAudio…");
        let source = cache.join("portaudio-source");
        prepare_portaudio_source(cache, &source)?;
        let build = cache.join(format!("portaudio-build-{target}"));
        let arch = match target {
            "i686-pc-windows-msvc" => "Win32",
            "aarch64-pc-windows-msvc" => "ARM64",
            _ => "x64",
        };
        let status = Command::new("cmake")
            .arg("-S")
            .arg(source.join("portaudio-19.7.0"))
            .arg("-B")
            .arg(&build)
            .args([
                "-A",
                arch,
                "-DPA_BUILD_SHARED=ON",
                "-DCMAKE_POLICY_VERSION_MINIMUM=3.5",
                "-DPA_BUILD_STATIC=OFF",
                "-DPA_BUILD_TESTS=OFF",
                "-DPA_BUILD_EXAMPLES=OFF",
                "-DPA_USE_ASIO=OFF",
                "-DPA_USE_WASAPI=ON",
            ])
            .status()?;
        ensure!(status.success(), "PortAudio configure failed");
        ensure!(
            Command::new("cmake")
                .arg("--build")
                .arg(&build)
                .args(["--config", "Release", "--parallel", "4"])
                .status()?
                .success(),
            "PortAudio build failed"
        );
        let dll = fs::read_dir(build.join("Release"))?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "dll"))
            .context("PortAudio build produced no DLL")?;
        fs::copy(dll, destination.join("portaudio.dll"))?;
        fs::copy(
            source.join("portaudio-19.7.0/LICENSE.txt"),
            destination.join("PORTAUDIO-LICENSE.txt"),
        )?;
    }
    Ok(())
}
