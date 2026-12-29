use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};
fn install(args: &[String]) -> io::Result<()> {
    let (dest, options) = args
        .split_first()
        .ok_or_else(|| io::Error::other("Missing destination"))?;
    let dest = Path::new(dest);
    let profile = if options.iter().any(|s| s == "--release") {
        "release"
    } else {
        "debug"
    };
    let status = Command::new(env!("CARGO"))
        .args(["build", "-p", "dx_loader"])
        .args(options)
        .status()?;
    if !status.success() {
        return Err(io::Error::other("Build failed"));
    }
    fs::create_dir_all(dest.join("locales"))?;
    let exe = "deus_ex_sandbox.exe";
    let built = PathBuf::from(env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into()))
        .join(profile)
        .join(exe);
    if built.canonicalize()? != dest.canonicalize()?.join(exe) {
        fs::copy(built, dest.join(exe))?;
    }
    for file in [
        "README.md",
        "LICENSE-APACHE",
        "LICENSE-MIT",
        "docs/ja/DESIGN.md",
        "docs/compatibility/manifest_deus_ex_steam_ja.json",
    ] {
        fs::create_dir_all(dest.join(file).parent().unwrap())?;
        fs::copy(file, dest.join(file))?;
    }
    fs::copy(
        "crates/dx_loader/dist/locales/ja.json",
        dest.join("locales/ja.json"),
    )?;
    Ok(())
}
fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.first().is_some_and(|s| s == "install-bin") {
        return install(&args[1..]);
    }
    let mut root = PathBuf::from(dx_game::ROOT);
    if Path::new("test_games.json").exists() {
        let cfg: serde_json::Value = serde_json::from_slice(&fs::read("test_games.json")?)?;
        root = PathBuf::from(
            cfg["games"][0]["directory"]
                .as_str()
                .ok_or_else(|| io::Error::other("Missing games[0].directory"))?,
        );
    }
    let data = dx_game::data_dir();
    match args.first().map(String::as_str) {
        Some("prepare") => println!("{}", dx_game::prepare(&root, Default::default())?.display()),
        Some("export-text") => {
            fs::create_dir_all(&data)?;
            let path = data.join("translation.json");
            let count = dx_translation::export(&root.join("System"), &path)?;
            println!("{count} entries in {}", path.display());
        }
        _ => {
            return Err(io::Error::other(
                "Use prepare, export-text or install-bin <dir> [--release] [--locked]",
            ));
        }
    }
    Ok(())
}
