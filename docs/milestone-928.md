# Milestone 928 — Complex scripts checked as Android draws them

The stability audit's T-61: shaping of complex scripts was right on the devices tried, but no test
held it there for Devanagari, Thai and Arabic on Android.

## Objective

On Android frus loads none of the platform's fonts up front. When a script first needs a face, it
reads `fonts.xml`, finds the family for that script and loads its file from `/system/fonts`
(milestone 784). Arabic is drawn with the bundled Noto Naskh Arabic. Shaping is where these
scripts fail visibly, and the failures are easy to miss in a test that only counts glyphs:

- **Devanagari**: consonant clusters must become conjuncts ("क्ष" is one glyph), the vowel sign
  "ि" is drawn *before* the consonant it follows in the text, and "र्" before a consonant
  becomes the reph mark above it, with no visible virama.
- **Thai**: vowel and tone marks take no room of their own, and a tone over an upper vowel sits
  above the vowel, not inside it.
- **Arabic**: letters take their joined forms, lam and alef make their ligature, and the line
  runs right to left.

## Alternatives weighed

- **Goldens on a phone.** They would show the real platform faces, but no test can run them, and
  the phone's faces change with each Android release. A visual check on a device stays useful;
  it is not a guard.
- **Pixel goldens in `frus-test`.** The headless renderer uses the desktop's font system, not
  the Android loader, so it would test the wrong path.
- **Shaping goldens through the Android loader.** Chosen. The faces Android ships for Devanagari
  and Thai (Noto Sans Devanagari, Noto Sans Thai, OFL) are test fixtures; a test writes them to a
  stand-in `/system/fonts` with a `fonts.xml` written as Android's is, and builds a font system
  with the bundled sans and frus's Android fallback. The same code that loads the faces on a
  phone loads them here.

## Design

Three tests in `frus-text`, one per script. Each checks the failures above explicitly, then
compares the shaped glyphs of a few lines with a golden in `crates/frus-text/tests/goldens/`: the
glyph id, the face, the cluster, the position, the offsets and the advance, rounded to a tenth
of a pixel at 100 px. A change in the shaper, the fork of the text layout or the fallback shows
up as a readable diff. `FRUS_UPDATE_GOLDENS=1` writes the goldens again, as for the image
goldens.

The goldens hold the same on Windows and on Linux: they depend only on the fixture faces and the
shaper, not on the machine's fonts.

A pre-existing test that names the Arabic and monospace families now requires their features,
so `frus-text`'s tests build with only some bundled faces turned on.

## Left out

- **Other Indic scripts** (Bengali, Tamil, Telugu…). They go through the same loader and shaper;
  Devanagari stands for them. A golden per script is cheap to add when one goes wrong.
- **The device check** of these lines in Android's own faces, release by release.
