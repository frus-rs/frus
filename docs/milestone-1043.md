# Milestone 1043: a picture made smaller before it is sent

frus decoded pictures and could not write one. The messenger sent a photograph as the camera made
it: 3 to 8 MB over a phone's network, **with the place it was taken at** written in the file.

## What there is

- `ImageReduction` (`max_side`, `max_width`, `max_height`, `quality`, `apply`), which gives a
  `ReducedImage`: the new file, its type and its size. It belongs to the `images` feature.
- `frus_image::reduce`, the same work for a program without a window.
- `frus`'s own `images` feature is now part of its default ones, as its documentation said: the
  pictures came in through the widgets, and the feature itself stayed off.

## Decisions

- **Always written again**, even when the picture is small enough: a file given back untouched
  would keep the place. The price is that a small, already well compressed file may grow a little.
- **JPEG, or PNG when something shows through.** The pixels are looked at, not the format: a
  screenshot is an opaque PNG, and makes a good JPEG.
- **The colour profile stays**: a phone's photographs often have more colours than sRGB, and look
  dull without it.
- **An animation is given back as it is**: one frame of it would be another picture.
- **Off the interface's thread**, natively. A page has only one: there the browser decodes and
  writes. Some browsers give noise back from a canvas, against fingerprinting: a colour is drawn
  and read first, and such a browser is left out for frus's own code, which holds the page.

## Checked

- 6 tests of the codec (size, both limits at every side from 1 to 199, upright, nothing left
  beside the picture, transparency, profile, animation, broken files) and one of `ImageReduction`.
- A photograph of 4000 by 3000 and 3.6 MB, lying on its side, brought to 1200 by 1600: 0.6 MB in
  0.7 s natively on the development PC, 0.4 MB in 0.8 s in Edge.
- Not tried on a phone, nor in Firefox or Safari.

## Not done

HEIC, which some phones write, is refused outside Safari. Reducing a video.
