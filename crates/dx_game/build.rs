use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=renderer");
    // The renderer runs in UE1's 32-bit process, independent of the GUI target.
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("DXFrame.dll");
    let status = Command::new(env::var_os("RUSTC").unwrap())
        .args([
            "renderer/output.rs",
            "--edition=2024",
            "--target=i686-pc-windows-msvc",
            "--crate-type=cdylib",
            "-Copt-level=2",
            "-Cpanic=abort",
            "-Ctarget-feature=+crt-static",
            "-o",
        ])
        .arg(out)
        .status()
        .unwrap();
    assert!(status.success(), "Failed to build the 32-bit frame output");
}
