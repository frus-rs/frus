# Test fonts

Fonts the `frus-text` tests load. None of them is embedded in a build.

- `FrusTestVariable.ttf`: a small variable font made for the tests, with `wght` and `wdth`
  axes.
- `NotoSansDevanagari-Regular.ttf` and `NotoSansThai-Regular.ttf`: the faces Android draws
  Devanagari and Thai with, from the Noto fonts (release of 2020-12-25). The complex-script
  tests put them in a stand-in `/system/fonts` and load them the way frus loads Android's
  own faces (milestone 928).

The Noto fonts are copyright Google Inc. and Google LLC, and licensed under the SIL Open Font
License 1.1, as the Noto faces in `../../assets` are.
