# frus-svg

SVG pictures drawn as frus's own vector paths.

**Layer:** Foundations. `Svg::parse` reads an SVG file with [usvg](https://crates.io/crates/usvg) into shapes in the picture's coordinates; `Svg::paint` draws them into a `Scene` at any size, as paths the renderer tessellates at the size shown, so a picture stays sharp at any zoom.

Drawn: paths and fill rules; strokes with width, caps, joins, miter limit and dashes; flat colours and linear and radial gradients (any number of stops, spread method, transform); patterns, for fills and strokes, in any units, with `viewBox` and `patternTransform`; group opacity and blend modes; clip paths; masks, luminance and alpha; filters made of Gaussian blurs, drop shadows, offsets, floods, merges, `over`/`in`/`out` composites, blends, and the colour matrices and straight-line component transfers that mean the same in sRGB as in linear light (blends and `atop`/`xor`/`lighter` composites when the filter works in sRGB), dilations and erosions; every other filter (lighting, turbulence, convolution, displacement, arithmetic compositing, colour operations in linear light) by drawing its group once as a bitmap, the rest of the picture staying vectors (the `bitmap-filters` feature, on by default here and `svg-filters` in `frus`); embedded PNG and JPEG bitmaps (GIF and WebP too with the `gif` and `webp` features) and SVG pictures (from `data:` addresses only: a picture never opens a file it names); text (`<text>`, `<tspan>`, positions, anchors and fonts), shaped by frus's own text stack and drawn as glyph outlines. Not yet: a filter that needs a bitmap over text or over a bitmap (drawn unfiltered), a pattern so fine that one shape holds thousands of its tiles, and text on a path, rotated glyphs, `textLength`, decorations and vertical text, each named by `Svg::unsupported`.

Applications use it through `SvgPicture` in `frus`, with the `svg` feature.

## Part of frus

See the [frus repository](https://github.com/frus-rs/frus).
