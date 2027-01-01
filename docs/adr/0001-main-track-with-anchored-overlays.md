# Main track with anchored overlays instead of free tracks

The editor needs several video tracks but is aimed at people without editing experience. So there is exactly one gapless main track. Overlays and texts lie above it and are anchored to the clip they start over: they move with it and are deleted with it. Sounds stay at their film time unless they are pinned to a clip.

The anchor is a point in the clip's content, not a distance from its start, so trimming keeps anchored items on the matching picture. If that point is trimmed away, the item moves to the clip's new start. When a clip is split, the item goes to the half it starts in.

## Considered Options

- **Free, equal tracks** (classic timeline): more flexible, but beginners would have to manage gaps and offsets themselves.
- **Everything at a fixed film time** (as in Gerbera Studio): a simpler model, but after reordering, texts lie over the wrong clip.

## Consequences

- The main track alone determines the film's length. Whatever extends past its end is cut off.
- Transitions overlap clips and shorten the film, so sounds at a fixed film time shift relative to later clips.
- A spoken comment is pinned to its anchor clip, and the texts made from it hang on the comment rather than on a clip; see [ADR 0006](0006-comment-sounds-are-pinned.md). Other sounds stay at their film time unless they are pinned.
