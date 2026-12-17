# Bundled fonts

The framework's default fallback fonts, loaded by `frus_text::new_font_system`,
for deterministic text rendering on every platform — Android in particular, where
the system "sans-serif" alias resolves to no default font at all.

- `DejaVuSans.ttf` — the "DejaVu Sans" family, the default sans-serif.
- `DejaVuSansMono.ttf` — the "DejaVu Sans Mono" family, the default monospace.

- `NotoEmoji.ttf` — "Noto Emoji", the monochrome emoji, behind the `bundled-emoji` feature
  (off by default): the last resort for an emoji when the platform has no colour emoji face.

## Licence

The **DejaVu** fonts, derived from Bitstream Vera, are under a permissive free
licence that allows redistribution and embedding. See
<https://dejavu-fonts.github.io/License.html>.
Bitstream Vera Fonts Copyright © 2003 Bitstream, Inc.; DejaVu changes
Copyright © their authors.

**Noto Emoji** and **Noto Naskh Arabic** are Copyright 2013 Google LLC, under the SIL Open
Font License, Version 1.1, which allows bundling and embedding them with any software. See
<https://openfontlicense.org>.
