# Milestone 876 — Hardening a build against passive inspection

## Objective

Unzip a released application and run `strings` on the `.so`, the desktop executable or the
`.wasm`, and every URL, link and path it was built with is there in plain text. Anyone can read
the application's whole map of endpoints without running it or attaching a tool. A developer
asked that a frus build give nothing up to that passive look: `strings`, `grep`, `unzip` and a
casual decompile should reveal none of the application's strings.

The honest limit was agreed with the developer first and is written into every public page this
milestone ships: this is **obfuscation, not secrecy**. The application decrypts a string to use
it, so the key is in the binary; a debugger, the device's memory or a network proxy still recover
the value. A real secret belongs on a server (and the connection should pin its certificate). What
this buys is the ordinary case — an application that simply should not advertise its backend to
everyone who downloads it.

## Change

Two macros in `frus-macros`, re-exported from `frus` (and `frus-widgets`):

- **`frus::obfuscated!("literal")`** encrypts the bytes of one string literal when the application
  compiles and decrypts them once, at first use, behind a `OnceLock`. It evaluates to a
  `&'static str`. The generated code names only `::std`, so it holds on every platform with no
  runtime crate; the decryption is a short XOR keystream (a splitmix64 generator), one-time and
  cheap.
- **`#[frus::obfuscate_strings]`** on a module, function or `impl` rewrites every string literal
  in an **expression** position. It works on the **parsed syntax tree** (a `syn` visitor), not the
  raw tokens, so each literal is judged by where it actually sits: a literal in a pattern (`match`,
  `if let`), a `const`/`static` initializer, a `const` block or `const fn` body or a const
  generic, a type's `'static`, an attribute's contents, and the body of any nested macro (so a
  `format!` template stays a literal) are all left alone. **`frus::plain!`** is the opt-out — it
  hands a literal straight back, and because a macro body is opaque to the tree it needs no special
  case.

  A first cut walked the raw token stream and got two things wrong (caught in review): it fired on
  any `const`/`static` ident, so a `'static` lifetime (`-> &'static str`), a const generic and a
  `+ 'static` bound were mistaken for a `const`/`static` item and the code after them was passed
  through **unchanged — a silent plaintext leak**; and it rewrote literals in pattern position,
  which does not compile (`match s { "a" => … }`). The syntax-tree visitor fixes both for free: a
  pattern literal is a `Pat`, not an `Expr`, and a lifetime, a bound and a generic parameter are
  not items. The visitor must, however, be told not to descend into an **attribute**: `syn` walks
  `#[doc = "…"]` (what a `///` comment becomes) and any `#[key = "…"]` through `visit_expr_mut`, so
  without a `visit_attribute_mut` override a documented item compiled to `#[doc = { … }]` — not a
  literal — and failed (a second-round review catch). A probe for each shape, documented and
  deprecated items among them, is in the strings check, built as a stripped release binary.

The **per-build key** is fresh entropy per literal by default, so two builds never share their
obfuscation and the same string in two places encrypts differently; it is split into four 16-bit
parts combined at runtime, so no single 64-bit constant in the binary is the key. Setting
`FRUS_OBFUSCATION_SEED` derives each key only from that seed and the literal's own bytes, for a
reproducible build.

**Release symbol hardening** was already in place — the workspace and the generated template both
set `strip = true` in `[profile.release]`, which drops symbol names and debug info from the `.so`,
the desktop executable and the `.wasm` — and is now documented as part of this story (the template
comment, the guide) and left toggleable (the `profile` profile keeps the symbols a profiler
needs).

A new guide, **docs/guide/hardening.md**, shows both macros, states plainly what passive-inspection
hardening protects (`strings`, `grep`, unzip, scanners, casual RE) and what it does not (debugger,
on-device memory, proxy), and points real secrets at the server with certificate pinning. A
repeatable check, **scripts/strings-hardening-check.sh**, builds a tiny program around a sentinel
URL both ways and asserts the sentinel is present in the plain build and absent from the obfuscated
one, for the desktop executable and the `.wasm` (and, given a release APK, its `.so`).

## Alternatives weighed

- **Whole-program or control-flow obfuscation (an LLVM pass, symbol mangling beyond `strip`).**
  Far heavier, toolchain-specific, and it fights the optimiser and the "fluid and light" budget
  for no gain against the stated threat, which is a passive reader, not a reverse-engineer with a
  disassembler. String-level obfuscation answers exactly the ask (unzip/`strings`/`grep`) at
  near-zero runtime cost.
- **A build-script pass that rewrites `.rs` sources.** Would reach literals the attribute cannot
  (inside macros), but it rewrites the developer's files, breaks hot reload and incremental
  builds, and is a sharp edge for little benefit. A proc-macro is opt-in, local and leaves the
  source untouched.
- **Real encryption with a key the application fetches.** That is the server-side-secret answer,
  which the guide points at; it is a different feature (a network round trip, a trust decision),
  not a way to hide a literal in the binary. Conflating the two is exactly the false sense of
  safety the honest-limit wording guards against.
- **A heavy crypto dependency (ChaCha20, AES).** Pointless when the key ships beside the
  ciphertext: it would add weight and dependencies without making anything secret. A light
  keystream is the right strength for obfuscation.
- **Obfuscating in debug too, versus a plain debug arm.** The macro obfuscates unconditionally, in
  debug and release alike, so what you test is what ships and the round-trip is testable in an
  ordinary `cargo test`. The decode is one-time and behind a `OnceLock` (not a thread-local), so
  it does not break `frus run`'s hot reload; a debug build is never shipped, so the one-time cost
  there does not matter.

## Opt-in and overridable

Obfuscation is opt-in, per literal (`obfuscated!`) or per file (`#[obfuscate_strings]`), with
`plain!` to exclude a single literal. The release strip is on by default for what you ship,
documented in the template's manifest, and toggleable (`strip = false`, or the `profile` profile).

## Tests

- `frus-macros` unit tests: the keystream is its own inverse over ASCII, empty, unicode and
  escaped strings; the cipher differs from the plaintext and holds no run of the host bytes; a
  pinned seed is reproducible and a fresh one is not; a string literal token is told from a
  number or a byte string.
- `frus-macros/tests/obfuscate.rs`: `obfuscated!` round-trips a URL, escapes, unicode and raw
  strings, and yields a `&'static str`; `#[obfuscate_strings]` rewrites a module and a function,
  leaving a `format!` template, a `plain!` opt-out, a `const` and an attribute alone; the
  `'static`-return, `+ 'static`-bound and const-generic shapes compile and obfuscate; and a
  `match`/`if let` on `&str` compiles with its patterns intact. A visitor-level test confirms an
  expression literal is rewritten while a pattern literal and a `const` initializer are not.
- `scripts/strings-hardening-check.sh`: the decisive leak check — for **both** `obfuscated!` and
  `#[obfuscate_strings]` (the latter through a `-> &'static str` accessor, with a `match` on
  `&str` alongside to prove that shape compiles), the sentinel
  `https://sentinel-passive-check.example/secret-path` is present in the plain desktop executable
  and `.wasm`, and absent (with no 6+ character chunk of its host or path) from the obfuscated
  ones; `--apk` extends it to the Android `.so`.
- The guide's examples are compiled (and the asserting ones run) as doctests of `frus`.
