//! Lets the program find the FFmpeg it was linked against, as in `crates/editor/build.rs`
//! (link arguments only apply to the package that states them), tells it the version of its
//! package, and embeds the application
//! icon, product name and version on Windows. Shipped packages will need a path relative to the program instead.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    println!("cargo:rerun-if-env-changed=CLINT_VERSION");
    println!("cargo:rerun-if-changed=build.rs");
    // The strings are read into the program by a macro, which Cargo does not know of.
    println!("cargo:rerun-if-changed=locales");
    println!("cargo:rerun-if-changed=../../assets/icons/clint.ico");

    println!("cargo:rustc-env=CLINT_PACKAGE_VERSION={}", version());

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "linux"
        && let Ok(dir) = env::var("FFMPEG_DIR")
    {
        println!("cargo:rustc-link-arg=-Wl,--disable-new-dtags,-rpath,{dir}/lib");
    }
    if target_os == "windows" {
        embed_windows_resources();
    }
}

/// The version of the package, as in `packaging/version.sh`.
fn version() -> String {
    let version = env::var("CLINT_VERSION").unwrap_or_default();
    match version.strip_prefix('v').unwrap_or(&version) {
        "" => env::var("CARGO_PKG_VERSION").unwrap(),
        version => version.to_owned(),
    }
}

/// The product name and version Windows shows in the properties of the program. The signing
/// service compares them with those of the installer, which Inno Setup writes.
fn version_info(version: &str) -> String {
    // The numeric form has no place for "-rc.1"; the texts keep it.
    let numbers = version.split('-').next().unwrap().replace('.', ",");
    format!(
        r#"1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Clint"
      VALUE "FileVersion", "{version}"
      VALUE "OriginalFilename", "clint.exe"
      VALUE "ProductName", "Clint"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    )
}

/// Compiles a small `.rc` resource, so that Windows shows Clint's icon, name and version.
fn embed_windows_resources() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = manifest_dir.join("../../assets/icons/clint.ico");
    let Ok(icon) = icon.canonicalize() else {
        println!(
            "cargo:warning=Windows icon not found at {}; skipping icon embedding",
            icon.display()
        );
        return;
    };
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc_file = out_dir.join("clint.rc");
    // Strip the Windows verbatim prefix (`\\?\`) because `rc.exe` rejects it in quoted paths.
    let icon_str = icon.to_string_lossy();
    let clean_path = icon_str.strip_prefix(r"\\?\").unwrap_or(&icon_str);
    let escaped = clean_path.replace('\\', "\\\\");
    let script = format!("1 ICON \"{escaped}\"\n{}", version_info(&version()));
    if let Err(error) = fs::write(&rc_file, script) {
        println!("cargo:warning=cannot write Windows resource script: {error}");
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_env == "gnu" {
        let res_obj = out_dir.join("clint_res.o");
        let ok = Command::new("windres")
            .arg(&rc_file)
            .arg("-O")
            .arg("coff")
            .arg("-o")
            .arg(&res_obj)
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            println!("cargo:rustc-link-arg-bin=clint={}", res_obj.display());
        } else {
            println!(
                "cargo:warning=windres failed; Windows executable will not include an icon and version"
            );
        }
        return;
    }

    let Some(rc_bin) = find_windows_rc() else {
        println!(
            "cargo:warning=rc.exe not found; Windows executable will not include an icon and version"
        );
        return;
    };
    let res_file = out_dir.join("clint.res");
    let ok = Command::new(rc_bin)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_file)
        .arg(&rc_file)
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        println!("cargo:rustc-link-arg-bin=clint={}", res_file.display());
    } else {
        println!(
            "cargo:warning=rc.exe failed; Windows executable will not include an icon and version"
        );
    }
}

/// Looks for `rc.exe` on `PATH` or inside the standard Windows 10/11 SDK folders.
fn find_windows_rc() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86") => "x86",
        _ => "x64",
    };
    let kits_bin = env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"))
        .join(r"Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = fs::read_dir(kits_bin)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    versions.sort();
    versions.reverse();
    versions
        .into_iter()
        .map(|ver| ver.join(arch).join("rc.exe"))
        .find(|candidate| Path::new(candidate).is_file())
}
