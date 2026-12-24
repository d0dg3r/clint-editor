//! Makes the tests load the FFmpeg they were linked against, never the one of the system.
//! Both can have the same library names, and the system's is often GPL.

use std::env;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    println!("cargo:rerun-if-changed=build.rs");
    let dir = PathBuf::from(env::var_os("FFMPEG_DIR").expect("FFMPEG_DIR is not set"));
    assert!(
        dir.join("include").is_dir(),
        "no FFmpeg in {}: run `cargo xtask fetch-ffmpeg`",
        dir.display()
    );
    match env::var("CARGO_CFG_TARGET_OS").unwrap().as_str() {
        // DT_RPATH instead of RUNPATH: it also applies to what the FFmpeg libraries load
        // themselves, and LD_LIBRARY_PATH cannot override it.
        "linux" => println!(
            "cargo:rustc-link-arg=-Wl,--disable-new-dtags,-rpath,{}",
            dir.join("lib").display()
        ),
        "windows" => copy_dlls(&dir.join("bin")),
        _ => {}
    }
}

/// Windows has no search path inside a program, so the DLLs go to two places.
fn copy_dlls(bin: &Path) {
    // Cargo adds link search paths below the target folder to PATH for `cargo run` and
    // `cargo test`, wherever it puts the programs.
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rustc-link-search=native={}", out.display());
    // Next to the app, so that it also starts without Cargo.
    let profile = out
        .ancestors()
        .find(|folder| folder.file_name().is_some_and(|name| name == "build"))
        .and_then(Path::parent)
        .expect("OUT_DIR is not below target/<profile>/build");
    for entry in std::fs::read_dir(bin).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "dll") {
            for folder in [&out, profile] {
                std::fs::copy(&path, folder.join(path.file_name().unwrap())).unwrap();
            }
        }
    }
}
