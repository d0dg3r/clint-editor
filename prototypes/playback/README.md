# PROTOTYPE: playback and seeking

Throwaway code for ADR 0002 and ADR 0003. Never merge it.

1. Does GPUI plus one wgpu engine play a smooth 1080p preview with a main track and two video overlays, although every frame goes through main memory?
2. Is FFmpeg as a program fast enough, or does the preview need the library?

## Run

```sh
cargo run --release                       # window: play, drag the bar, switch decoder, preview size and clips
cargo run --release -- bench              # measurements without a window
cargo run --release -- --auto             # measurements through the window
./notebook.sh <host>                      # copy to another Linux machine
```

Options: `--decoders library/vaapi,program/cpu:4` (`:4` = threads per track), `--clips h264-gop30,h264-gop250,hevc-gop30`, `--preview 1080|720|540`.
The first start creates the test clips in `media/` (780 MB, about two minutes).

## Limits, agreed before measuring

Seek: median at most 150 ms, 95% under 300 ms, up to the finished picture. Playback: at most 1% dropped, no gap over 100 ms. Dragging the playhead: at least 10 pictures per second.

## Results (2026-12-24)

Three 1080p30 tracks. "Drag" is exact / nearest key frame. H.264 with a key frame every second unless noted.

Notebook: i7-8665U, UHD 620 (2019), power-saver profile

| Decoder | Seek median / 95% | Dropped | Drag | Limits |
|---|---|---|---|---|
| library, VAAPI | 75 / 138 ms | 0% | 6.8 / 22.5 | pass, with key frames while dragging |
| library, CPU | 524 / 985 ms | 14.4% | 1.2 / 3.8 | fail |
| program, VAAPI | 660 / 832 ms | 0% | 1.2 / 1.5 | fail |
| program, CPU | 1139 / 1477 ms | 39.4% | 0.8 / 1.2 | fail |
| library, VAAPI, HEVC | 68 / 131 ms | 0% | 7.5 / 19.8 | pass |
| library, VAAPI, key frame every 250 frames | 603 / 814 ms | 0% | 2.0 / 19.5 | fail (seek) |

Desktop: i7-12700K, RTX 3080

| Decoder | Seek median / 95% | Dropped | Drag | Limits |
|---|---|---|---|---|
| library, CPU | 58 / 90 ms | 0% | 35 / not measured | pass |
| library, CUDA | 69 / 137 ms | 0% | 12.2 / 52.8 | pass |
| program, CPU | 156 / 193 ms | 0% | 6.0 / not measured | fail |
| program, CUDA | 511 / 577 ms | 0% | 1.8 / 2.5 | fail |

Through the GPUI window, library, key frames while dragging. Seek times end one redraw after the picture is drawn.

| Machine, preview | Seek median / 95% | Dropped | Longest gap | Drag | Limits |
|---|---|---|---|---|---|
| Notebook, 1080p | 135 / 185 ms | 1.7% (0.8% in an earlier run) | 63 ms | 18 | just misses |
| Notebook, 720p | 125 / 166 ms | 0.3% | 43 ms | 22 | pass |
| Desktop, 1080p, CPU decoding | 91 / 158 ms | 0.3% | 42 ms | 29 | pass |

## Verdict

- **ADR 0002 holds.** The way through main memory costs about 15 ms per 1080p frame on the notebook, of 33 ms available. In power-saver mode the preview has to drop to 720p, which was agreed as acceptable.
- **ADR 0003 holds: library for decoding.** Starting processes alone breaks the seek limit on both machines, and GPU decoding makes it worse because every process sets up the GPU again.

## What the real engine must do

- Decode on the GPU. On the notebook the CPU cannot keep up with three tracks. The CPU path is only a fallback and needs something extra there, such as smaller proxy files.
- Show the nearest key frame while dragging and the exact picture on release.
- Do the same on a click: clips with rare key frames take about 600 ms to the exact picture.
- Survive failed GPU frames. VAAPI on the notebook failed to hand over single frames (4 in one run, the first try crashed on it). Plain `ffmpeg` played the same clips without errors; the cause is unknown.
- Call `drop_image` for every replaced frame, otherwise GPUI keeps them all.

## Not covered

Windows, sound, 4K and 60 fps sources, cuts between clips, effects, and an LGPL-only FFmpeg build. The clips are synthetic. The program was not measured with rare key frames.
