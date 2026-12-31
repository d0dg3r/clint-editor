# Packages and releases

| System | Package | FFmpeg libraries | `ffmpeg` program for the export | Whisper program |
|---|---|---|---|---|
| Windows 10 and 11, x64 and ARM | `…-windows-…-setup.exe`, installs per user | in the package | in the package | in the package |
| Debian 12, Ubuntu 22.04 and newer, x86_64 and ARM | `.deb` | in the package | from the system | in the package |
| Fedora, x86_64 and ARM | `.rpm` | in the package | in the package | in the package |
| Arch, x86_64 and ARM | `.pkg.tar.zst` | in the package | from the system | in the package |
| Other Linux systems, x86_64 and ARM | `.flatpak` | in the package | in the package | in the package |

The libraries are the pinned LGPL build from `xtask/src/main.rs` everywhere (ADR 0003). The systems' own FFmpeg is GPL or has another version. The program comes from the system where that one has x264, which gives better pictures than the OpenH264 of the LGPL build. Every package ships the Whisper program from the pinned whisper.cpp source (ADR 0005). The speech model is not in the package.

## Make a release

1. Set `version` in `Cargo.toml` (`[workspace.package]`), run `cargo check` so that `Cargo.lock` follows, and merge that into `main`.
2. Tag it: `git tag v0.1.0 && git push origin v0.1.0`. A tag such as `v0.1.0-rc.1` becomes a pre-release.

`.github/workflows/build.yml` then builds every package, installs each one on a fresh system, exports a short film with it and opens the window. Only if all of that works does it publish the release. Pull requests that change the packaging run the same without publishing.

## Nightly

`.github/workflows/nightly.yml` does the same every night for `main` if it has changed, and replaces the pre-release `nightly`. To start it by hand: `gh workflow run nightly.yml`. On another branch it only builds, and the packages are attached to the run.

## Build packages yourself

```sh
packaging/linux/package.sh deb rpm arch flatpak    # Linux, any selection
packaging\windows\package.ps1                      # Windows, in PowerShell 7
```

The results are in `dist/`. Each script names the tools it needs at its top. A Linux package only runs on systems whose glibc is at least as new as the one of the computer that built it. To test one, see `packaging/linux/test-package.sh` (in a container) and `packaging/linux/test-flatpak.sh`.

Name, app ID and descriptions of all packages are in `packaging/app.env`.

## Not there yet

- The packages are not signed, so Windows warns about an unknown publisher at the first start.
- There is no package repository. Clint says when there is a new version, except as a Flatpak, but it is downloaded and installed over the old one by hand.
- The Arch package for ARM is built but not tested, because there is no official Arch image for ARM.
