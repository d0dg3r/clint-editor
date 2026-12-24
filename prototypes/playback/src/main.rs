//! PROTOTYPE, throwaway. See README.md for the question and how to run it.
mod bench;
mod compose;
mod decode;
mod engine;
mod gui;
mod media;

use decode::{Backend, DecodeConfig};
use engine::Setup;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let list = |name: &str, default: &str| value(name).unwrap_or(default.into()).split(',').map(String::from).collect::<Vec<_>>();
    media::ensure();

    // "library/cpu", "library/cpu:4" (threads per track) or "program/cuda"
    let decoder = |name: &str| {
        let (backend, how) = name.split_once('/').unwrap_or((name, "cpu"));
        let (how, threads) = how.split_once(':').unwrap_or((how, "0"));
        DecodeConfig {
            backend: if backend == "program" { Backend::Program } else { Backend::Library },
            hw: (how != "cpu").then(|| how.to_string()),
            threads: threads.parse().unwrap(),
        }
    };
    let default_hw = if cfg!(windows) { "d3d11va" } else if std::path::Path::new("/proc/driver/nvidia").exists() { "cuda" } else { "vaapi" };
    let size = match value("--preview").as_deref() { Some("720") => 1, Some("540") => 2, _ => 0 };
    let decoders = list("--decoders", "library/cpu:4,program/cpu:4");
    let clips = list("--clips", "h264-gop30");

    if flag("bench") {
        bench::header();
        for variant in &clips {
            for d in &decoders {
                bench::run(Setup { decode: decoder(d), variant: variant.clone() }, [(1920, 1080), (1280, 720), (960, 540)][size]);
            }
        }
    } else {
        gui::run(clips[0].clone(), decoder(&list("--decoders", "library/cpu:4")[0]), Some(value("--hw").unwrap_or(default_hw.into())), size, flag("--auto"));
    }
}
