<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="assets/logo/lockup-light.svg">
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/lockup-dark.svg">
    <img src="assets/logo/lockup-dark.svg" alt="Clint: Clips Lined-up In No Time" width="420">
  </picture>
</p>

**Clint** is a simple video editor for people who have never edited a video. Line up your clips, add text and music, export the film. The name says it: **C**lips **L**ined-up **I**n **N**o **T**ime.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/editor-light.webp">
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/editor-dark.webp">
    <img src="docs/screenshots/editor-dark.webp" alt="Clint with a road trip film: the preview with its title on top, below it the film strip with texts, an overlay, five clips and music" width="960">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/d0dg3r/clint-editor/releases/latest"><b>Download Clint</b></a> for Windows and Linux
  ·
  <a href="https://github.com/d0dg3r/clint-editor/releases/tag/nightly">nightly build</a>
</p>

> **Status: released.** Version 0.1.0 is the latest stable release. To try what came after it, take the newest beta from the [list of releases](https://github.com/d0dg3r/clint-editor/releases). Nightly builds of `main` are tested automatically and can be ahead of both.

## See it

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/transitions.webp" alt="A circle opens from a hot spring to a bison in the snow, with the eight kinds of transition beside it"><br><b>Transitions.</b> Click between two clips and pick one of eight.</td>
    <td width="50%"><img src="docs/screenshots/effects.webp" alt="A sunset at the sea with small pictures of every effect beside it"><br><b>Effects.</b> Each one is shown on your own clip before you choose.</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/overlays.webp" alt="A small video of a bison in the corner of a video of a hot spring"><br><b>Picture in picture.</b> Drag a video, photo or logo to where it belongs.</td>
    <td width="50%"><img src="docs/screenshots/export.webp" alt="The export window with 1080p, 4K, vertical and small for sending"><br><b>Export.</b> Choose what the film is for. Clint knows the settings.</td>
  </tr>
</table>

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

It will run on Linux and Windows, in German and English. macOS is planned for later. What comes next is in the [roadmap](ROADMAP.md).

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

## Code signing policy

The Windows packages are not signed yet. Clint is going to apply to the SignPath Foundation. If it is accepted, this applies to signed releases: free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- **Committers and reviewers:** the [maintainers](#maintainers). They review every change from anyone else before it is merged.
- **Approver:** [@d0dg3r](https://github.com/d0dg3r). Every signed release needs their approval.
- **What is signed:** only what is built from this repository by GitHub Actions. FFmpeg and whisper.cpp come with the package as unsigned programs of their own projects.

### Privacy

Clint has no account, no advertising and no usage statistics. Your films, recordings and projects stay on your computer. There are three things to know:

- **Speech recognition:** the first time Clint writes down speech, of a spoken comment or a video, it downloads the speech model from [Hugging Face](https://huggingface.co/ggerganov/whisper.cpp). Hugging Face sees your IP address, as with any download; see its [privacy policy](https://huggingface.co/privacy). The recognition itself runs on your computer, and nothing you recorded is sent.
- **New versions:** at most once a day, Clint asks GitHub for the public list of its releases. The request says nothing about you, your films or your version; GitHub sees your IP address. Clint only tells you about a new version and installs nothing. Switch it off in the project menu. The Flatpak never asks.
- **AI agents (MCP):** off until you turn it on. An agent you then connect on your computer can read the open project. What it passes on is up to that agent and its provider.

## Maintainers

[@d0dg3r](https://github.com/d0dg3r) and [@G3Rn0t](https://github.com/G3Rn0t)

## Credits

The feature set is inspired by Gerbera Studio (MIT).

The pictures in the screenshots are in the public domain or CC0, see [their sources](docs/screenshots/README.md).

Clint is an independent project. It is not affiliated with or endorsed by Microsoft and contains no code or assets from Windows Movie Maker.

## License

[MIT](LICENSE)

The film's texts are set in six fonts, all under the [SIL Open Font License](crates/editor/fonts/OFL.txt) and none with a Reserved Font Name. They are built into the program, so packages must ship that licence too. The files are unchanged from these sources:

| Font in Clint | File in `crates/editor/fonts` | Source, at commit | Version |
| --- | --- | --- | --- |
| Neutral | `NotoSans*-SemiBold.ttf` | [notofonts](https://github.com/notofonts) | 2.015 (Latin) |
| Serif | `NotoSerif-SemiBold.ttf` | [notofonts.github.io](https://github.com/notofonts/notofonts.github.io) `38b15c2`, `fonts/NotoSerif/googlefonts/ttf` | 2.013 |
| Handwriting | `Caveat-Variable.ttf` (`Caveat[wght].ttf`) | [google/fonts](https://github.com/google/fonts) `d50d12f`, `ofl/caveat` | 2.000 |
| Poster | `Anton-Regular.ttf` | google/fonts `d50d12f`, `ofl/anton` | 2.116 |
| Rounded | `Nunito-Variable.ttf` (`Nunito[wght].ttf`) | google/fonts `d50d12f`, `ofl/nunito` | 3.602 |
| Typewriter | `CourierPrime-Bold.ttf` | google/fonts `d50d12f`, `ofl/courierprime` | 3.018 |
