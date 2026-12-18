# frus-lottie

Lottie animations drawn as frus's own vector paths.

**Layer:** Foundations. `Animation::parse` reads a Lottie file (Bodymovin JSON) with [velato](https://crates.io/crates/velato), and `Animation::paint` draws any moment of it into a `Scene` at any size, as paths the renderer tessellates at the size shown.

Drawn: shapes and their animated properties, fills, strokes (widths, caps, joins, dashes), flat colours and linear and radial gradients (with their own opacity), layer opacity, clips and masks (one added, or several intersected), the blend modes of mattes, image layers (a PNG or JPEG embedded in the file, or given by the application with `Animation::with_image`), text layers in the application's fonts, and their animators: position, anchor, scale, skew, rotation, opacity, fill colour and tracking, given to each character by range selectors. Not yet: the even-odd fill rule (every shape is filled non-zero), masks that add up, subtract or differ, inverted, faded or expanded masks, expression and random selectors, the other animator properties (the stroke's, 3D turns) and text on a path, all named by `Animation::unsupported`.

Applications use it through the `Lottie` widget in `frus`, with the `lottie` feature.

## Part of frus

See the [frus repository](https://github.com/frus-rs/frus).
