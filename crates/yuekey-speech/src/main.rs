use anyhow::{Context, Result, bail, ensure};
use std::path::PathBuf;
fn main() {
    if let Err(error) = run() {
        eprintln!("YueKey speech: {error:#}");
        std::process::exit(1);
    }
}
fn run() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mut models = None;
    let mut wav = None;
    let mut check = false;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--models") => {
                models = Some(PathBuf::from(
                    args.next().context("--models requires a path")?,
                ))
            }
            Some("--wav") => {
                wav = Some(PathBuf::from(args.next().context("--wav requires a path")?))
            }
            Some("--check") => check = true,
            Some("--worker") => {}
            Some("--microphones") => {
                println!("{}", serde_json::to_string(&yuekey_speech::microphones()?)?);
                return Ok(());
            }
            Some("--help") => {
                println!(
                    "yuekey-speech --models PATH [--worker | --check | --wav FILE]\nyuekey-speech --microphones"
                );
                return Ok(());
            }
            _ => bail!("Unknown argument {}", arg.to_string_lossy()),
        }
    }
    let models = models.context("--models is required")?;
    ensure!(!(check && wav.is_some()), "Choose --check or --wav");
    if check {
        let mut recognizer = yuekey_speech::Recognizer::new(&models)?;
        ensure!(
            recognizer
                .transcribe_pcm(&vec![0; 16000 * 2], true)?
                .is_empty(),
            "Silence produced a transcript"
        );
        println!("{}", serde_json::json!({"ready":true,"provider":"cpu"}));
    } else if let Some(wav) = wav {
        println!("{}", yuekey_speech::transcribe_wav(&models, &wav)?);
    } else {
        yuekey_speech::serve(&models)?;
    }
    Ok(())
}
