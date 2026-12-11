# Milestone 927 — Emoji where the platform has no emoji face

The stability audit's T-60: colour emoji depend on the platform's font.

## Objective

frus draws emoji with the platform's colour emoji face. Android, Windows, macOS and iOS ship one,
and frus loads Android's explicitly since milestone 784. Two places have none:

- **the web**, where a page reads no system font at all, so every emoji was an empty box;
- **a Linux desktop** without an emoji package installed, with the same result.

The goal: an application can make sure emoji are always drawn, and the documentation says
plainly where they come from.

## Alternatives weighed

- **Bundle a colour emoji face.** Noto Color Emoji is about 10 MB of bitmaps. That is more than every other bundled face together, for a binary that must stay
  light (a release APK is about 5 MB). Rejected as a default, and as a feature too: the
  monochrome face covers the need at a fifth of the size.
- **Fetch a face at run time on the web.** That needs a network, and the first frame draws boxes
  until the font arrives. An application can still do it with `add_font`, and a face it
  registers wins over the bundled one.
- **A monochrome face, opt-in, loaded last.** Chosen. Noto Emoji (OFL, about 1.9 MB) draws every
  emoji as an outline in the text's colour. It is off by default, so no application pays for it
  unasked, and it never takes over from a colour face.

## Design

A `bundled-emoji` cargo feature, threaded through `frus`, `frus-shell`, `frus-widgets`,
`frus-gpu` and `frus-text` like the other `bundled-*` features. With it, `frus-text` embeds
`NotoEmoji.ttf` and loads it into the font database **after** everything else: after the
platform's faces, the bundled ones and the faces the application registered.

The order matters because of how the shaper picks a face for an emoji that the text's own face
lacks: its last fallback pass takes the first face whose name says "Emoji". Loaded last, the
bundled face is only reached when nothing before it is an emoji face. On Windows Segoe UI Emoji
still draws the emoji; on the web, Noto Emoji does.

A few emoticons (😀 and its neighbours) are in DejaVu Sans itself and keep coming from it, as
they did before.

## Verification

- `frus-text`, with a font database built as the web's is (the bundled faces, no system font):
  the waving hand, the party popper and the pizza come from the bundled face, as real glyphs,
  not the empty box.
- `frus-text`, with Windows' colour face loaded first as the font system loads it: the emoji
  comes from Segoe UI Emoji, not from the bundled face.
- A golden, `text_emoji_bundled`, draws three emoji in the bundled face through the GPU renderer.
  It names the face, because which face wins depends on the machine (the Linux that makes the
  goldens has Noto Color Emoji installed); the choice of face is the unit tests' job.
- The other goldens are unchanged with the feature on: no golden draws an emoji.

## Left out

- **Colour on the web.** An application that wants colour emoji there registers a colour face
  with `add_font` (bundled with the application, or fetched); frus does not ship 10 MB of it.
- **Font subsetting** leaves the bundled faces whole, this one included; an application that
  wants a smaller emoji face cuts its own and registers it.
