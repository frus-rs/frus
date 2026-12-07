# Milestone 908 — GIF, WebP and the frames of an animation

## Analysis

`frus-image` read PNG and JPEG and nothing else. A GIF or a WebP handed to `Image::memory` or
`Image::network` painted nothing, and the console said "the image format Gif is not supported",
which tells the developer what failed but not what to do. Animated pictures were out of reach
entirely: nothing could give their frames, so no widget could play them.

The two formats are the ones applications actually meet: WebP is what most image servers and
CDNs hand out now, and GIF is still what stickers, reactions and loading spinners come in.
AVIF and HEIC are the other modern ones, but their decoders are native libraries (dav1d,
libheif) that would need a C toolchain on every target, the web included.

## Technical decisions

- **Two features, off by default**, `gif` and `webp`, on `frus-image`, forwarded by
  `frus-widgets` and `frus` (each brings `images` with it). They turn on `image`'s own
  decoders, both pure Rust. Off by default for the reason `svg` and `lottie` are: an
  application that ships neither format should not carry the decoders.

- **A missing decoder is named.** Before decoding, the first bytes are read: a GIF in a build
  without `gif` (and a WebP without `webp`) is refused with a message that names the format and
  the line to add to `Cargo.toml`. AVIF and HEIC (an ISO media file with one of their brands)
  are refused by name with the advice to convert them. Everything else goes to the decoder as
  before.

- **`decode_frames_at(bytes, size)`** gives every frame of an animated GIF, WebP or PNG (APNG,
  which the PNG decoder already reads, so it needs no feature), each a whole picture already
  composed over the ones before it, with its delay. Each frame is **downsampled as it is
  decoded**, at the size `decode_at` would pick: the full-size frames are never all in memory.
  A still picture is one frame with a delay of zero, so a caller need not ask first.

- **Delays are read as browsers read them**: 10 ms or less is 100 ms. Files with a zero or
  tiny delay were made to look right in a browser, which clamps them; played as written they
  run up to ten times too fast.

- **A memory limit**, `FRAMES_MEMORY_LIMIT` (192 MiB of kept pixels): a long animation at
  full size fails with a message that says to decode it smaller, instead of taking a phone's
  memory. The limit counts what is kept, after downsampling, so the same file shown small fits.

- **`is_animated(bytes)`**: a WebP and a PNG say so in their header; a GIF does not, so its
  first two frames are decoded.

- **SVG pictures** embedding a GIF or WebP bitmap now draw it when the build has the decoder;
  without it the picture still names `"image"` in `Svg::unsupported`.

## Tests

- An animated PNG, written in the test with the `png` crate: three frames, their colours in
  order, their delays, the plain `decode` giving the first.
- An animated GIF, written with `image`'s encoder; a still GIF.
- An animated WebP, built by hand from three still WebPs (`image` writes only still ones),
  their `VP8L` chunks moved into `ANMF` chunks under a `VP8X` header; a still WebP round trip.
- Frames downsampled to the size asked; tiny delays clamped; the memory limit stopping at the
  third frame and not stopping once the frames are kept at half the size.
- Without the features: a GIF and a WebP refused with the feature named; AVIF refused by name.

The suite runs with no feature, with `gif`, with `webp` and with both.

## What is left

- A widget that plays the frames (milestone 909).
- AVIF and HEIC, which need native decoders.
