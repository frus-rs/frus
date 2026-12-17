# Milestone 929 — The fork guard also reads the README and the marks

A follow-up to milestone 891, which guards `frus-cosmic-text`'s divergences from cosmic-text
0.19.0 through its API and the behaviours only the fork has. That guard says nothing when the
README and the source disagree. Writing this milestone found one: the CR LF fix in
`bidi_para.rs`, marked `frus` in the source, was missing from the README's list of changes. The
next upgrade, done from the README, would have dropped it.

## Design

`crates/frus-cosmic-text/tests/readme_and_marks.rs` holds a list of the changes. For each one it
gives the README line that describes it, the places in the source that make it (a file and a
piece of its text), and the `frus-text` tests that fail without it. Four tests check:

- every change is described in the README and found where the list says;
- every bullet of the README's list is in the list here, so a change described but not guarded
  fails;
- the `frus-text` tests named for each change still exist;
- the lines marked `frus` in each source file are as many as counted, and no other file has
  any. A change lost in an upgrade takes its marks with it, and one added without being written
  down adds some: either way a count changes.

Two mutations were tried: the CR LF bullet taken out of the README, and its `frus` mark taken
out of `bidi_para.rs`. Each failed two of the four tests.

The README now lists the CR LF change. `frus-glyphon`'s README also lists its one addition,
`TextAtlas::sizes`, which its crate documentation already named.

## Left out

- A diff against the original crate's source. It would be the strongest check, but the original
  is not a dependency, so the test would need it downloaded.
