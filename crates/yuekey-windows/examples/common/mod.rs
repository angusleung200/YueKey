#![allow(dead_code)]
#[cfg(windows)]
pub mod icons;
#[cfg(windows)]
pub fn guard() -> anyhow::Result<()> {
    anyhow::ensure!(
        std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true"),
        "Only run on a clean disposable Windows Actions runner"
    );
    Ok(())
}
#[cfg(windows)]
pub fn run(
    path: &std::path::Path,
    args: &[std::ffi::OsString],
    timeout: std::time::Duration,
) -> anyhow::Result<()> {
    let status = status(path, args, timeout)?;
    anyhow::ensure!(status.success(), "{} exited with {status}", path.display());
    Ok(())
}
#[cfg(windows)]
pub fn status(
    path: &std::path::Path,
    args: &[std::ffi::OsString],
    timeout: std::time::Duration,
) -> anyhow::Result<std::process::ExitStatus> {
    let mut child = std::process::Command::new(path).args(args).spawn()?;
    let started = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("{} timed out", path.display());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
#[cfg(windows)]
pub fn write_bmp(
    path: &std::path::Path,
    width: i32,
    height: i32,
    pixels: &[u8],
) -> anyhow::Result<()> {
    anyhow::ensure!(
        width > 0 && height > 0 && pixels.len() == width as usize * height as usize * 4,
        "Invalid bitmap dimensions"
    );
    let mut bmp = Vec::with_capacity(54 + pixels.len());
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&(54 + pixels.len() as u32).to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&54u32.to_le_bytes());
    bmp.extend_from_slice(&40u32.to_le_bytes());
    bmp.extend_from_slice(&width.to_le_bytes());
    bmp.extend_from_slice(&(-height).to_le_bytes());
    bmp.extend_from_slice(&1u16.to_le_bytes());
    bmp.extend_from_slice(&32u16.to_le_bytes());
    bmp.extend_from_slice(&[0; 24]);
    bmp.extend_from_slice(pixels);
    std::fs::write(path, bmp)?;
    Ok(())
}
