# Test media

Files that the pinned `ffmpeg` program cannot write, or cannot write on every system.
All are generated from flat colours; none shows anything private.

`hevc.mp4`: a short H.265 video; the HEVC encoder of the pinned `ffmpeg` fails on Windows.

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
