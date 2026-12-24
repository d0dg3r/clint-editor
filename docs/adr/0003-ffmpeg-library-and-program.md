---
status: proposed
---

# FFmpeg as a library for decoding, as a program for encoding

Overlays require decoding several videos at once, and seeking in the preview must be fast. Preview and import therefore use FFmpeg as an LGPL library. Export encodes through the separate FFmpeg program so that x264 and x265 (GPL) are not linked into the MIT-licensed app.

The prototype measures this against using FFmpeg only as a program, with three tracks in 1080p. If that is fast enough, the simpler approach wins.

## Considered Options

- **Program only** (as in Gerbera Studio): simpler and isolated from crashes, but every seek restarts processes.
- **Library only**: with x264/x265, the GPL applies to the shipped package.
- **GStreamer**: a large package on Windows, and formats depend on plugins.
- **Operating system decoders**: two separate implementations with different formats.
