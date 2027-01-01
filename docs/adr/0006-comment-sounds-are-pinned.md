---
status: accepted
---

# A spoken comment is pinned to its anchor clip, and its texts hang on it

ADR 0001 keeps a sound at its film time unless someone pins it. A spoken comment is different: the voice must stay with the same picture when clips are trimmed, split or moved. A comment made in Clint, or set by an agent as a comment, is therefore pinned to the clip under the playhead. Other sounds, including a voice-over file the person adds, stay as in ADR 0001. The person may later unpin a comment like any other sound.

A text made from a comment hangs on that comment, not on a clip, unlike every other text. It appears when its words are heard, over whichever clip is shown then, and is moved, copied, trimmed and deleted with the comment, pinned or not. Dragged to another time, it keeps that distance from its words. A comment is often longer than its anchor clip, such as one spoken over several photos; texts held by that clip would all end up at its last moment. Texts typed by the person, and texts from speech in a clip, stay as in ADR 0001.

Leaving the comment at film time would put the voice over the wrong clip after a reorder. Pinning every new sound would move music that should stay where it is.

## Considered Options

- **Pin only a spoken comment** (chosen)
- **Keep every sound at film time unless the person pins it** (ADR 0001 as it stands)
- **Pin every new sound**

For the texts of a comment:

- **Hang them on the comment** (chosen)
- **Hang each on the clip that is shown when its words are heard**: right after recognition, and wrong again as soon as the comment moves or a clip under it changes its length

## Consequences

- Recording is refused when the playhead is not over a clip, because a pinned sound and a text both need an anchor clip.
- Words trimmed away from the comment hide their text. So do words past the end of the film, which are not heard.
- Deleting a clip deletes the comment pinned to it, and with it its texts, also those seen over another clip.
- A text copied by itself belongs to the clip it is put on.
- Projects saved before keep such texts on their clip until the speech is recognised again.
