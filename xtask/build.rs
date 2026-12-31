fn main() {
    println!(
        "cargo:rustc-env=YUEKEY_TARGET={}",
        std::env::var("TARGET").unwrap()
    );
}
