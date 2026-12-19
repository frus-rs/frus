# frus-svg-pictures

The SVG pictures of the desktop reference test (`crates/frus-test/tests/svg.rs`), drawn by
frus in a grid, so that a browser or a phone can be compared with the reference renderer
too (milestone 974). The pictures are the test's own files, `crates/frus-test/tests/svg/`.

Each picture fills a cell 160 logical pixels a side, on white, six to a row from the
top-left corner. `scripts/svg-pictures-check.py` cuts a screenshot into cells and compares
each with resvg's picture, with the desktop test's tolerance.

The `references` binary draws each picture at least 8 times larger and averages it down in
linear light, the way frus covers an edge, with every pattern tile a whole number of pixels so
that resvg's tiles do not drift; a picture with a filter is drawn at its own size
(milestone 979).

## On the web

```sh
cd scripts/svg-pictures
cargo run --release --features references --bin references -- ../../target/svg-pictures-ref
frus build web
cd ../..
python3 scripts/svg-pictures-check.py web scripts/svg-pictures/target/frus-web/frus-svg-pictures target/svg-pictures-ref
WEBGL=1 python3 scripts/svg-pictures-check.py web scripts/svg-pictures/target/frus-web/frus-svg-pictures target/svg-pictures-ref
```

The browser runs headless at scale 1. `WEBGL=1` hides WebGPU from the page, so frus draws
through WebGL 2. `firefox` in place of `web` runs headless Firefox. For WebKit, the engine of
Safari, take the screenshot with Playwright, then compare it:

```sh
node scripts/svg-pictures-webkit.mjs http://localhost:8080/index.html page.png   # the site served
python3 scripts/svg-pictures-check.py png page.png target/svg-pictures-ref 160 0 0
```

## Elsewhere

`python3 scripts/svg-pictures-check.py png <screenshot> <refs> <cell pixels> <x> <y>` compares a
screenshot taken another way, its first cell at `(x, y)`, with references made at the cell's
size in pixels.

## On a phone

Layout is in whole logical pixels, so on a screen whose scale is not a whole number the cells
are not 160 physical pixels: the application picks the largest side under 160 that is a whole
number of both kinds of pixel, and a top below the status bar that is too (`Grid::at`). It
prints them to the log:

```sh
cd scripts/svg-pictures
cargo apk build --release --lib          # with a release signing key; see below
adb install -r <apk>
adb shell am start -n dev.frus.svgpictures/android.app.NativeActivity
adb logcat -d | grep svg-pictures:       # "cells 153 pixels a side from (0, 102)" at scale 2.55
adb shell screencap -p /sdcard/shot.png && adb pull /sdcard/shot.png
cargo run --release --features references --bin references -- ../../target/svg-pictures-ref-153 153
cd ../..
python3 scripts/svg-pictures-check.py png shot.png target/svg-pictures-ref-153 153 0 102
```

`cargo apk build --release` needs `[package.metadata.android.signing.release]` in
`Cargo.toml`, pointing at a key of your own (the debug keystore will do); it is not kept in the
repo. A debug build needs none but is far larger.
