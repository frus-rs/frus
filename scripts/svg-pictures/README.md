# frus-svg-pictures

The SVG pictures of the desktop reference test (`crates/frus-test/tests/svg.rs`), drawn by
frus in a grid, so that a browser or a phone can be compared with the reference renderer
too (milestone 974). The pictures are the test's own files, `crates/frus-test/tests/svg/`.

Each picture fills a cell 160 logical pixels a side, on white, six to a row from the
top-left corner. `scripts/svg-pictures-check.py` cuts a screenshot into cells and compares
each with resvg's picture, with the desktop test's tolerance.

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
size in pixels. A phone is not done yet: six cells do not fit across its screen at its scale,
so the grid needs a layout that does first.
