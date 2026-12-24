//! FFmpeg is linked as a library, so only an LGPL build may be loaded (ADR 0003).
//! The system often has a GPL FFmpeg with the same library names.

#[test]
fn every_loaded_ffmpeg_library_is_lgpl() {
    let libraries = editor::ffmpeg_libraries();
    assert!(!libraries.is_empty());
    for library in libraries {
        assert!(
            library.license.starts_with("LGPL"),
            "{}: license is {:?}",
            library.name,
            library.license
        );
        for flag in ["--enable-gpl", "--enable-nonfree"] {
            assert!(
                !library.configuration.contains(flag),
                "{} was built with {flag}",
                library.name
            );
        }
    }
}

/// Also covers libraries that FFmpeg loads for itself, such as swresample.
#[cfg(target_os = "linux")]
#[test]
fn every_loaded_ffmpeg_library_comes_from_ffmpeg_dir() {
    let _ = editor::ffmpeg_libraries();
    let expected = std::fs::canonicalize(env!("FFMPEG_DIR")).unwrap();
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
    let loaded: Vec<&str> = maps
        .lines()
        .filter_map(|line| line.split_whitespace().nth(5))
        .filter(|path| {
            ["/libav", "/libsw", "/libpostproc"]
                .iter()
                .any(|name| path.contains(name))
        })
        .collect();
    assert!(!loaded.is_empty());
    for path in loaded {
        assert!(
            std::path::Path::new(path).starts_with(&expected),
            "{path} is not from {}",
            expected.display()
        );
    }
}
