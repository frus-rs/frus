# Milestone 973 — AVIF pictures

`frus-image` refused AVIF and HEIC by name: their decoders are native libraries it did not
build. AVIF is now read, behind a new `avif` feature, off by default as `gif` and `webp` are.
HEIC is still refused by name.

## The decoder

AV1 is decoded by **rav1d**, the Rust port of the dav1d decoder (BSD-2-Clause). It is built
without its assembly, so it needs no assembler. It builds for:
- Windows, Linux and macOS;
- Android on arm64;
- iOS.

The crates it brings are MIT, Apache-2.0, BSD-2-Clause, Unlicense or CC0.

The decoder is called through its C-shaped API (`dav1d_open`, `dav1d_send_data`,
`dav1d_get_picture`), which rav1d exposes as Rust functions. A picture under a megapixel is
decoded on one thread: the decode already runs off the UI thread, and more threads cost more
than they save there. A larger one gets up to four. On the development machine, in release, a
6-megapixel photo of 62 KB decodes in 535 ms on one thread and 346 ms on four. Without the
assembly, rav1d is slower than dav1d.

The container is read by `frus-image` itself, in `avif.rs`, rather than by a crate: the
container crates in common use are MPL-2.0, and the part an AVIF still needs is small:
- `ftyp`: the brands, so a HEIC is told from an AVIF before anything is decoded;
- `pitm`, `iinf`, `iloc` (versions 0 to 2, from the file or from `idat`), `iref`: the
  primary picture, where its bytes are, and what refers to it;
- `iprp`: the size (`ispe`), the AV1 configuration (`av1C`), the colour (`colr`, `nclx`), the
  clean aperture (`clap`), rotation (`irot`) and mirroring (`imir`).

## What is drawn

- **Colours.** 8, 10 and 12 bits a sample, read down to 8. Chroma in full, halved one way or
  both (4:4:4, 4:2:2, 4:2:0), or none (grey). The matrix and range come from the `colr` box,
  else from the AV1 sequence header:
  - BT.601, BT.709 and BT.2020;
  - identity (RGB stored as is);
  - YCgCo;
  - full and limited range.
- **Alpha.** The auxiliary picture that refers to the primary one as its alpha (both of the
  names files use for it), premultiplied or not (`prem`).
- **Grids.** A picture made of tiles (`grid`), laid side by side and cut to the grid's size;
  its alpha may be a grid too.
- **Crop, rotation and mirroring**, in the order the file gives them (the format puts the crop
  first). `dimensions` answers the size after them, without decoding.

A file larger than 2^28 pixels is refused rather than allocated: a grid can name any size.

## Wiring

- `frus-image`: feature `avif`, which brings in rav1d with 8- and 16-bit pictures and no
  assembly. A build script names the targets rav1d builds for, as the `avif_platform` cfg, and
  sets `avif` when the feature is on there. `decode`, `decode_at`, `decode_frames` and `dimensions` read AVIF. `is_animated`
  stays `false`: only the still picture is read.
- `frus-widgets` and `frus` forward the feature, as they do `gif` and `webp`. It brings
  `images` with it.
- Without the feature, an AVIF is refused with a message that names the feature. A HEIC is
  refused with a message that says frus does not decode it.

## Tests

The pictures are made by libavif (through Pillow) and by ffmpeg with libaom. The crop is added
by a script to a libavif file, as neither tool writes one.
- `an_avif_decodes_to_its_colours`: a card in four colours is read in 4:4:4, in 4:2:0, and in
  10 bits, each colour within 6 levels.
- `an_avif_carries_its_alpha`: a ramp from opaque to clear.
- `an_avif_is_turned_as_it_says`: `irot` 3 (a quarter clockwise) gives the card upright on its
  side, sides swapped, red top-right.
- `an_avif_is_cropped_to_its_clean_aperture`: 40 by 20 from (4, 26).
- `an_avif_grid_lays_its_tiles`: two 64×64 tiles cut to 120×64.
- `an_avif_decodes_at_a_size`: downsampled to 32×24.
- `a_large_avif_decodes_on_several_threads`: the card at 1024×1024, past the megapixel where
  threads start.
- `a_heic_and_a_broken_avif_are_refused`: a HEIC by name, and half an AVIF cleanly, not as a
  HEIC.

Without the feature, `avif_and_heic_are_refused_by_name` now checks the message names the
feature.

## Not done

- **The web.** rav1d does not build for `wasm32-unknown-unknown`, so the feature is left out
  there and an AVIF is refused. The browser decodes AVIF itself; handing it the bytes is a
  later step.
- **32-bit Android (armv7)** and RISC-V: rav1d asks for a nightly feature there. The feature
  is left out on those targets (`build.rs` names them), and an AVIF is refused as on the web,
  so an application built for every Android ABI still builds.
- **Animated AVIF** (`avis` sequences): the still picture is read if the file has one; a
  sequence alone is refused by name.
- **HDR.** PQ and HLG pictures are not tone-mapped: their values are read as sRGB. ICC
  profiles are not applied.
- Chroma is upsampled by the nearest sample, not filtered.
