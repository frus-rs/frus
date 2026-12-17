# Hardening a build against passive inspection

Unzip a released application and run `strings` on what is inside, and the URLs, links and paths
it was written with are right there in plain text. Anyone can list every endpoint the
application talks to without running it, reading a line of its code or attaching a single tool to
the device. This page is about closing that easy window: making a shipped binary reveal nothing
to a passive look.

Two things to be clear about before anything else, because they decide what this is for.

**This is obfuscation, not secrecy.** The application has to decrypt a string before it can use
it, so the key is in the binary alongside the encrypted bytes. Hardening a build this way stops
`strings`, `grep`, `unzip`, automated scanners and a casual reverse-engineer. It does **not** stop
someone who runs the application under a debugger, reads the device's memory while it is running,
or points a proxy at its traffic and watches the request go out. Those recover the value every
time.

**So a real secret does not go in the application at all.** An API key, a token, a password — if
it would do damage in someone else's hands, it belongs on a server you control, behind a request
the application makes, and never in the shipped bytes. Hiding it with the tools on this page only
makes it look safe. For the traffic itself, [pin the server's certificate](network.md) so the
easy proxy route is closed too. What these tools are genuinely good for is the ordinary case: an
application that works against your own backend and simply should not hand its map of endpoints to
everyone who downloads it.

With that settled, here is how.

## One literal at a time

`frus::obfuscated!` takes a string literal and hides it. The bytes are encrypted when the
application compiles; they are decrypted once, the first time the value is used, and kept. It
evaluates to a `&'static str`, so it drops into any place a string slice goes:

```rust
let endpoint = frus::obfuscated!("https://api.example.com/v1");
assert_eq!(endpoint, "https://api.example.com/v1");
```

Run `strings` on the release binary afterwards and `api.example.com` is not in it; what is there,
where the literal was, is a run of random-looking bytes. The decryption is a short keystream over
those bytes, run behind a `OnceLock`, so it happens at most once however often the value is read —
the cost after the first use is the cost of reading a `&'static str`, which is nothing.

Because the value is produced at runtime, it is not a constant: `obfuscated!` cannot stand in a
`const` or `static`. Where you have a `const URL: &str = "…";` today, make it a function that
returns the obfuscated value instead:

```rust
fn api_url() -> &'static str {
    frus::obfuscated!("https://api.example.com")
}
# assert_eq!(api_url(), "https://api.example.com");
```

## A whole file at once

Wrapping every literal by hand is tedious and easy to forget one. `#[frus::obfuscate_strings]` on
a module, a function or an `impl` routes **every** string literal inside it through the same
machinery:

```rust
#[frus::obfuscate_strings]
mod api {
    pub fn base() -> &'static str { "https://api.example.com" }
    pub fn orders() -> &'static str { "/v2/orders" }

    // Kept visible on purpose — see "The opt-out" below.
    pub fn scheme() -> &'static str { frus::plain!("https") }
}

assert_eq!(api::base(), "https://api.example.com");
assert_eq!(api::scheme(), "https");
```

The attribute is deliberately careful about where it reaches, so that applying it to a file never
changes what the file *means*. It leaves these alone:

| Left untouched | Why |
| --- | --- |
| A literal in a **pattern** — a `match` arm, `if let`, `while let` | A decoded block is not a pattern. The scrutinee and the arm bodies *are* expressions, so those are hidden. |
| Attribute contents — `#[doc = "…"]`, `#[cfg(…)]` | They are not expressions; a runtime value makes no sense there. |
| The body of any macro — `println!`, `format!`, `vec!`, one of your own | Each macro's grammar is its own. A `format!` template *must* stay a literal, so the attribute never touches one. |
| `const` and `static` initializers, `const fn` bodies, `const { … }` blocks, const generics | A value decoded at runtime is not a constant. |

The attribute reads the parsed syntax tree, not the raw tokens, so a `'static` in a return type or a bound, a `const` generic and a `*const` pointer are seen for what they are and never mistaken for a `const`/`static` item whose body should be left alone.

Two consequences follow from that table, and they are the limits to keep in mind.

First, **a literal inside a macro call is not hidden.** The URL in `println!("connecting to
https://…")` or in the second argument of `format!` stays in plain text, because the attribute
does not read inside a macro body. If you want it hidden, pull it out:

```rust
let url = frus::obfuscated!("https://api.example.com");
println!("connecting to {url}");
```

Second, **a literal another macro produces is invisible to the attribute.** It rewrites the
literals it can see in the source; a string that a different macro expands to later never passes
under it.

Everywhere else — the right-hand side of a `let`, a function argument, a struct field, a value
returned from a function, the arms of an `if` or a `match` *expression* — the literals are
hidden.

## The opt-out

Sometimes a literal must stay a plain literal even inside an `#[obfuscate_strings]` scope: a value
that has to be a constant, a format template you did pull into the scope, a marker another tool is
meant to find in the binary. `frus::plain!` hands a literal straight back, un-obfuscated:

```rust
assert_eq!(frus::plain!("https"), "https");
```

The attribute leaves every macro body untouched, so `plain!` needs no special case — it simply
works out to the literal it wraps. It is the blessed, zero-cost way to say "leave this one".

## The build's values

A value given to the build (`frus run --define`, `.env`, a flavor's `defines`) and read with
`#[frus::env]` is a constant, plain in the binary like a literal. Mark a text field
`#[obfuscate]`, or the whole struct `#[frus::env(obfuscate)]`, and it is stored the way
`obfuscated!` stores a literal:

```rust,ignore
#[frus::env]
pub struct Env {
    #[obfuscate]
    pub api_url: &'static str,
    #[obfuscate]
    pub maps_key: Option<&'static str>,
    pub retries: u16,
}
```

Only text is obfuscated, a `&'static str` or a `String`: `strings` finds text, not the bytes of
a number. An obfuscated field is not an associated constant (`Env::API_URL`), since a constant
is written out wherever it is used; read it from `Env::get()`. Its default, if it has one, is
hidden too. The same limit holds: the key is in the binary, so this keeps a value from a passive
look, not from someone who runs the application.

## Files

A picture, an SVG, an animation or a clip embedded with `include_bytes!` is in the binary as it
is on disk: its header, its text, its pixels, for anyone who unzips the package. `embed_asset!`
with `obfuscate` stores the file the way `obfuscated!` stores a literal, and hands the widgets
the bytes they take, decrypted the first time they ask:

```rust,ignore
let logo = Image::memory(frus::embed_asset!("assets/logo.png", obfuscate));
let intro = VideoPlayerController::asset(frus::embed_asset!("assets/intro.mp4", obfuscate));
```

The path is taken from the directory of the crate's `Cargo.toml`. Without `obfuscate` it is
`include_bytes!` from there. What this costs: the cipher is in the binary and the decrypted copy
is in memory for the rest of the run, so the file is held twice, and decrypting is a pass over
every byte the first time. That is nothing for an icon and real for a video of tens of
megabytes, which also makes every download that much larger: keep large media out of the binary.
And the limit again: the key is in the binary, so this stops a passive look at the package, not
someone who runs it.

A video is a case of its own: the platform players read files, so `VideoPlayerController::asset`
writes the bytes it is given, decrypted, to the application's cache folder the first time it
plays them (a `blob:` address on the Web). An obfuscated clip is hidden in the package, not on a
device that has played it.

## The per-build key

The key that encrypts the literals is generated **per build**, not baked into the framework, so no
two builds share their obfuscation and the same string written in two places does not encrypt to
the same bytes. The key is split across the output rather than stored as one constant, so there is
no 64-bit value sitting in the binary that *is* the key. (A determined reverse-engineer with a
disassembler can still reconstruct it — that is the honest limit again; this raises the bar on a
passive look, it does not lock the door.)

Fresh randomness every build is exactly wrong for a **reproducible build**, where the same source
must produce the same bytes. Set `FRUS_OBFUSCATION_SEED` to pin it: with the variable set, each
literal's key is derived only from that seed and the literal's own text, so the output is
identical across machines and runs. `frus build` passes the environment through, so set it there,
or in CI:

```text
FRUS_OBFUSCATION_SEED=$(git rev-parse HEAD) frus build apk
```

Pin it to something that changes when you intend the obfuscation to change (the commit, the
version) and stays put when you do not.

## Stripping the shipped binary

Hiding the strings is half of a passive look; the other half is the symbol table. A binary built
with its symbols lists the name of every function in it, which is its own map of what the
application does. frus's release profile drops them: the `[profile.release]` in a generated
project's `Cargo.toml` carries

```toml
[profile.release]
strip = true        # symbol names and debug info out of the shipped binary
```

and `frus build` builds in release, so the `.so` it packages for a phone, the desktop executable
and the `.wasm` for the web are all stripped of their symbols already. `strip = true` is the same
as `strip = "symbols"`: it removes both the symbol names and the debug information. It is on by
default for what you ship and documented in the manifest, so you can see it and change it; the
`profile` profile (`frus build --profile`) deliberately turns it back off, because a profiler
needs the names.

A debug build keeps everything — its symbols and its plain strings — which is right: it is for
your machine, it never leaves it, and `frus run`'s hot reload wants it that way. `obfuscated!` and
`#[obfuscate_strings]` do their work in a debug build too (the value is still decoded at runtime),
so what you test is what ships; only the symbol table differs between the two.

## Checking it worked

Trust but verify. After a release build, look for a string you know is in the application and
confirm it is gone:

```text
# Desktop
strings target/release/my_app | grep -i api.example.com      # expect nothing

# Android — the string lives in the .so inside the APK
unzip -p target/release/apk/my_app.apk lib/arm64-v8a/libmy_app.so | strings | grep -i api.example.com

# Web
strings web/pkg/my_app_bg.wasm | grep -i api.example.com
```

If any of those prints the host, that literal was not routed through `obfuscated!` — it is sitting
in a `const`, inside a macro, or in a file the attribute was not applied to. The repository's own
check, `scripts/strings-hardening-check.sh`, builds a tiny program with a known sentinel URL both
ways — a plain literal and `obfuscated!`, a `#[frus::env]` field given the URL as a define,
plain and `#[obfuscate]`d, and an SVG holding it embedded with `embed_asset!`, plain and
obfuscated — for the desktop executable and the `.wasm`, and asserts the sentinel is present in
the plain builds and absent from the others. Run it after changing anything here.

## In one paragraph

Wrap the endpoints you would rather not advertise in `frus::obfuscated!`, or put
`#[frus::obfuscate_strings]` over the module that holds them and `frus::plain!` around the few that
must stay plain. Ship in release, which strips the symbols. Remember what you have bought: a
binary that gives up nothing to `strings`, `grep` or unzip, and nothing at all to a debugger, the
device's memory or a proxy — so keep every real secret on the server, and pin its certificate.
