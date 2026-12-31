fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/windows-data/YueKey.res");
    println!("cargo::rerun-if-changed={}", icon.display());
    if icon.is_file() {
        println!("cargo::rustc-link-arg-bin=YueKey={}", icon.display());
    } else {
        println!("cargo::warning=Build windows-data before packaging to embed the YueKey icon");
    }
}
