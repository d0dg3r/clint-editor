<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="assets/logo/banner-light.svg">
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/banner.svg">
    <img src="assets/logo/banner.svg" alt="Clint: Clips Lined-up In No Time" width="720">
  </picture>
</p>

**Clint** is a simple video editor for people who have never edited a video. Line up your clips, add text and music, export the film. The name says it: **C**lips **L**ined-up **I**n **N**o **T**ime.

> **Status: testing.** Version 1 is built and is being tried out. There is no release yet.

## Why Clint

**Remember Windows Movie Maker?** You dropped in your holiday clips, added a song and had a film the same evening. Microsoft retired it in January 2017, and many editors since then have been built for people who already know how to edit. Clint brings that simplicity back: a new, open source editor in the same spirit, for Windows and Linux.

**Built in Rust.** The app and its rendering engine are written in Rust, and the graphics card draws both the preview and the exported film. Rust is fast and rules out whole classes of memory errors that make programs crash. FFmpeg handles the video formats.

**A nod to a legend.** The name also tips its hat to Clint Eastwood (1930–2026) — actor, director, and storyteller whose quiet Western heroes stood for few words, a steady hand, and getting the job done. He passed away in December 2026, and this project carries his first name in quiet tribute to a lifetime in cinema. That is how the editor should feel.

## What version 1 does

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

How the packages, releases and nightly builds are made: [docs/releasing.md](docs/releasing.md).

## Maintainers

[@d0dg3r](https://github.com/d0dg3r) and [@G3Rn0t](https://github.com/G3Rn0t)

## Credits

The feature set is inspired by Gerbera Studio (MIT).

Clint is an independent project. It is not affiliated with or endorsed by Microsoft and contains no code or assets from Windows Movie Maker.

## License

[MIT](LICENSE)

The film's text is set in Noto Sans, under the [SIL Open Font License](crates/editor/fonts/OFL.txt). The fonts are built into the program, so packages must ship that licence too.
