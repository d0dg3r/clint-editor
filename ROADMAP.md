# Roadmap to Clint 1.0

Clint 1.0 has everything that people without editing experience need, and stays simple. It does not become an editor for professionals: one main track without gaps ([ADR 0001](docs/adr/0001-main-track-with-anchored-overlays.md)), no free tracks, no keyframes, no colour curves.

The stages are built in this order. Each has a milestone and a spec, whose sub-issues are the tickets with what blocks them. The state is on GitHub, not in this file.

| Stage | Goal | Spec |
|---|---|---|
| [0.3](https://github.com/d0dg3r/clint-editor/milestone/1) | Phone videos look right | [#67](https://github.com/d0dg3r/clint-editor/issues/67) |
| [0.4](https://github.com/d0dg3r/clint-editor/milestone/2) | Editing is quick | [#72](https://github.com/d0dg3r/clint-editor/issues/72) |
| [0.5](https://github.com/d0dg3r/clint-editor/milestone/3) | Films look good | [#79](https://github.com/d0dg3r/clint-editor/issues/79) |
| [0.6](https://github.com/d0dg3r/clint-editor/milestone/4) | Films sound good | [#86](https://github.com/d0dg3r/clint-editor/issues/86) |
| [0.7](https://github.com/d0dg3r/clint-editor/milestone/5) | Projects can move | [#93](https://github.com/d0dg3r/clint-editor/issues/93) |
| [0.9](https://github.com/d0dg3r/clint-editor/milestone/6) | Ready for strangers | [#97](https://github.com/d0dg3r/clint-editor/issues/97) |
| [1.0](https://github.com/d0dg3r/clint-editor/milestone/7) | Release | [#107](https://github.com/d0dg3r/clint-editor/issues/107) |

## How it gets there

- The numbers name stages. A stage may be published as a beta of its number, such as 0.6.0-beta.1, for those who want to try it early; the [nightly build](https://github.com/d0dg3r/clint-editor/releases/tag/nightly) shows the state of `main`.
- At the end of each stage an agent checks all of it together, and notes what only people can judge.
- The test with people who do not know Clint comes with **1.0.0-beta.1**. What stops them blocks 1.0; new wishes do not.

## After 1.0

macOS, green screen, reverse playback, import of other project formats, ProRes and 8K. None of it is promised.
