# Clint

A simple video editor in Rust for people without editing experience. "Clint" is short for "Clips Lined-up In No Time".

Everything in this repo is in English: code, docs, issues and commits. The app itself ships in German and English.

## Rules

This file is the single source for all agents. `CLAUDE.md`, `GEMINI.md` and `.github/copilot-instructions.md` only point here, so change rules here.

- **Before you change anything:** read `GLOSSARY.md` and the ADRs for the area. Use the glossary's terms. If your work contradicts an ADR, say so instead of silently overriding it.
- **Simplicity beats features.** Build what the issue asks for, nothing on top.
- **Worktrees:** make changes in your own git worktree and branch. The main folder stays on `main`.
- **Commit, push and merge only when the user asks.** Never force-push `main`.
- **Commits and PR titles:** `type(scope): message`, scope optional. The types are in `CONTRIBUTING.md`.
- **Pull requests:** fill in `.github/pull_request_template.md` completely, including the AI model.
- **Checks:** run `scripts/check.sh` before every commit. It includes formatting, clippy and tests; `RULES_ONLY=1` leaves those out for changes without code.
- **Report honestly:** write "tested" only for what you ran, and name what you could not test, such as Windows.
- **Prototypes** are throwaway: a `prototype/<name>` branch, never merged. Record the result in an ADR.
- **Licences:** no GPL code or libraries in the app. Keep the copyright notice of reused MIT code.
- **Private data:** no private media, names, paths, addresses or tokens in code, tests, issues or screenshots. Capture only the app's own window, never the whole desktop.
- **Name and logo:** do not use the names, faces, quotes or likenesses of real people in the app, logo or marketing (a brief, respectful tribute in `README.md` is the only exception). Do not call the product "Movie Maker".

## References (not part of this repo, gitignored)

- `gerbera-studio/`: .NET/WPF model for features and engine (MIT, keep the copyright notice when reusing code)
- `WindowsMovieMakerDecomp/`: lookup only, for how the original behaves; do not copy code or assets

## Build, test, format

```sh
cargo xtask fetch-ffmpeg   # once: the pinned LGPL FFmpeg into third_party/, checksum verified
cargo xtask fetch-whisper  # once: the pinned whisper.cpp source, built into third_party/whisper
cargo run                  # the app
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

CI (`.github/workflows/test.yml`) runs the last three: on Linux for pull requests, on Linux and Windows for `main`. It skips changes without code, and a pull request that changes only `crates/app` runs only the app's tests. For a change that may behave differently on Windows, start both on your branch: `gh workflow run test.yml --ref <branch>`.

Needed on the machine: Rust (version in `rust-toolchain.toml`) and libclang. On Linux also the packages listed in the workflow; on Windows the MSVC build tools and LLVM. Never link a system FFmpeg: it is often GPL (ADR 0003), and a test fails if anything but an LGPL build is loaded.

## Layout

- `crates/editor`: headless. The only way the interface reads or changes a film; no GPUI. Private modules: `project` (pure data), `look` (effects and colour adjustments of a clip, applied by `render/picture.wgsl`), `shown_part` (the rectangle of a clip's picture that is shown, in the picture before the clip's rotation; `render` places it as a picture of that shape; `Film::choosing_part` is the film the window shows while it is chosen), `speed` (slower and faster videos; their sound is stretched in `media/tempo.rs`, in runs on a fixed grid, so that it is the same wherever reading begins), `movement` (photos that zoom and pan slowly), `history` (undo), `frame_rate` (30 or 60 pictures per second, and which one belongs to a film time), `film` (pictures of the film at any time), `mix` (its sound), `loudness` (measures sources on a thread of its own, short ones first, with the noise reduced as the clip or sound has it, over the stretch each one keeps for that, and keeps that in `<data>/loudness`, and gives each evened clip and sound its gain, which a `Film` carries; the export waits for it; it also keeps how loud each tenth is in the band of speech), `quieter` (the curve by which a sound gives way to speech, a part of a `Film` like the gains), `waveforms`, `playback` (the player), `media` (FFmpeg; `media/audio.rs` gives the same samples wherever reading began; `media/denoise.rs` takes steady noise out of a source's sound, with `rustfft`; `media/photos.rs` keeps the photos decoded a short while ago, up to 256 MB, for preview and export), `render` (wgpu; HDR pictures, HLG or PQ, reach it in 10 bits, and `picture.wgsl` maps them to the ordinary range), `transition` (kinds and lengths; `render/transition.rs` draws one clip changing into the next), `texts`, `whisper` (speech as texts, ADR 0005; `speech_times.rs` finds when each word is said, from where Whisper says it ends and where the sound starts again after a pause), `speech_lines` (the words heard, divided into texts), `speech_look` (the one look of the texts from speech), `overlays` and `anchor` (what lies over the picture and how it hangs on clips), `animation` (how a text appears and leaves, as a function of film time; the renderer moves, scales or masks the finished layer), `sounds` (sounds and how they are trimmed and pinned), `snap` (the film times worth snapping to; whether one snaps is the window's choice), `quality` (the resolution of the preview during playback), `text` (words as a transparent layer, drawn with the fonts in `fonts/` only; the renderer lays it on top; `TextFont` names the six of them, and `FontSamples` writes their names for the panel), `files`/`project_file`/`saver` (the project on disk), `recent` (drafts and the projects to go back to), `backup` (what a named project held before it became empty, in `<data>/backups`), `claim` (an OS lock in `<data>/locks` keeps a second instance from the open project), `run` (a locked file in `<data>/runs` tells the next start of a crash), `log` (faults in `<data>/clint.log` and the report made of them), `update` (looks for a newer release at most once a day, in `<data>/updates.json`), `export` (runs the `ffmpeg` program; `export/program.rs` alone chooses program and encoder, `CLINT_FFMPEG` overrides it). Every change is a variant of `Edit`, carried out in `Editor::apply`. Anything else that changes the project, such as undo, ends in `Editor::changed()`, which saves it. `Thumbnails` and `Film` (a snapshot with `pictures()` and `sound()`) work apart from the editor, so that they can run on another thread. Film time is played by `Player`, which takes a new `Film` after every change.
- A clip's `ClipKind` says what it is made of; only videos and photos have a source file (`source()` is an `Option`). Photos open as a `Video` of one picture, so everything that reads pictures serves both.
- The film has no fixed size, only an `AspectRatio` (`Layout::aspect_ratio`, rules in `framing.rs`). Whoever renders names the size, such as `aspect_ratio.size(1080)`; the renderer places each clip into that frame by its `Borders` and rotation, so another export shape needs nothing but another size.
- Files from the user are added with `Editor::add_files` or `add_sounds` (`import.rs`), which name each one they refuse.
- New field in the project file: add it in `project.rs` with `#[serde(default)]`, so older files open. Raise `VERSION` in `project_file.rs` whenever what is written changes, because an older app would drop the new part on its next save.
- A fault the app goes on after is reported with `editor::fault` (`log::fault_with` for a file), never `eprintln!`: the console gets all of it, the log nothing private.
- A photo's `Movement` is a function of film time alone (`PlacedClip::seen_at`), so preview, seeking and export agree at every rate. Its rectangle stays in floating point: rounded, the picture jitters. The planes of a photo are uploaded to the graphics card once and drawn again for every picture.
- A failing graphics card must give an error, never a panic; `Editor::inject_graphics_fault` makes it fail for a test.
- Graphics drivers (wgpu, FFmpeg hardware devices) crash or deadlock when initialised from two threads: hold `drivers::lock()` while creating or dropping one.
- `crates/app`: the GPUI window, view state only. Every string goes into `locales/app.yml` in German and English (`tests/strings.rs` checks it); editor errors become sentences in `messages.rs`. What an agent may ask for is decided for every kind of change in `mcp_allowed.rs` (the right kind of thing, the range of each value) and `Editor::try_out` (what would fail or change nothing); the question the person reads is made in `mcp_question.rs`. A new kind or field goes into these.
- `xtask`: the FFmpeg pin.

## Adding to the editor

- **An edit:** a variant of `Edit`, carried out in `Editor::carry_out` by a method of `Project` that changes nothing when it fails. Undo and redo then work by themselves. An agent's change is tried with `Editor::check` before the person is asked; an edit that reads files needs its arm there. Once accepted it is built again from the request (`Ask::edit`), so `edit_of` must change only what the request names and start from the film for the rest. Anything a user can select is a variant of `Item`; `apply` returns what it added. An edit on several things, such as `Delete`, takes a `Vec` also for one and leaves the film as it was if one of them fails.
- **Copy and paste:** `Editor::copy` takes several clips or one other thing and keeps them as a `Project` of nothing but that (`Project::copy_of`), apart from the film; `Edit::Paste` adds it as something new (`Project::paste`). Cutting is copying and deleting. Whatever a new field refers to by name or path must be renamed or followed there, as `add_copies` and `Editor::moved` do.
- **Film time and a clip's content** (ADR 0001 anchors, speed) are converted only by `PlacedClip` (`content_at`, `film_time`, `content_length`, in `project.rs`). Readers of a source, such as pictures and sound, go through it, never through `time - clip.start`.
- **Two rates of pictures:** `Film::frame_time`/`frame_of`/`frames` count the preview's, 30 a second (`PREVIEW_RATE`). The export counts by a `FrameRate` of its own, by default the film's (`Layout::frame_rate`, 30 or 60).
- **One drag or slider movement is one undo step:** call `begin_step` before each of its edits (repeating it is harmless) and `end_step` on release, or `cancel_step` when Escape gives the drag up (`cancel_drag` in `view/handles.rs`, which a new kind of drag joins). An edit on release, such as dropping a clip, needs neither.
- **In the window:** a quick change goes through `MainView::edit` or `apply` (`view.rs`), one that reads files is an `Action` run by `perform`. Both refresh layout, selection, preview and save status, and both end a step or trim under way. Typing, and drags of texts and overlays, go through `MainView::adjust`, which keeps one step open until `end_adjusting`; trimming (`trim_to` in `strip/trim.rs`) and the look sliders (`end_look_step` in `look.rs`) end their own steps. Trying colours (`view/colours.rs`) is one `adjust` step until the choice is closed.
- **Clips overlap during a transition**, so the next clip starts before this one ends. `Layout::clip_at` returns the one that started later; do not assume `clips[i].end() == clips[i + 1].start`.
- **What lies above the main track and moves with a clip** (ADR 0001) stores an `Anchor` (`anchor.rs`). Add the new kind in `Project::anchors_mut` (splitting), `Project::copy_anchored` (duplicating), `Project::delete_anchored`, `Project::copy_of_clips` (copying clips) and `add_copies` (pasting) and `Layout::anchored_to`; make one with `Anchor::at`, or `Anchor::seen_at` for what is seen, and place it with `Anchor::place`. `lanes` gives overlapping items a lane each; overlays stack theirs by order instead (`overlays::place`). `texts.rs` is the example.
- **A text of a spoken comment** is the exception (ADR 0006): it has no `Anchor` and hangs on the comment (`Held::Comment` in `texts.rs`), so the functions above leave it alone. `copy_comment_texts` and `delete_comment_texts` take it along, and whatever copies or deletes a sound must call them.
- **A drag along the film** of a text, overlay, sound or sound edge, or of the playhead on the ruler, snaps through `MainView::snap` (`view/strip/snap.rs`). Items then call `check_snap`, so that the line shows only what was really reached. Clips are dropped into the main track's order and do not snap. New kinds of items belong into `Layout::snap_times`.
- **While a text or overlay is held in its lane** the playhead stays, to be snapped to; only the preview shows the item. The playhead goes to it on release, but stays where the item snapped to it.
- **Speech as texts:** listening is a `SpeechJob`, which works apart from the editor and can be cancelled; `Edit::WriteSpeech` puts what it `Heard` into the film as it is then. `Edit::RecogniseComment` and `RecogniseClip` do both at once. A text from speech is marked `from_speech`; `from_sound` or `from_clip` say which texts writing that speech anew replaces. Words whose speech is trimmed away are kept but not seen (`StoredText::shown`), a split clip has its words written into every part, and the project keeps the look for texts recognised later (`speech_look.rs`).
- **Something that is heard** is one `Voice` in `mix.rs` (`voices`), with its `Levels` and an `Item` to tell its decoder apart. What is done to its sound comes in this order: noise reduction on the source's own samples (`media/denoise.rs`, before the change of speed; what it gives at a sample depends only on the file around it, so keep it free of state that depends on where reading began), then the speed, then the evened loudness, volume and fades, and last quieter during speech. A voice says whether it can be someone speaking (`speaks`) and whether it gives way to that (`quieter`). Whatever changes the sound must be part of `Film::same_as`; what changes only the sound must also be left out by `Film::same_pictures`, so that playback goes on.
- **A change of looks, texts or the look of overlays alone** does not pause the `Player`. `Film::same_but_looks` decides that; all other fields of `PlacedClip` count as a change of the film.
- **Several things can be selected** (`view/selection.rs`). What works on one thing asks `selection.single()`; lanes mark with `selection.contains` and call `extend_press` in the capture phase, so that Ctrl+click neither drags nor moves the playhead. Copy, duplicate and drag of several things act on the clips they stand for (`Layout::clips_carrying`) and refuse a selection that holds anything else, rather than acting on a part of it.
- **The preview** shows the `Player`'s pictures; the interface never composes one itself. The frame that moves and resizes a text or overlay on it is `view/handles.rs`, the one that chooses the shown part `view/crop.rs`. Move the playhead with `MainView::set_playhead`, which also pauses; the one exception is `MainView::play_once` (`view/transition.rs`), which sets it and seeks to play what has just been chosen. After a drag, play on with `Player::resume`, which unlike `play` does not start over at the end.
- **The window has three layers** (`view/screen.rs`): the picture, the interface (`MainView`) over it, and the clock and playhead lines on top. During playback `MainView` is kept as it was drawn, because building it for every picture is too slow on a notebook. So what moves with the playhead belongs into the top layer, by way of `Places`, and anything else that changes while the film plays must call `cx.notify()` on `MainView`.
- **An icon:** add its name to `icon_assets!` in `icons.rs`, or it stays invisible: only those listed there and the ones of the components are in the program.
- **A lane:** a module in `view/strip/` with a method that returns the lane on the given `Scale`, added as a child in `film_strip`. A kind of drag gets its `on_drag_move` there. The strip zooms and scrolls (`view/strip/viewport.rs`): lanes lay themselves out from film time 0, and a mouse position is turned into time only after adding the scroll offset.
- **A panel section:** an arm per `Item` in `panel_contents` (`view/panel.rs`) returns the heading and the `Section`s. With several things selected, `several_contents` offers only what applies to all.

## Tests

- A change of behaviour in `crates/editor` needs a test that fails without it. For a bug, write that test first and see it fail.
- Tests go through the public interface of `crates/editor` (`tests/`), with real files generated by `tests/common`. The interface is checked by hand.
- Reference pictures: `UPDATE_REFERENCES=1 cargo test`, then look at them. A mismatch leaves actual and difference pictures in `target/reference-failures`.
- `cargo test -- --ignored` checks GPU decoding on a machine with a graphics card.
- Playback speed and seek times: `cargo run --release -p clint -- --measure a.mp4 b.mp4` prints them and quits.
- Looking at the window: `scripts/headless/shot.sh` (Linux; usage in the file). Never open or capture windows on the user's desktop.

## Agent skills

### Issue tracker

Issues and specs live as GitHub issues in `d0dg3r/clint-editor` (CLI `gh`). See `docs/agents/issue-tracker.md`.

### Triage labels

The five default labels: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the root. See `docs/agents/domain.md`.
