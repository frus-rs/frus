# Milestone 909 — `AnimatedImage`

## Analysis

Milestone 908 gave `frus_image::decode_frames_at`, every frame of an animated GIF, WebP or PNG
with its delay, but nothing played them: `Image` showed the first frame and stood still. A
sticker, a reaction, a loading spinner shipped as a GIF looked broken.

## Technical decisions

- **A widget of its own**, `AnimatedImage`, rather than playing inside `Image`. `Image`'s
  animated value is already the crossing over its placeholder, and its cache holds one
  `ImageHandle` per source and size; an animation needs a timeline and every frame. The shape
  is `Lottie`'s, which already plays a timeline: the value runs from nought when the frames
  are here to ten thousand plays when looping, read modulo one, linear, and the paint picks
  the frame from it.

- **The frames are decoded once per process** for a source (embedded bytes by address, or a
  URL) and a size, and kept as one `ImageHandle` each: playing is choosing which handle to
  draw, a binary search over when each frame ends. The renderer uploads each frame once, the
  first time it is shown.

- **Off the interface's thread.** A long GIF takes tens of milliseconds to decode on a phone.
  Embedded bytes are decoded on a thread of their own, and fetched ones where the fetcher
  hands them over; the Web, with no threads, decodes at once. Until then the widget is
  `State::Loading`, takes the room it was given, and counts in `images_in_flight`, so the shell
  keeps frames coming until the animation is there. It plays from its first frame when it
  arrives, not from when the widget appeared.

- **Decoded at the size shown**, by the rule `Image` uses (the box in physical pixels, in
  steps of 32, or `cache_width`/`cache_height`), because every frame is kept. One that would
  pass `FRAMES_MEMORY_LIMIT` fails with a message saying to show it smaller.

- **Loops by default.** Most GIF and WebP animations are made to loop, and browsers play them
  so; `repeat(false)` plays once and rests on the last frame, `speed` scales the rate,
  `animate(false)` holds the first frame. A still picture is shown still and asks for no
  frames.

- **`Image` says once** in the console, at the info level, that it shows the first frame of an
  animated picture and that `AnimatedImage` plays it.

## Tests

- The frame shown at each moment of a play, from the delays; past the end, the last.
- Looping, playing once, speed, held still, a still picture not playing.
- The painted primitive is the frame the value points at (by pointer).
- Its own size, or the one given with the picture's ratio.
- An animated PNG embedded and decoded on its thread, then played; bytes that are not a
  picture failing with a reason and keeping the room given.

## What is left

- A playing animation redraws every display frame, as `Lottie` does, even when its own frames
  change ten times a second. Asking for a frame only when the picture changes would save work
  on a phone.
- The loop count a file asks for (a GIF that plays three times) is not read: it loops or plays
  once as the widget says.
