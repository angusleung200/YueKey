use crate::copy;
use anyhow::{Context, Result, ensure};
#[cfg(target_os = "linux")]
use flate2::{Compression, write::GzEncoder};
use std::{collections::BTreeSet, fs, path::Path, process::Command};
use walkdir::WalkDir;
use yuekey_core::VERSION;
use yuekey_speech::digest;

pub fn licenses(dir: &Path) -> Result<()> {
    let command = Command::new("cargo")
        .args([
            "metadata",
            "--locked",
            "--format-version",
            "1",
            "--filter-platform",
            crate::TARGET,
        ])
        .output()?;
    ensure!(
        command.status.success(),
        "cargo metadata: {}",
        String::from_utf8_lossy(&command.stderr)
    );
    let metadata: serde_json::Value = serde_json::from_slice(&command.stdout)?;
    let mut rows = Vec::new();
    fs::create_dir_all(dir)?;
    for item in metadata["packages"]
        .as_array()
        .context("Missing packages")?
    {
        if item["source"].is_null() {
            continue;
        }
        let name = format!(
            "{}-{}",
            item["name"].as_str().unwrap(),
            item["version"].as_str().unwrap()
        );
        let source = Path::new(item["manifest_path"].as_str().unwrap())
            .parent()
            .unwrap();
        let license = item["license"].as_str().unwrap_or("See license file");
        rows.push(format!("{name}\t{license}\n"));
        for entry in fs::read_dir(source)? {
            let e = entry?;
            let file = e.file_name().to_string_lossy().to_ascii_lowercase();
            if ["licen", "copying", "notice", "copyright"]
                .iter()
                .any(|s| file.starts_with(s))
            {
                copy(e.path(), dir.join(&name).join(e.file_name()))?;
            }
        }
    }
    rows.sort();
    fs::write(dir.join("cargo-licenses.tsv"), rows.concat())?;
    Ok(())
}

pub fn audit(dir: &Path) -> Result<()> {
    for entry in WalkDir::new(dir) {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        ensure!(
            ![".py", ".pyc", ".pyo", ".pyd", ".pyz"]
                .iter()
                .any(|ext| name.ends_with(ext))
                && !name.starts_with("libpython")
                && !name.starts_with("python3")
                && !name.contains("pyinstaller")
                && !matches!(
                    name.as_str(),
                    "python.exe"
                        | "__pycache__"
                        | "site-packages"
                        | "pyvenv.cfg"
                        | "pyproject.toml"
                        | "requirements.txt"
                ),
            "Unexpected Python component: {}",
            entry.path().display()
        );
    }
    Ok(())
}
#[cfg(target_os = "linux")]
pub fn source() -> Result<()> {
    crate::data::verify(false)?;
    let output = Command::new("git").args(["ls-files", "-z"]).output()?;
    ensure!(output.status.success(), "Cannot enumerate source files");
    let mut paths = BTreeSet::new();
    for path in std::str::from_utf8(&output.stdout)?
        .split('\0')
        .filter(|s| !s.is_empty())
    {
        paths.insert(Path::new(path).to_owned());
    }
    ensure!(
        paths.contains(Path::new("LICENSE")) && paths.contains(Path::new("Cargo.lock")),
        "Build source archives from a committed checkout"
    );
    for e in WalkDir::new("build/sources") {
        let e = e?;
        if e.file_type().is_file() {
            paths.insert(e.into_path());
        }
    }
    fs::create_dir_all("dist")?;
    let root = format!("YueKey-{VERSION}");
    let archive = GzEncoder::new(
        fs::File::create(format!("dist/{root}-source.tar.gz"))?,
        Compression::default(),
    );
    let mut builder = tar::Builder::new(archive);
    for path in paths {
        builder.append_path_with_name(&path, Path::new(&root).join(&path))?;
    }
    builder.into_inner()?.finish()?;
    Ok(())
}

pub fn checksums(dir: &Path) -> Result<()> {
    let mut expected = BTreeSet::from([format!("YueKey-{VERSION}-source.tar.gz")]);
    for arch in ["amd64", "arm64"] {
        expected.insert(format!("yuekey_{VERSION}-1_{arch}.deb"));
    }
    for arch in ["x64", "x86", "arm64"] {
        for suffix in [".zip", "-setup.exe"] {
            expected.insert(format!("YueKey-{VERSION}-windows-{arch}{suffix}"));
        }
    }
    let mut files = BTreeSet::new();
    for file in fs::read_dir(dir)? {
        let file = file?;
        if file.file_type()?.is_file()
            && matches!(
                file.path().extension().and_then(|s| s.to_str()),
                Some("zip" | "deb" | "gz" | "exe")
            )
        {
            files.insert(file.file_name().to_string_lossy().into_owned());
        }
    }
    ensure!(
        expected == files,
        "Unexpected release file set: {:?}",
        expected.symmetric_difference(&files).collect::<Vec<_>>()
    );
    let mut manifest = String::new();
    for name in files {
        manifest.push_str(&format!("{}  {name}\n", digest(&dir.join(&name))?));
    }
    fs::write(dir.join("SHA256SUMS"), manifest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audit_rejects_frozen_and_source_runtime() -> Result<()> {
        let temp = tempfile::tempdir()?;
        audit(temp.path())?;
        for name in [
            "libpython3.14.so",
            "python312.dll",
            "example.py",
            "extension.pyd",
            "something.pyc",
        ] {
            fs::write(temp.path().join(name), b"bad")?;
            assert!(audit(temp.path()).is_err());
            fs::remove_file(temp.path().join(name))?;
        }
        assert!(checksums(temp.path()).is_err());
        Ok(())
    }
}
