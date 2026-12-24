//! Makes the tests load the FFmpeg they were linked against, never the one of the system.
//! Both can have the same library names, and the system's is often GPL.

use std::env;
use std::path::PathBuf;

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

/// Windows looks next to the program first, so copy the DLLs beside the app and the tests.
fn copy_dlls(bin: &std::path::Path) {
    // OUT_DIR is target/<profile>/build/<package>-<hash>/out.
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let profile = out.ancestors().nth(3).expect("unexpected OUT_DIR");
    for entry in std::fs::read_dir(bin).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "dll") {
            let name = path.file_name().unwrap();
            for folder in [profile.to_path_buf(), profile.join("deps")] {
                std::fs::create_dir_all(&folder).unwrap();
                std::fs::copy(&path, folder.join(name)).unwrap();
            }
        }
    }
}
