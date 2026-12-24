---
status: proposed
---

# GPUI for the interface, one wgpu engine for preview and export

The interface is built with GPUI because Rusty Teams already shows video with it on Linux and Windows. Preview and export render with the same wgpu engine so that the export matches the preview. This becomes final once the prototype plays a smooth 1080p preview with a main track and two overlays.

## Consequences

GPUI accepts finished GPU images directly only on macOS. On Linux and Windows every preview frame goes through main memory.
