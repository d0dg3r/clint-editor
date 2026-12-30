---
status: accepted
---

# FFmpeg as a library for decoding, as a program for encoding

Overlays require decoding several videos at once, and seeking in the preview must be fast. Preview and import therefore use FFmpeg as an LGPL library. Export encodes through the separate FFmpeg program so that x264 and x265 (GPL) are not linked into the MIT-licensed app.

The [prototype](https://github.com/d0dg3r/clint-editor/blob/0bca7c5/prototypes/playback/README.md) on branch `prototype/tech` compared this with using FFmpeg only as a program, with three H.264 tracks in 1080p. The agreed limits were a median seek of 150 ms, 95% of seeks under 300 ms, at most 1% dropped frames, and 10 pictures per second while dragging the playhead. On a 2019 notebook with integrated graphics, only the library with GPU decoding met them:

| Decoder | Seek median / 95% | Dropped | Pictures per second while dragging |
|---|---|---|---|
| library, GPU | 75 / 138 ms | 0% | 22.5 |
| library, CPU | 524 / 985 ms | 14.4% | 3.8 |
| program, GPU | 660 / 832 ms | 0% | 1.5 |
| program, CPU | 1139 / 1477 ms | 39.4% | 1.2 |

The program also missed the limits on a desktop with an i7-12700K and an RTX 3080.

The app with its LGPL-only FFmpeg build (nightly of 2026-12-25) was measured on the same notebook in [#5](https://github.com/d0dg3r/clint-editor/issues/5), with one track, GPU decoding (VAAPI) and the balanced power profile. It met all limits; for rare key frames the seek limits apply to the first picture shown:

| Source | First picture, median / 95% | Exact picture, median / 95% | Dropped | Pictures per second while dragging |
|---|---|---|---|---|
| 1080p, 30 fps | 40 / 48 ms | 61 / 77 ms | 0% | 51.5 |
| 1080p, 60 fps | 45 / 66 ms | 67 / 95 ms | 0% | 57.2 |
| 4K, 30 fps | 96 / 122 ms | 139 / 166 ms | 0% | 28.0 |
| 1080p, a key frame every 10 s | 51 / 54 ms | 207 / 363 ms | 0% | 31.2 |
| eight clips of 3 s, 30 and 60 fps | 50 / 107 ms | 82 / 131 ms | 0% | 46.2 |

A film of 33 seconds exported there played in mpv with picture and sound in step.

The same films were measured on 2026-12-30 on Windows 11 ARM (Snapdragon X Plus, Adreno X1-45) with `clint-0.1.0-rc.2-windows-arm64`, one track and GPU decoding (D3D11VA). All limits were met; for rare key frames the seek limits apply to the first picture shown:

| Source | First picture, median / 95% | Exact picture, median / 95% | Dropped | Pictures per second while dragging |
|---|---|---|---|---|
| 1080p, 30 fps | 33 / 50 ms | 50 / 50 ms | 0% | 59.2 |
| 1080p, 60 fps | 33 / 34 ms | 50 / 50 ms | 0% | 59.8 |
| 4K, 30 fps | 50 / 50 ms | 65 / 67 ms | 0% | 40.2 |
| 1080p, a key frame every 10 s | 33 / 33 ms | 533 / 949 ms | 0% | 59.8 |
| eight clips of 3 s, 30 and 60 fps | 100 / 116 ms | 150 / 250 ms | 0% | 50.2 |

A film of 33 seconds exported there decoded completely with the FFmpeg that comes with Clint. The owner checked sound by ear and playback in a common player on Windows and reported nothing wrong. That build did not shrink pictures on the graphics card: `scale_d3d11` rejected the options `w` and `h` ([#53](https://github.com/d0dg3r/clint-editor/issues/53)). With `width` and `height` the same filter still failed on that graphics card, because it could not open the textures it scales into. A later build, not yet released, decodes with D3D12VA and shrinks with `scale_d3d12`. Measured again on 2026-12-30 on the same machine, one track, it met the limits and dropped no picture:

| Source | First picture, median / 95% | Exact picture, median / 95% | Dropped | Pictures per second while dragging |
|---|---|---|---|---|
| 1080p, 30 fps | 33 / 33 ms | 50 / 50 ms | 0% | 59.8 |
| 1080p, 60 fps | 33 / 33 ms | 50 / 50 ms | 0% | 59.8 |
| 4K, 30 fps | 50 / 50 ms | 50 / 65 ms | 0% | 38.8 |
| 1080p, a key frame every 10 s | 33 / 33 ms | 450 / 950 ms | 0% | 59.8 |
| eight clips of 3 s, 30 and 60 fps | 50 / 116 ms | 133 / 234 ms | 0% | 52.5 |

## Considered Options

- **Program only** (as in Gerbera Studio): simpler and isolated from crashes, but every seek restarts processes.
- **Library only**: with x264/x265, the GPL applies to the shipped package.
- **GStreamer**: a large package on Windows, and formats depend on plugins.
- **Operating system decoders**: two separate implementations with different formats.

## Consequences

- The preview decodes on the GPU. Weak machines without a usable GPU decoder need something extra, such as smaller proxy files.
- While dragging, the preview shows the nearest key frame and the exact picture on release. Showing exact pictures throughout reached only 7 per second on the notebook.
- In videos with rare key frames, reaching the exact picture takes about 600 ms on the notebook, so a click should show the key frame first as well.
- Playback must survive single frames that the GPU fails to hand over, as seen with VAAPI on the notebook. The cause is unknown.
