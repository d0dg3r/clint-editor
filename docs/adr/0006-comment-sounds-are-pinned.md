---
status: accepted
---

# A spoken comment is pinned to its anchor clip

ADR 0001 keeps a sound at its film time unless someone pins it. A spoken comment is different: its texts belong to the clip, and the voice must stay with the same picture when clips are trimmed, split or moved. A comment made in Clint, or set by an agent as a comment, is therefore pinned to the clip under the playhead. Other sounds, including a voice-over file the person adds, stay as in ADR 0001. The person may later unpin a comment like any other sound; its texts stay with the clip.

Leaving the comment at film time would put the voice over the wrong clip after a reorder. Pinning every new sound would move music that should stay where it is.

## Considered Options

- **Pin only a spoken comment** (chosen)
- **Keep every sound at film time unless the person pins it** (ADR 0001 as it stands)
- **Pin every new sound**

## Consequences

- Recording is refused when the playhead is not over a clip, because a pinned sound and a text both need an anchor clip.
- Texts from speech follow the usual text rules: they belong to their anchor clip.
- Unpinning does not delete those texts.
