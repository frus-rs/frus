// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus-macros` — the compile-time macros of frus.
//!
//! - [`include_font!`] embeds a font file the way `include_bytes!` does, and lets `frus build`
//!   swap in a copy cut down to the characters the application can show (milestone 823).
//!   Applications reach it as `frus::fonts::include_font!`.
//! - `messages!` reads an application's Fluent files at compile time and writes one function
//!   per message, its arguments typed (milestone 826). Applications reach it as
//!   `frus_l10n::messages!`, or `frus::l10n::messages!` with the `l10n` feature.
//! - `#[derive(Routes)]` turns an enum into an application's routes: their patterns, the parsing of
//!   a location into a variant and the location of a variant (milestone 826). Applications
//!   reach it as `frus::Routes`.
//! - `#[plugin]` turns a trait declaring a plugin's calls and events into its Rust: the
//!   functions an application calls and the contract of a side written in Rust (milestone 864).
//!   Plugins reach it as `#[frus::plugin]`.
//! - `obfuscated!` and `#[obfuscate_strings]` hide string literals from passive inspection of a
//!   release binary — `strings`, `grep`, unzip — by encrypting them at compile time and
//!   decrypting at first use (milestone 876). Applications reach them as `frus::obfuscated!` and
//!   `#[frus::obfuscate_strings]`.
//! - `embed_asset!` compiles a file of the application into it, from the crate's root, plain or
//!   obfuscated, as the bytes the image, SVG, Lottie and video widgets take (milestone 968).
//!   Applications reach it as `frus::embed_asset!`.

#![deny(missing_docs)]

mod dotenv;
mod embed;
mod env;
mod messages;
mod obfuscate;
mod plugin;
mod plugin_declaration;
mod routes;

use std::path::{Path, PathBuf};

use proc_macro::{Delimiter, Group, Ident, Literal, Punct, Spacing, Span, TokenStream, TokenTree};

/// The variable `frus build` sets to the directory holding the cut-down fonts.
const SUBSET_DIR: &str = "FRUS_FONT_SUBSET_DIR";

/// Embeds a font file, as `include_bytes!` would, and evaluates to its bytes, a
/// `&'static [u8; N]`.
///
/// ```ignore
/// frus::fonts::add_font(frus::fonts::include_font!("../assets/fonts/Inter-Regular.ttf").to_vec());
/// ```
///
/// The path is relative to the file that writes it, like every `include_*!`.
///
/// What it adds to `include_bytes!` is a release build that weighs less. `frus build` finds every
/// font embedded this way, cuts each one down to the characters the application can show (its
/// languages, the punctuation and symbols the widgets draw, the text written in its sources) and
/// points this macro at the cut copy. Any other build, `cargo build` and `frus run` included,
/// embeds the file as it is. A font that must stay whole is named in the application's manifest,
/// under `[package.metadata.frus.fonts] keep`.
#[proc_macro]
pub fn include_font(input: TokenStream) -> TokenStream {
    match expand(input) {
        Ok(tokens) => tokens,
        Err((message, span)) => compile_error(&message, span),
    }
}

/// Reads the Fluent files of a folder at compile time and writes one function per message.
///
/// Applications call it as `frus_l10n::messages!` (or `frus::l10n::messages!`), which hands
/// this macro the path of the runtime crate; the documentation is there.
#[doc(hidden)]
#[proc_macro]
pub fn messages(input: TokenStream) -> TokenStream {
    messages::expand(input.into(), |span| beside_the_caller(span.unwrap())).into()
}

/// Derives `Routes` for an enum whose variants are an application's routes.
///
/// ```ignore
/// #[derive(frus::Routes)]
/// enum Route {
///     #[route("/")]
///     Home,
///     #[route("/task/:id")]
///     Task { id: u64 },
///     // `q` is not in the pattern: a query parameter, `/search?q=rust`.
///     #[route("/search")]
///     Search { q: Option<String> },
/// }
/// ```
///
/// A `:parameter` is the field of that name, parsed with `FromStr` and written with `Display`;
/// any other field is a query parameter and is an `Option`. A pattern is checked when the
/// application compiles: it starts with `/`, each of its parameters is a field, and no two
/// patterns answer the same locations.
///
/// The generated code names the runtime crate `::frus`, or `::frus_widgets` in a package that
/// depends on `frus-widgets`; `#[routes(crate = "path")]` on the enum names another.
#[proc_macro_derive(Routes, attributes(route, routes))]
pub fn derive_routes(input: TokenStream) -> TokenStream {
    routes::expand(input.into()).into()
}

/// Declares a plugin's calls and events once, as a trait, and writes its Rust from it.
///
/// ```ignore
/// use serde::{Deserialize, Serialize};
///
/// #[derive(Serialize, Deserialize)]
/// pub struct Battery {
///     pub level: f64,
/// }
///
/// /// The device's battery.
/// #[frus::plugin(windows = windows::handler, linux = linux::handler)]
/// pub trait BatteryApi {
///     /// The battery, now.
///     async fn battery() -> Battery;
///     /// Asks the system to save power.
///     async fn save_power(on: bool);
///     /// The battery each time it changes.
///     #[event]
///     fn battery_changes() -> Battery;
/// }
/// ```
///
/// - A call is an `async fn` without `self`; its name is the method's name on the wire, its
///   parameters are sent as a map keyed by their names, and it answers its return type (`()`
///   when none). An event is an `#[event] fn` without parameters, returning the type of its
///   values.
/// - Generated: `PLUGIN`, a `frus::plugin::Plugin` named after the package, given the Rust side
///   of each platform listed in the attribute (`windows`, `linux`, `macos`, `ios`, `android`,
///   `web`; each a `fn() -> Box<dyn Handler>`); for each call `pub fn battery() ->
///   Invoke<Battery>`, for each event `pub fn battery_changes() -> Events<Battery>`.
/// - The trait itself becomes the contract of a side written in Rust: `fn battery(&self,
///   answer: Answer<Battery>)`, `fn save_power(&self, on: bool, answer: Answer<()>)`,
///   `fn listen_battery_changes(&self, events: Emitter<Battery>)` and `fn
///   cancel_battery_changes(&self)` (which does nothing unless written), and
///   `into_handler(self)`, which dispatches calls and events to them by name.
/// - Types are `serde` types: numbers, `bool`, `String`, `Option`, `Vec`, maps keyed by
///   `String`, `serde_bytes::ByteBuf`, and the plugin's own structs and enums (their variants
///   may carry data, tagged as `serde` tags them; fields may be `flatten`ed). A type with
///   no shape on the other side (a tuple, `i128`, a reference, a `Result`) is a compile error
///   naming it.
///
/// - Names are free: a parameter may be called `answer` (the side's answer is then named
///   another way), and a raw identifier (`r#type`) is its plain name on the wire. The trait and
///   its functions take `///` comments only (and `#[event]`): a `#[cfg]` or `#[deprecated]`
///   would hold for the Rust side alone, so it is an error.
///
/// `frus plugins stubs` reads the same declaration and writes the Java (or Kotlin), Swift and
/// TypeScript sides' typed base, so no side can name a method the declaration does not have.
#[proc_macro_attribute]
pub fn plugin(attr: TokenStream, item: TokenStream) -> TokenStream {
    plugin::expand(attr.into(), item.into()).into()
}

/// Hides a string literal from a passive look at the shipped binary.
///
/// ```ignore
/// let endpoint = frus::obfuscated!("https://api.example.com/v1");
/// assert_eq!(endpoint, "https://api.example.com/v1");
/// ```
///
/// The bytes are encrypted when the application compiles and decrypted once, the first time the
/// value is used, so `strings`, `grep` or unzipping the package shows only random bytes where the
/// literal was. It evaluates to a `&'static str`: usable wherever a string slice is, but not in a
/// `const` or `static` (a value decoded at runtime is not a constant).
///
/// **This is obfuscation, not secrecy.** The application has to decrypt a string to use it, so
/// the key is in the binary. It defeats `strings`, `grep`, automated scanners and a casual look;
/// it does **not** hide a value from a debugger, from the device's memory, or from a proxy on the
/// connection. Keep real secrets (API keys, tokens) on a server, and pin the server's
/// certificate; never ship one in the application. See the hardening guide.
///
/// The key is a per-build one, split across the output so no single constant is the key. Setting
/// `FRUS_OBFUSCATION_SEED` pins it, for a reproducible build. The guide has the detail.
#[proc_macro]
pub fn obfuscated(input: TokenStream) -> TokenStream {
    obfuscate::obfuscated(input.into()).into()
}

/// A file of the application, compiled into it, as a `&'static [u8]` (milestone 968).
///
/// ```ignore
/// let logo = Image::memory(frus::embed_asset!("assets/logo.png")).width(96.0);
/// let mark = SvgPicture::memory(frus::embed_asset!("assets/mark.svg"));
/// let intro = VideoPlayerController::asset(frus::embed_asset!("assets/intro.mp4", obfuscate));
/// ```
///
/// The path is taken from the directory of the crate's `Cargo.toml`, as an asset is named
/// everywhere else (`include_bytes!` takes it from the file it is written in); a path that is
/// not a file is a compile error. Cargo builds again when the file changes.
///
/// With `obfuscate`, the file is written encrypted with [`obfuscated!`]'s per-build key and
/// decrypted the first time it is asked for, then kept for the rest of the run: a search of the
/// shipped binary for the file's bytes, a PNG header or a string inside an SVG finds nothing.
/// **This is obfuscation, not secrecy:** the key ships in the same binary, so anyone who runs the
/// program sees the file. `FRUS_OBFUSCATION_SEED` pins the key, for a reproducible build.
///
/// Every byte embedded is a byte of the binary, downloaded with the application, and an
/// obfuscated one is held twice while it runs (the cipher, and the decrypted copy). Embed icons,
/// logos and short clips; ship a long video beside the program, or fetch it.
#[proc_macro]
pub fn embed_asset(input: TokenStream) -> TokenStream {
    embed::embed_asset(input.into()).into()
}

/// Routes every string literal in a module, function or `impl` through [`obfuscated!`], so a
/// whole file is hardened at once instead of one literal at a time.
///
/// ```ignore
/// #[frus::obfuscate_strings]
/// mod endpoints {
///     pub fn base() -> &'static str { "https://api.example.com" }
///     // Kept visible on purpose — a format string, say, or a value that must stay a constant:
///     pub fn scheme() -> &'static str { frus::plain!("https") }
/// }
/// ```
///
/// It works on the parsed syntax tree, so each literal is judged by where it actually sits, and
/// it rewrites one only in an **expression** position. It leaves alone the places a runtime value
/// cannot go or a literal is not really text: a literal in a **pattern** (`match`, `if let`), a
/// `const`/`static` initializer, a `const` block or `const fn` body or a const generic, a type's
/// `'static`, attribute contents (`#[doc = "…"]`), and the body of any nested macro (`println!`,
/// `format!`, `vec!`, your own — and `frus::plain!`, the blessed opt-out). It cannot see a literal
/// another macro produces. Wrap any literal it skips, and that you still want hidden, with
/// [`obfuscated!`] in an ordinary expression. See the hardening guide for exactly what it does and
/// does not protect.
///
/// The same honest limit as [`obfuscated!`] holds: this is passive-inspection hardening, not
/// secrecy.
#[proc_macro_attribute]
pub fn obfuscate_strings(attr: TokenStream, item: TokenStream) -> TokenStream {
    obfuscate::obfuscate_strings(attr.into(), item.into()).into()
}

/// **The build's defines, typed** (milestone 964): each field of the struct is read from the
/// value given with `frus run --define KEY=VALUE` (or `frus build`, a flavor's `defines`, or
/// `--define-from-file`), its key the field's name in capitals.
///
/// ```ignore
/// #[frus::env]
/// pub struct Env {
///     pub api_url: &'static str,   // API_URL, required
///     pub retries: u16,            // RETRIES, a whole number
///     #[default("false")]
///     pub debug: bool,             // DEBUG, false when not given
///     #[key("SENTRY")]
///     pub sentry_dsn: Option<&'static str>, // SENTRY, None when not given
/// }
///
/// let url = Env::get().api_url;
/// const RETRIES: u16 = Env::RETRIES;
/// ```
///
/// - A field reads `&'static str`, `String`, `bool` (`true`, `false`, `1`, `0`), an integer
///   (`u8` to `u64`, `i8` to `i64`, `usize`, `isize`), `f32` or `f64`, or an `Option` of one.
/// - A key that is not given and has no `#[default("…")]`, or a value that does not read as the
///   field's type, is a **compile error** naming the key. An `Option` is `None` when not given.
/// - `#[key("…")]` names the key: letters, digits and `_`, not starting with a digit, small
///   letters allowed (`#[key("apiUrl")]`, milestone 1012).
/// - `Env::get()` is the whole struct, made once. Every field but a `String` or a float is also
///   an associated constant named by its key (`Env::API_URL`), usable in a `const`, when the
///   key is in capitals.
/// - The values are constants of the build: a build given another value compiles again by
///   itself. `#[frus::env(prefix = "…")]` reads `<prefix><KEY>` in place of
///   `FRUS_DEFINE_<KEY>`, for another variable of the build.
/// - A build cargo starts on its own, without frus (an editor's test button, rust-analyzer, a
///   plain `cargo test`), reads the project's plain `.env`, and `.env.<flavor>` when
///   `FRUS_FLAVOR` is set, with the rules frus reads them with; cargo builds again when one
///   changes (milestone 1013). The encrypted files and a flavor's `defines` are frus's to read.
/// - `#[frus::env(flavor = "prod")]` reads the values of that flavor whatever the build is, as
///   the crate of `frus env build --all-flavors` does (milestone 1013): frus gives them when
///   that crate is in the project, and a build without frus reads `.env` and `.env.prod`.
/// - `#[obfuscate]` on a text field (`&'static str`, `String`, or an `Option` of one), or
///   `#[frus::env(obfuscate)]` for every text field, stores the value encrypted and decrypts it
///   on first access (milestone 967), so `strings` or `grep` on the binary does not find it.
///   Such a field is not an associated constant. **This is obfuscation, not secrecy:** the key
///   ships in the same binary, so a real secret belongs on a server. `FRUS_OBFUSCATION_SEED`
///   makes the encryption reproducible, as for [`obfuscated!`].
#[proc_macro_attribute]
pub fn env(attr: TokenStream, item: TokenStream) -> TokenStream {
    env::env(attr.into(), item.into()).into()
}

fn expand(input: TokenStream) -> Result<TokenStream, (String, Span)> {
    let (written, span) = single_literal(input)?;
    let relative = unquote(&written).ok_or_else(|| {
        (
            "include_font! takes a path, as a string literal: include_font!(\"../fonts/Inter.ttf\")"
                .to_string(),
            span,
        )
    })?;
    let original = beside_the_caller(span).join(&relative);
    let chosen = std::env::var_os(SUBSET_DIR)
        .and_then(|dir| {
            let canonical = std::fs::canonicalize(&original).ok()?;
            let cut = Path::new(&dir).join(subset_name(&canonical));
            cut.is_file().then_some(cut)
        })
        .unwrap_or(original);
    Ok(embed(&chosen.to_string_lossy()))
}

/// The one string literal the macro was given, through any invisible groups a `macro_rules!`
/// forwarding it wraps it in.
fn single_literal(input: TokenStream) -> Result<(String, Span), (String, Span)> {
    let mut tokens = input.into_iter().collect::<Vec<_>>();
    loop {
        match tokens.as_slice() {
            [TokenTree::Group(group)] if group.delimiter() == Delimiter::None => {
                tokens = group.stream().into_iter().collect();
            }
            [TokenTree::Literal(literal)] => return Ok((literal.to_string(), literal.span())),
            [first, ..] => {
                return Err((
                    "include_font! takes one string literal, the font file's path".into(),
                    first.span(),
                ))
            }
            [] => {
                return Err((
                    "include_font! needs the font file's path".into(),
                    Span::call_site(),
                ))
            }
        }
    }
}

/// The text of a string literal as written in the source: `"…"` with its escapes, or a raw
/// `r"…"` / `r#"…"#`. None for anything else.
fn unquote(written: &str) -> Option<String> {
    if let Some(raw) = written.strip_prefix('r') {
        let hashes = raw.len() - raw.trim_start_matches('#').len();
        let fence = "#".repeat(hashes);
        return raw
            .strip_prefix(&fence)?
            .strip_prefix('"')?
            .strip_suffix(&fence)?
            .strip_suffix('"')
            .map(str::to_string);
    }
    let inner = written.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            '\\' => out.push('\\'),
            '"' => out.push('"'),
            '\'' => out.push('\''),
            'n' => out.push('\n'),
            't' => out.push('\t'),
            '0' => out.push('\0'),
            _ => return None,
        }
    }
    Some(out)
}

/// The directory of the file the macro is written in, which `include_bytes!` resolves against
/// too; the package's directory when the compiler cannot say.
fn beside_the_caller(span: Span) -> PathBuf {
    let here = std::env::current_dir().unwrap_or_default();
    match span.local_file() {
        Some(file) => here
            .join(file)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or(here),
        None => std::env::var_os("CARGO_MANIFEST_DIR")
            .map(PathBuf::from)
            .unwrap_or(here),
    }
}

/// `{ let _ = ::core::option_env!("FRUS_FONT_SUBSET_DIR"); ::core::include_bytes!("<path>") }`.
///
/// The `option_env!` is what makes the compiler record that the crate depends on the variable,
/// so a build that sets it, or stops setting it, compiles the crate again instead of reusing
/// the bytes of the other kind of build.
fn embed(path: &str) -> TokenStream {
    let span = Span::call_site();
    let path_of = |parts: &[&str]| -> Vec<TokenTree> {
        let mut out = Vec::new();
        for part in parts {
            out.push(Punct::new(':', Spacing::Joint).into());
            out.push(Punct::new(':', Spacing::Alone).into());
            out.push(Ident::new(part, span).into());
        }
        out
    };
    let call = |name: &str, argument: Literal| -> Vec<TokenTree> {
        let mut out = path_of(&["core", name]);
        out.push(Punct::new('!', Spacing::Alone).into());
        out.push(
            Group::new(
                Delimiter::Parenthesis,
                TokenStream::from(TokenTree::Literal(argument)),
            )
            .into(),
        );
        out
    };
    let mut body: Vec<TokenTree> = vec![
        Ident::new("let", span).into(),
        Ident::new("_", span).into(),
        Punct::new('=', Spacing::Alone).into(),
    ];
    body.extend(call("option_env", Literal::string(SUBSET_DIR)));
    body.push(Punct::new(';', Spacing::Alone).into());
    body.extend(call("include_bytes", Literal::string(path)));
    TokenStream::from(TokenTree::Group(Group::new(
        Delimiter::Brace,
        body.into_iter().collect(),
    )))
}

fn compile_error(message: &str, span: Span) -> TokenStream {
    let mut tokens = vec![
        TokenTree::from(Punct::new(':', Spacing::Joint)),
        Punct::new(':', Spacing::Alone).into(),
        Ident::new("core", span).into(),
        Punct::new(':', Spacing::Joint).into(),
        Punct::new(':', Spacing::Alone).into(),
        Ident::new("compile_error", span).into(),
        Punct::new('!', Spacing::Alone).into(),
    ];
    let mut literal = Literal::string(message);
    literal.set_span(span);
    let mut group = Group::new(
        Delimiter::Parenthesis,
        TokenStream::from(TokenTree::Literal(literal)),
    );
    group.set_span(span);
    tokens.push(group.into());
    tokens.into_iter().collect()
}

/// The file name the cut copy of the font at `canonical` has in the subset directory: a hash of
/// the whole path, so two fonts of one name in two packages do not meet, and the file's own name
/// after it, for whoever looks in the directory.
///
/// `frus-cli` computes the same name: the two must agree (both are tested on the same input).
fn subset_name(canonical: &Path) -> String {
    let path = canonical.to_string_lossy();
    // FNV-1a, 64 bits: stable across Rust versions and platforms, unlike `DefaultHasher`.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let name = canonical
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{hash:016x}-{name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_literal_is_read_with_its_escapes_and_raw_forms() {
        assert_eq!(unquote(r#""../a.ttf""#).as_deref(), Some("../a.ttf"));
        assert_eq!(
            unquote(r#""C:\\fonts\\a.ttf""#).as_deref(),
            Some(r"C:\fonts\a.ttf")
        );
        assert_eq!(unquote(r#"r"C:\fonts""#).as_deref(), Some(r"C:\fonts"));
        assert_eq!(unquote(r###"r#"a"b"#"###).as_deref(), Some(r#"a"b"#));
        assert_eq!(unquote("42"), None);
        assert_eq!(unquote(r#""\x41""#), None);
    }

    /// The same input and answer as `frus-cli`'s test of its copy: if one changes alone, a
    /// release build quietly embeds the whole font again.
    #[test]
    fn the_subset_name_is_the_one_the_cli_writes() {
        assert_eq!(
            subset_name(Path::new("/fonts/Inter-Regular.ttf")),
            "c2186180b0c7d968-Inter-Regular.ttf"
        );
    }
}
