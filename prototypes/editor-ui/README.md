# PROTOTYPE: main window

Throwaway code. Never merge it.

**Question:** how should the main window work for people without editing experience? The rough layout is decided (large preview, main track as a film strip at the bottom, settings panel on the right for the selection only, few actions on top). Three variants of one page (A, B, C), switchable via `?variant=`, disagree about what is left open. D is the chosen combination and opens by default.

## Run

```sh
xdg-open prototypes/editor-ui/index.html
```

`?variant=A|B|C|D`, the arrows in the yellow bar or the `←` `→` keys switch. The project, including your changes, stays the same across variants; a reload resets it. The yellow bar is not part of the design. It also switches language, light/dark and the empty project, and shows the current state.

## Variants

| | A "Everything in view" | B "Storyboard" | C "Step by step" |
|---|---|---|---|
| Main track | width = duration | equally large cards | width = duration, moves under a fixed playhead |
| Actions apply to | what you clicked | what you clicked | the clip under the playhead |
| Texts, overlays | own lanes, always visible | on the card, editable when the clip is open | lane only in their task, otherwise thin lines |
| Trimming | at the clip's edges | separate bar with the whole source | at the edges of the current clip |
| Adding | buttons on top | one "Add" card at the end | tools of the chosen task |
| Settings panel | one long list | tabs | only what the tools do not cover |

Same in all: undo, split, reorder, overlays and texts movable in the preview, sounds past the film's end dimmed, export presets, a soft key-frame picture while dragging the playhead that sharpens on release.

Faked: footage is drawn, there is no sound, "Videos & photos" adds sample clips, export only shows progress, dropped files keep their name but show sample pictures.

## Verdict (2026-12-24)

**A "Everything in view", with the trim bar from B.** Built as variant D.

How D combines them (my reading of that choice, not yet confirmed in use):

- The trim bar appears between the playback controls and the film strip while a clip is selected. It shows the whole source, with the trimmed parts faded.
- The handles at the clip's edges in the film strip stay as well.
- Texts and overlays stay in their lanes and are not repeated in the bar.

Findings for the spec:

- The transition button must not cover the trim handles where two clips meet; it sits at the top edge.
- The trim bar costs height. With the example project at 1280 x 720 (46 px of it taken by the yellow bar) the preview shrinks from 469 x 264 to 347 x 195 while a clip is selected, at 1600 x 900 from 789 x 444 to 667 x 375. Small windows need an answer.
- In German, "Einblendung" (overlay) and "Einblenden" (fade in) are too similar. One needs another word.
