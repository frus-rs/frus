# Milestone 891 — A guard for the text forks' divergences

`frus-cosmic-text` (a fork of cosmic-text 0.19.0) and `frus-glyphon` (a copy of glyphon 0.12.0)
each carry a handful of `frus`-marked changes, documented in their READMEs and re-applied by hand
on every upstream upgrade. The stability audit (T-62) flagged the risk: a change silently dropped
during a re-apply would compile and pass the rest of the suite while quietly removing a capability
frus depends on — a variable-font axis, a per-span language, Android's lazy face loading, or the
shader fix that lets text draw under OpenGL ES.

## Design

Two tests, each pinning the divergences so a miss fails loudly rather than silently.

`crates/frus-cosmic-text/tests/frus_divergences.rs`:

- **Behaviour** where it is only the fork's: `FontFeatures::set` and `FontVariations::set` keep the
  last value for a tag set twice (upstream pushed both), and `Attrs::compatible` splits a run when
  the language, the axes or the fallback families differ (upstream compared only
  family/stretch/style/weight).
- **Compile-time references** for the divergences whose behaviour needs a built `FontSystem` (which
  loads fonts, too much for a unit test): `FontSystem::set_fallback` and `get_font_instance` are
  named in a dead-code function, and `Fallback::load_faces` is overridden in an `impl` — any of
  them removed is a compile error here.

`crates/frus-glyphon/tests/frus_shader_divergence.rs` embeds `shader.wgsl` with `include_str!` and
checks the one change: the fragment stage reads its own `FragmentInput` struct (not the vertex
output), that struct carries no `@invariant`, and the `frus:` marker is still there. A revert to
upstream — the fragment stage reading the vertex output — drops `FragmentInput` and fails the test,
before it reaches a GLES device and blanks every glyph.

These are the authoritative check the READMEs describe in prose; when the forks are retired (both
changes are proposed upstream), the tests go with them.
