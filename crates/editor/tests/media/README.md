# Test media

Files that the pinned `ffmpeg` program cannot write, or cannot write on every system.
All are generated from flat colours; none shows anything private.

`hevc.mp4`: a short H.265 video; the HEVC encoder of the pinned `ffmpeg` fails on Windows.

`hlg_container.mp4` and `pq_container.mp4`: three pictures of 10-bit H.265 with the colour
strips of `tests/hdr.rs`, tagged as HDR in the MP4's `colr` box only. The pinned `ffmpeg`
needs an NVIDIA card to write them, from the FFV1 files that `tests/hdr.rs` leaves in
`target/tmp/hdr_colours`:

```sh
ffmpeg -i hlg.mkv -vf format=p010le -c:v hevc_nvenc -tune lossless tagged.mp4
ffmpeg -i tagged.mp4 -c copy -movflags +write_colr \
  -bsf:v hevc_metadata=colour_primaries=2:transfer_characteristics=2:matrix_coefficients=2 \
  hlg_container.mp4
```

The HEIC and AVIF photos are tiled like those of phones: 600 by 400 pixels in six tiles of 256.
They were written with `heif-enc` of libheif 1.23.7 (x265 and aom), a tool used only for this:

```sh
python3 make_photos.py          # writes quarters.png and p3.png
heif-enc -q 90 --cut-tiles 256 quarters.png -o tiled.heic
heif-enc -q 90 --cut-tiles 256 --rotate-cw 90 quarters.png -o rotated.heic
heif-enc -q 90 --cut-tiles 256 --flip-h quarters.png -o mirrored.heic
heif-enc -q 90 --cut-tiles 256 p3.png -o p3.heic     # has a Display P3 colour profile
heif-enc -A -q 90 --cut-tiles 256 quarters.png -o tiled.avif
```
