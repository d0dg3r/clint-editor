---
status: accepted
---

# GPUI for the interface, one wgpu engine for preview and export

The interface is built with GPUI because Rusty Teams already shows video with it on Linux and Windows. Preview and export render with the same wgpu engine so that the export matches the preview. The [prototype](https://github.com/d0dg3r/clint-editor/blob/0bca7c5/prototypes/playback/README.md) on branch `prototype/tech` confirmed this with a main track and two overlays in 1080p at 30 fps. On a 2019 notebook (i7-8665U, UHD 620, power-saver profile) the GPUI window dropped 0.3% of the frames with a 720p preview and 0.8 to 1.7% with 1080p; the agreed limit was 1%. A desktop with an RTX 3080 dropped 0.3% with 1080p.

The app itself (nightly of 2026-12-25, one track, 20 seconds of playback per film) was measured on the same notebook in [#5](https://github.com/d0dg3r/clint-editor/issues/5). In the balanced power profile it dropped no frame with a 1080p preview, for sources in 1080p at 30 and 60 fps and in 4K at 30 fps, and across cuts. In the power-saver profile the limit was missed in every film although the preview went down to 540p or 720p: 1.3 to 2.7% for single 1080p clips, 6.2% with cuts and 25.4% in 4K. In a film of 72 seconds played on this notebook, picture and sound were in step to the end, without gaps or clicks at the cuts, judged by eye and ear. The app with two overlays and Windows have not been measured.

## Consequences

GPUI accepts finished GPU images directly only on macOS. On Linux and Windows every preview frame goes through main memory. That takes about 15 ms per 1080p frame on the notebook, of the 33 ms available, so the preview must lower its resolution automatically on weak machines.

GPUI keeps every image it has shown until `drop_image` is called, so each replaced preview frame must be dropped.
