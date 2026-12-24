//! Lets the program find the FFmpeg it was linked against, as in `crates/editor/build.rs`
//! (link arguments only apply to the package that states them). Shipped packages will need
//! a path relative to the program instead.

fn main() {
    println!("cargo:rerun-if-env-changed=FFMPEG_DIR");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap() == "linux"
        && let Ok(dir) = std::env::var("FFMPEG_DIR")
    {
        println!("cargo:rustc-link-arg=-Wl,--disable-new-dtags,-rpath,{dir}/lib");
    }
}
