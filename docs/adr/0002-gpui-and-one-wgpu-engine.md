---
status: accepted
---

# GPUI for the interface, one wgpu engine for preview and export

The interface is built with GPUI because Rusty Teams already shows video with it on Linux and Windows. Preview and export render with the same wgpu engine so that the export matches the preview. The [prototype](https://github.com/d0dg3r/rust-movie-maker/blob/0bca7c5/prototypes/playback/README.md) on branch `prototype/tech` confirmed this with a main track and two overlays in 1080p at 30 fps. On a 2019 notebook (i7-8665U, UHD 620, power-saver profile) the GPUI window dropped 0.3% of the frames with a 720p preview and 0.8 to 1.7% with 1080p; the agreed limit was 1%. A desktop with an RTX 3080 dropped 0.3% with 1080p. Windows has not been measured.

## Consequences

GPUI accepts finished GPU images directly only on macOS. On Linux and Windows every preview frame goes through main memory. That takes about 15 ms per 1080p frame on the notebook, of the 33 ms available, so the preview must lower its resolution automatically on weak machines.

GPUI keeps every image it has shown until `drop_image` is called, so each replaced preview frame must be dropped.
