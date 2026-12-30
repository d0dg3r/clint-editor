---
status: accepted
---

# GPUI for the interface, one wgpu engine for preview and export

The interface is built with GPUI because Rusty Teams already shows video with it on Linux and Windows. Preview and export render with the same wgpu engine so that the export matches the preview. The [prototype](https://github.com/d0dg3r/clint-editor/blob/0bca7c5/prototypes/playback/README.md) on branch `prototype/tech` confirmed this with a main track and two overlays in 1080p at 30 fps. On a 2019 notebook (i7-8665U, UHD 620, power-saver profile) the GPUI window dropped 0.3% of the frames with a 720p preview and 0.8 to 1.7% with 1080p; the agreed limit was 1%. A desktop with an RTX 3080 dropped 0.3% with 1080p.

The app itself (nightly of 2026-12-25, one track, 20 seconds of playback per film) was measured on the same notebook in [#5](https://github.com/d0dg3r/clint-editor/issues/5). In the balanced power profile it dropped no frame with a 1080p preview, for sources in 1080p at 30 and 60 fps and in 4K at 30 fps, and across cuts. In the power-saver profile the limit was missed in every film although the preview went down to 540p or 720p: 1.3 to 2.7% for single 1080p clips, 6.2% with cuts and 25.4% in 4K. In a film of 72 seconds played on this notebook, picture and sound were in step to the end, without gaps or clicks at the cuts, judged by eye and ear.

Those power-saver drops had two causes ([#47](https://github.com/d0dg3r/clint-editor/issues/47)). The window was rebuilt for every picture, which took longer than a picture lasts; during playback it now redraws only the picture, the clock and the playhead. A 4K picture was copied in full from the graphics card before it was made smaller; the preview now makes it smaller on the graphics card first, and the export still uses the full picture. Measured again on 2026-12-30 with that `main`, one track, the same notebook and GPU decoding (VAAPI), power-saver stayed within 1% and the preview stayed at 1920×1080: 0.2% dropped for 1080p at 30 fps, none for 1080p at 60 fps, none for 4K at 30 fps, none for rare key frames, and 0.3% across cuts. 4K in power-saver is expected to meet the same limits as the other films. In the balanced profile the same build dropped none for 4K and for cuts; 1080p at 30 fps dropped 0.5% in one run and none in the next. Seek and drag stayed within the limits of #5, except that the median seek to the exact picture across cuts was 151 ms in power-saver, against 150 ms. The app with two overlays and Windows have not been measured.

## Consequences

GPUI accepts finished GPU images directly only on macOS. On Linux and Windows every preview frame goes through main memory. That takes about 15 ms per 1080p frame on the notebook, of the 33 ms available, so the preview must lower its resolution automatically on weak machines.

GPUI keeps every image it has shown until `drop_image` is called, so each replaced preview frame must be dropped.
