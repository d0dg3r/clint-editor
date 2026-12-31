//! What the operating system is called, for the report.

/// The name and version of the system and the kind of processor.
pub fn name() -> String {
    let package = if is_flatpak() { ", Flatpak" } else { "" };
    format!("{}, {}{package}", version(), std::env::consts::ARCH)
}

/// Whether the app was installed as a Flatpak.
pub fn is_flatpak() -> bool {
    std::env::var_os("FLATPAK_ID").is_some()
}

#[cfg(windows)]
fn version() -> String {
    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // Unlike GetVersionEx, this does not pretend to be an older Windows. It cannot fail.
    unsafe { RtlGetVersion(&mut version) };
    format!(
        "Windows {}.{}.{}",
        version.dwMajorVersion, version.dwMinorVersion, version.dwBuildNumber
    )
}

#[cfg(not(windows))]
fn version() -> String {
    // The first is the system around a Flatpak.
    ["/run/host/os-release", "/etc/os-release"]
        .iter()
        .filter_map(|file| std::fs::read_to_string(file).ok())
        .find_map(|release| {
            let name = release
                .lines()
                .find_map(|line| line.strip_prefix("PRETTY_NAME="))?;
            Some(name.trim_matches('"').to_owned())
        })
        .unwrap_or_else(|| std::env::consts::OS.to_owned())
}
