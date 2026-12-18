# frus-lottie-frames

Lottie animations drawn by frus at chosen frames, in a grid, so that a browser can compare
them with the reference player, lottie-web (milestone 975).

Each animation gets a row of four cells, each 160 logical pixels a side, on white. The cells
show the animation's first frame, the frame a third of the way through, two thirds, and its
last, each rounded to a whole frame. `web/reference.html` lays out the same frames with
lottie-web's SVG renderer. `scripts/lottie-frames-check.py` opens both pages in the same
headless browser and compares them cell by cell.

The animations and the player are other people's files, so they are not kept here:

- a folder of `.json` animations. lottie-android's snapshot assets (Apache-2.0) are a good
  source. `build.rs` compiles in every `.json` of the folder `LOTTIE_SAMPLES` names;
- `lottie.min.js` from the `lottie-web` package on npm (MIT).

```sh
pip install websocket-client pillow
cd scripts/lottie-frames
LOTTIE_SAMPLES=<folder> frus build web
cd ../..
python3 scripts/lottie-frames-check.py scripts/lottie-frames/target/frus-web/frus-lottie-frames <folder> <lottie.min.js>
WEBGL=1 python3 scripts/lottie-frames-check.py ...   # frus through WebGL 2
```

A cell fails when more than 2 % of its pixels differ by more than 40 levels on a channel.
`KEEP=<dir>` keeps both screenshots and the cells that differ.

Some cells are expected to fail:
- a cell that uses something `Animation::unsupported()` names, which frus does not draw;
- a translucent colour: frus blends translucent colours in linear light and the reference
  player blends them in sRGB, so a translucent stroke can come out paler;
- an inverted mask on a layer that is not at the composition's origin. lottie-web's SVG
  renderer builds the inverted mask's rectangle in the layer's own space, so it misses the
  content and the mask acts as if it were not inverted. frus inverts in the composition's
  space, as lottie-web's canvas renderer does (milestone 976).
