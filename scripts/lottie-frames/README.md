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

`Animation::unsupported()` names what frus does not draw of an animation. A cell that fails
for one of those reasons is expected to fail. frus also blends translucent colours in linear
light, while the reference blends them in sRGB, so a translucent stroke can come out paler.
