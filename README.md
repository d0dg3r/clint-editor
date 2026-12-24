<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="assets/logo/banner-light.svg">
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/banner.svg">
    <img src="assets/logo/banner.svg" alt="Clint: Clips Lined-up In No Time" width="720">
  </picture>
</p>

**Clint** is a simple video editor for people who have never edited a video. Line up your clips, add text and music, export the film. The name says it: **C**lips **L**ined-up **I**n **N**o **T**ime.

> **Status: planning.** There is no usable version yet. The technical basis is decided and measured, the interface comes next.

## What version 1 will do

- Import videos, photos and sound, also by drag and drop
- Reorder, trim, split, rotate and change the speed of clips
- Overlays (picture-in-picture, logos), texts and title cards
- Transitions, picture effects, volume and fades
- Export as MP4 for 1080p, 4K, vertical video, or a small file for sending
- Undo and autosave

It will run on Linux and Windows, in German and English. macOS is planned for later.

## How it is built

| Part | Choice | Why |
|---|---|---|
| Editing model | One gapless main track, everything else is anchored to it | [ADR 0001](docs/adr/0001-main-track-with-anchored-overlays.md) |
| Interface and rendering | Rust, GPUI and one wgpu engine for preview and export | [ADR 0002](docs/adr/0002-gpui-and-one-wgpu-engine.md) |
| Video formats | FFmpeg as a library for decoding, as a program for encoding | [ADR 0003](docs/adr/0003-ffmpeg-library-and-program.md) |

[GLOSSARY.md](GLOSSARY.md) explains the terms used in the code, the docs and the issues.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). AI agents follow [AGENTS.md](AGENTS.md).

## Credits

The feature set is inspired by Gerbera Studio (MIT).

## License

[MIT](LICENSE)
