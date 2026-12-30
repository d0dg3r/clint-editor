---
status: accepted
---

# Whisper as a separate program, model downloaded on first use

A spoken comment is a sound. Whisper only writes down what was said, as texts. Clint runs Whisper as its own program, the way export already runs the FFmpeg program (ADR 0003). Every package ships that program. The multilingual `base` model is downloaded on first need from the official whisper.cpp source and checked before use. After that, recognition works without the network.

Linking a library would pull a crash into the window. The Python Whisper package would pull Python, and often a system FFmpeg that Clint must not load. Shipping the model would make every package much larger. Asking people to install Whisper themselves would stop beginners.

## Considered Options

- **Separate program, model on first use** (chosen)
- **Library inside the Clint process**
- **Python `openai-whisper`**
- **Program and model both inside the package**
- **The person installs Whisper**

## Consequences

- A failed recognition leaves the sound on the film and shows that the texts are missing.
- The first download needs the network. Without it, the sound stays and Clint says so.
- Debian, Ubuntu and Arch may take the FFmpeg program from the system. They still get the Whisper program from Clint, because those systems do not offer one Clint can rely on.
