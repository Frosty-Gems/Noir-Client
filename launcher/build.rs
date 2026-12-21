//! Build script: on Windows, embed the client icon into the launcher exes.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/noir-icon.rc");
    println!("cargo:rerun-if-changed=assets/noir-icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:warning=Skipping the exe icon: no MSVC resource compiler is set up");
        return;
    }
    let manifest =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let assets = manifest.join("assets");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let obj = out_dir.join("noir-icon.o");
    let mut errors = Vec::new();
    for tool in ["windres", "x86_64-w64-mingw32-windres", "llvm-windres"] {
        let result = Command::new(tool)
            .current_dir(&assets)
            .args(["--input", "noir-icon.rc", "--output-format=coff", "--output"])
            .arg(&obj)
            .output();
        match result {
            Ok(output) if output.status.success() => {
                let obj = std::fs::canonicalize(&obj).unwrap_or(obj);
                // Remove the `\\?\` prefix that canonicalize adds on Windows.
                let path = obj.display().to_string();
                let path = path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned();
                println!("cargo:rustc-link-arg-bins={path}");
                return;
            }
            Ok(output) => errors.push(format!(
                "{tool}: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )),
            Err(error) => errors.push(format!("{tool}: {error}")),
        }
    }
    println!(
        "cargo:warning=Could not embed the Windows icon ({}); the window icon still works",
        errors.join("; ")
    );
}
