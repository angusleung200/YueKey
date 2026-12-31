fn main() -> anyhow::Result<()> {
    let path = std::env::args_os()
        .nth(1)
        .expect("provide a directory for screenshots");
    println!("{:?}", yuekey_ui::self_test(std::path::Path::new(&path))?);
    Ok(())
}
