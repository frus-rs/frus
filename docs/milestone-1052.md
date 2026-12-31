# Milestone 1052: HEIC on Linux by GStreamer

Milestone 1049 reads a HEIC through libheif. Its HEVC decoder is a package of its own that many systems
do not have, while GStreamer often has one, for films.

## What changed

- Where libheif is missing, or does not read the picture, **GStreamer** decodes it, with the first
  decoder of HEVC it has. On Debian and Ubuntu that is `gstreamer1.0-libav`, which the video player
  needs for most films.
- `frus-image` reads the file. `decode_heic` takes the pictures out of the container as bare HEVC, hands
  them to the decoder it is given, and does the rest: the tiles put together, the crop, the turns, the
  mirror, the alpha, the matrix and the range the file names. `heic_dimensions` gives the size from the
  header alone.
- The error for a system with neither names both ways.

## Decisions

- **libheif first.** It is made for these files and covers more of them.
- **GStreamer gets no container.** It is asked only for what every version with such a decoder does. A
  phone writes a grid, 48 tiles for 12 megapixels: they go through one pipeline, one after another.
- **frus still holds no decoder of HEVC**, which is covered by patents: both are the system's.
- **The software decoders come first.** Opening a graphics card's takes longer than a tile.
- **The AVIF code is shared.** The conversion to RGBA, the grid and the turns moved to `planes.rs`.

## How it was checked

Ubuntu 24.04, with a libheif without its HEVC decoder and GStreamer 1.24: a picture held a quarter
clockwise, one in Display P3, and one made for this of 3 by 2 tiles. A grid of 48 tiles, 4032 by 3024, took
0.9 s in the worst case (noise, 10 MB). CI runs GStreamer alone, then libheif.

## Not done

- A photograph straight from an iPhone has not been tried.
- 10-bit pictures are brought to 8 bits by GStreamer, without tone mapping for HDR.
