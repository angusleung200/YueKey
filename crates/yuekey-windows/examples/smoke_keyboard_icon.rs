#[cfg(windows)]
mod common;
fn main() -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        use anyhow::Context;
        common::guard()?;
        let mut args = std::env::args_os().skip(1);
        let output = std::path::PathBuf::from(args.next().context(
            "Usage: smoke_keyboard_icon OUTPUT EXPECTED_ICON RESOURCES [--restore BACKUPS]",
        )?);
        let expected = std::path::PathBuf::from(args.next().context("Missing expected ICO")?);
        let resources =
            std::path::PathBuf::from(args.next().context("Missing resource directory")?);
        common::icons::verify_visuals(&output, &expected, &resources)?;
        if args.next().is_some() {
            let original = serde_json::from_slice(&std::fs::read(
                args.next().context("Missing icon backup JSON")?,
            )?)?;
            common::icons::verify_restore(&output, &original, &resources)?;
        }
        println!(
            "PASS native keyboard icon pixels, registrations and requested restoration checks"
        );
        Ok(())
    }
    #[cfg(not(windows))]
    {
        anyhow::bail!("Requires a disposable Windows Actions runner")
    }
}
