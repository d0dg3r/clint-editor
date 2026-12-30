//! Project tasks. `cargo xtask fetch-ffmpeg` downloads the pinned LGPL build of
//! FFmpeg into `third_party/ffmpeg` and verifies its checksum.
//! `cargo xtask fetch-whisper` downloads the pinned whisper.cpp source, checks
//! its checksum and builds the Whisper program into `third_party/whisper`.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, io};

/// A month-end build: BtbN keeps those for two years, other days for two weeks.
const RELEASE: &str =
    "https://github.com/BtbN/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45";

/// Official whisper.cpp release. GitHub publishes the source, not a binary.
const WHISPER_VERSION: &str = "1.9.6";
const WHISPER_ARCHIVE: &str = "whisper.cpp-1.9.6.tar.gz";
const WHISPER_URL: &str = "https://github.com/ggml-org/whisper.cpp/archive/refs/tags/v1.9.6.tar.gz";
const WHISPER_SHA256: &str = "7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445";
/// Changing the build flags rebuilds the program even if the source is the same.
const WHISPER_RECIPE: &str = "whisper.cpp-1.9.6-cpu-static-2";

/// File name and SHA-256 of the archive for this system.
fn archive() -> Result<(&'static str, &'static str), String> {
    match (env::consts::OS, env::consts::ARCH) {
        ("linux", "x86_64") => Ok((
            "ffmpeg-n9.1-7-gb19b76de55-linux64-lgpl-shared-9.1.tar.xz",
            "aa4a7da5ba80ffa819dd4eed785a40a5b3e28b513d72e48670208ec8f2afbbfc",
        )),
        ("linux", "aarch64") => Ok((
            "ffmpeg-n9.1-7-gb19b76de55-linuxarm64-lgpl-shared-9.1.tar.xz",
            "db3966c106193787308e1fcbdd3d5357f837c1fc51c3d48c2275fcc912ea9f59",
        )),
        ("windows", "x86_64") => Ok((
            "ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1.zip",
            "6a8af335105d39a89a4314b03d913e5e2d37a54301ba3c88e9d4a02b04fdced7",
        )),
        ("windows", "aarch64") => Ok((
            "ffmpeg-n9.1-7-gb19b76de55-winarm64-lgpl-shared-9.1.zip",
            "91171f33f07b04caa67289f8b84f95f67f33ced6a508def30188d635eb081a8e",
        )),
        (os, arch) => Err(format!("no pinned FFmpeg build for {os} on {arch}")),
    }
}

fn main() -> Result<(), String> {
    match env::args().nth(1).as_deref() {
        Some("fetch-ffmpeg") => fetch_ffmpeg(),
        Some("fetch-whisper") => fetch_whisper(),
        _ => Err("usage: cargo xtask fetch-ffmpeg|fetch-whisper".into()),
    }
}

fn third_party() -> Result<PathBuf, String> {
    Ok(Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("xtask has no parent folder")?
        .join("third_party"))
}

fn fetch_ffmpeg() -> Result<(), String> {
    let (name, sha256) = archive()?;
    let third_party = third_party()?;
    let target = third_party.join("ffmpeg");
    let marker = target.join(".archive");
    if fs::read_to_string(&marker).is_ok_and(|found| found == name) {
        println!("FFmpeg is already there: {}", target.display());
        return Ok(());
    }

    let file = download(&third_party, name, sha256, &format!("{RELEASE}/{name}"))?;

    let unpacked = third_party.join("unpack");
    remove_dir(&unpacked)?;
    fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
    run(Command::new(system_tool("tar"))
        .arg("-xf")
        .arg(&file)
        .arg("-C")
        .arg(&unpacked))?;
    // The archive holds exactly one folder.
    let folder = fs::read_dir(&unpacked)
        .map_err(|e| e.to_string())?
        .next()
        .ok_or("the archive is empty")?
        .map_err(|e| e.to_string())?
        .path();
    remove_dir(&target)?;
    fs::rename(folder, &target).map_err(|e| e.to_string())?;
    fs::write(&marker, name).map_err(|e| e.to_string())?;
    remove_dir(&unpacked)?;
    println!("FFmpeg is ready: {}", target.display());
    Ok(())
}

fn fetch_whisper() -> Result<(), String> {
    if env::consts::OS != "linux" && env::consts::OS != "windows" {
        return Err(format!("no Whisper program build for {}", env::consts::OS));
    }
    let third_party = third_party()?;
    let target = third_party.join("whisper");
    let program = target.join(format!("whisper-cli{}", env::consts::EXE_SUFFIX));
    let marker = target.join(".archive");
    if program.is_file() && fs::read_to_string(&marker).is_ok_and(|found| found == WHISPER_RECIPE) {
        println!("Whisper is already there: {}", program.display());
        return Ok(());
    }

    let file = download(&third_party, WHISPER_ARCHIVE, WHISPER_SHA256, WHISPER_URL)?;

    let unpacked = third_party.join("unpack-whisper");
    remove_dir(&unpacked)?;
    fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
    run(Command::new(system_tool("tar"))
        .arg("-xf")
        .arg(&file)
        .arg("-C")
        .arg(&unpacked))?;
    let source = fs::read_dir(&unpacked)
        .map_err(|e| e.to_string())?
        .next()
        .ok_or("the archive is empty")?
        .map_err(|e| e.to_string())?
        .path();

    let build = third_party.join("whisper-build");
    remove_dir(&build)?;
    let mut cmake = Command::new("cmake");
    cmake.arg("-S").arg(&source).arg("-B").arg(&build).args([
        "-DCMAKE_BUILD_TYPE=Release",
        "-DBUILD_SHARED_LIBS=OFF",
        // MSVC on ARM cannot name a lower CPU baseline, so whisper.cpp refuses
        // GGML_NATIVE=OFF there. Elsewhere the program must not depend on the
        // build machine's CPU.
        if cfg!(all(windows, target_arch = "aarch64")) {
            "-DGGML_NATIVE=ON"
        } else {
            "-DGGML_NATIVE=OFF"
        },
        "-DGGML_OPENMP=OFF",
        "-DGGML_BLAS=OFF",
        "-DGGML_CCACHE=OFF",
        "-DWHISPER_BUILD_TESTS=OFF",
        "-DWHISPER_BUILD_SERVER=OFF",
        "-DWHISPER_BUILD_EXAMPLES=ON",
        "-DWHISPER_SDL2=OFF",
        "-DWHISPER_CURL=OFF",
        "-DWHISPER_COMMON_FFMPEG=OFF",
        "-DWHISPER_BUILD_IS_DEV=OFF",
    ]);
    if cfg!(windows) {
        cmake.arg("-DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded");
    }
    run(&mut cmake)?;
    let jobs = std::thread::available_parallelism()
        .map(|n| n.get().to_string())
        .unwrap_or_else(|_| "1".into());
    run(Command::new("cmake")
        .arg("--build")
        .arg(&build)
        .args([
            "--config",
            "Release",
            "--target",
            "whisper-cli",
            "--parallel",
        ])
        .arg(&jobs))?;

    let built = built_whisper(&build)?;
    fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    fs::copy(&built, &program).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    fs::copy(source.join("LICENSE"), target.join("LICENSE.txt")).map_err(|e| e.to_string())?;
    fs::write(&marker, WHISPER_RECIPE).map_err(|e| e.to_string())?;
    remove_dir(&unpacked)?;
    remove_dir(&build)?;
    println!("Whisper {WHISPER_VERSION} is ready: {}", program.display());
    Ok(())
}

fn built_whisper(build: &Path) -> Result<PathBuf, String> {
    let name = format!("whisper-cli{}", env::consts::EXE_SUFFIX);
    for candidate in [
        build.join("bin").join(&name),
        build.join("bin").join("Release").join(&name),
        build.join("Release").join(&name),
    ] {
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(format!(
        "the Whisper build did not produce {name} in {}",
        build.display()
    ))
}

fn download(third_party: &Path, name: &str, sha256: &str, url: &str) -> Result<PathBuf, String> {
    let downloads = third_party.join("downloads");
    fs::create_dir_all(&downloads).map_err(|e| e.to_string())?;
    let file = downloads.join(name);
    if checksum(&file).is_ok_and(|found| found == sha256) {
        println!("Using {}", file.display());
    } else {
        println!("Downloading {name}");
        run(Command::new(system_tool("curl"))
            .args(["--fail", "--location", "--retry", "3", "--output"])
            .arg(&file)
            .arg(url))?;
        let found = checksum(&file).map_err(|e| e.to_string())?;
        if found != sha256 {
            let _ = fs::remove_file(&file);
            return Err(format!(
                "checksum of {name} is {found}, expected {sha256}; file deleted"
            ));
        }
    }
    Ok(file)
}

/// On Windows, take curl and tar from System32: the tar of Git Bash cannot read zip files.
fn system_tool(name: &str) -> PathBuf {
    match env::var_os("SystemRoot") {
        Some(root) if cfg!(windows) => Path::new(&root)
            .join("System32")
            .join(format!("{name}.exe")),
        _ => name.into(),
    }
}

fn run(command: &mut Command) -> Result<(), String> {
    let status = command.status().map_err(|e| format!("{command:?}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{command:?}: {status}"))
    }
}

fn checksum(file: &Path) -> io::Result<String> {
    let mut hasher = Sha256::new();
    io::copy(&mut fs::File::open(file)?, &mut hasher)?;
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn remove_dir(dir: &Path) -> Result<(), String> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}
