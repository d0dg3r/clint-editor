# Clint

A simple video editor for people without editing experience: videos, photos, texts and sound are lined up and exported as a film.

## Language

**Film**:
The result that a project produces and that gets exported.
_Avoid_: Movie, sequence

**Frame rate**:
How many pictures a second of the film has: 30 or 60, selected by its first video. A project made before films had this choice stays at 30. An export can be given the other one, which leaves the film as it is. The preview always shows 30.
_Avoid_: FPS, refresh rate

**Project**:
The editable description of a film. It refers to original files and does not contain them.
_Avoid_: Film (for the file)

**Draft**:
A project without a name. The app keeps it by itself until the user names it. In German the interface calls it "Unbenanntes Projekt".
_Avoid_: Temporary project, the unnamed project

**Backup**:
What a named project held before it became empty. The app keeps it by itself, so that it can be brought back.
_Avoid_: Version, copy

**Film time**:
A position in the finished film, measured from its start.
_Avoid_: Timecode, absolute time

**Main track**:
The single row of clips that follow each other without gaps. It determines the order and the length of the film.
_Avoid_: Storyboard, timeline, video track 1

**Clip**:
A video, a photo or a title card on the main track.
_Avoid_: Scene, element

**Title card**:
A clip that shows only text on a background.
_Avoid_: Title, text clip

**Shown part**:
The rectangle of a video's or photo's picture that the film shows, the whole picture unless the user chooses one with "Crop" ("Ausschnitt"). It turns with the clip.
_Avoid_: Zoom, region, crop (for the part itself; empty borders set to "Fill" ("Zuschneiden") are how a picture fills the film, `crop` over MCP)

**Movement**:
How a photo moves slowly while it is shown: it zooms in or out, or the view goes to the left or to the right. It stays within the shown part. A photo without one stands still. The parts of a split photo go on with the one movement, so that splitting does not change the film. German: "Bewegung".
_Avoid_: Animation, Ken Burns effect, pan and zoom

**Transition**:
The change from one clip to the next, during which both overlap. It shortens the film by its own duration.
_Avoid_: Crossfade (as the general term)

**Overlay**:
A video or image that lies above the main track, for example picture-in-picture or a logo. It belongs to its anchor clip.
_Avoid_: PiP, second video track

**Text**:
Words shown on top of the picture, always in front of all overlays. It belongs to its anchor clip. Words taken from speech are a text as well; those whose speech is trimmed away are not seen until it is trimmed out again. One taken from a spoken comment belongs to that comment instead of a clip: it appears when its words are heard. One of them can lend its look to all the others from speech; the project keeps that look for those recognised later.
_Avoid_: Caption, subtitle

**Sound**:
An audio recording in the film, such as music, a noise or a voice-over. It starts at a fixed film time unless it is pinned to a clip. Several may overlap. A spoken comment for the film is a sound and is pinned to its anchor clip.
_Avoid_: Music (as the general term), soundtrack, audio clip

**Animation**:
How a text, or the words of a title card, appear: it rises, is typed or pops up. Rising and popping texts leave the same way. It comes beside the fades, and has nothing to set. The parts of a split title card go on with the one animation, which appears at the start of the first and leaves at the end of the last.
_Avoid_: Effect (which changes the picture of a clip), motion

**Even out loudness**:
A switch of a video or sound: it is heard about as loud as everything else that has the switch, measured over the part of the recording that is used; the two halves of a split stay as loud as they were together. The volume applies on top. A very faint recording and a steady sound such as noise are not made louder. German: "Lautstärke angleichen".
_Avoid_: Normalize, auto volume

**Quieter during speech**:
A switch of a sound that is not a comment: it is lowered while a clip, an overlay or a comment is heard speaking over it, and comes back afterwards. What is loud enough counts as speech, however it sounds. The volume and fades still apply. German: "Leiser beim Sprechen".
_Avoid_: Ducking, auto volume

**Reduce noise**:
A setting of a video or sound, off, light or strong: steady noise such as wind, hum and fans is taken out of the recording. A steady narrow tone below 400 Hz counts as hum. German: "Rauschen verringern".
_Avoid_: Denoise, noise gate, filter

**Anchor clip**:
The clip that an overlay, a text or a pinned sound belongs to. They are attached to a point in its content, move with it and are deleted with it. A text taken from a spoken comment has none of its own: it belongs to the comment.
_Avoid_: Parent clip

**Log**:
What Clint notes in its data folder about its faults, without anything private.
_Avoid_: Protocol, history

**Report**:
Text about the computer and the last faults, made from the log. A person reads and copies it; it is never sent by itself.
_Avoid_: Crash report, telemetry
