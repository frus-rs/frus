# Milestone 964 — The build's defines, typed

Audit item T-100, the first of the typed environment configuration. Milestone 790 gave the
values (`--define`, `--define-from-file`, a flavor's `defines`) and `frus::define!`, which reads
one key as a string. An application with ten keys wrote ten `define!` calls and parsed each by
hand, and a key forgotten on a release machine was found when the program ran.

## Objective

`#[frus::env]` on a struct: each field read from the key of its name in capitals (or
`#[key("…")]`), typed, with a `#[default("…")]` or as an `Option`. A key that is missing, or a
value that is not of the field's type, is a compile error that names the key. Access as
`Env::get().api_url`, or as a constant, `Env::API_URL`.

## Design

- **Read with `option_env!`.** The generated code reads `FRUS_DEFINE_<KEY>` with
  `option_env!` in the application's crate, as `define!` does, so cargo builds again when a
  value changes. A procedural macro reading the variable itself would not be followed.
- **Checked in a `const` item.** For each field, `const _: () = …` panics when the key is
  missing or does not parse. A `const` item is evaluated whether or not anything uses it, and
  its panic is a compile error pointing at the field with the message the macro wrote for it
  (`frus::env: \`RETRIES\` is not given. Give it with a line \`RETRIES=…\` in the
  project's \`.env\` …`).
- **One parser for the check and the value.** `boolean`, `integer` and `float` are `const fn`s
  in a hidden module beside the struct, used by the checks and the constants alike, so a value
  that compiles is one that reads. A float is checked for a form Rust's own parsing takes
  (digits, a point, an exponent), then parsed with it at run time; the check accepts only what
  that parse takes, so it cannot fail.
- **Constants where a type can be one**: `&'static str`, `bool`, the integers and an `Option` of
  them become associated constants named by the key. A `String` and a float are made in
  `get()`, which builds the struct once.
- **Self-contained.** The expansion names only `core` and `std`, so it needs neither `frus`
  nor `frus-shell` at run time, and its tests run in `frus-macros` alone.
- **A default is checked where it is written**, by the macro, with the same rules: a default
  that does not read is an error on its literal.
- `prefix = "…"` reads `<prefix><KEY>`: any variable of the build, which is also how the tests
  read real values (`CARGO_PKG_*`, which cargo sets for every crate), since a test cannot give
  its own build a `--define`.

## Left out

- Loading `.env.<flavor>` by itself (T-101), obfuscated fields (T-102), the `.env.example` file
  (T-103), the completeness check (T-104) and embedded assets (T-105) follow.
- No `u128`/`i128` and no `char`: rare in a configuration, and a `String` reads them.
- A field of another type (an address, a list) is refused with the advice to read a `String` and
  parse it: a parse the macro cannot run at compile time could not keep its promise that a build
  which compiles has values that read.

## Tests

`frus-macros` `tests/env.rs`: a struct read from cargo's own variables (`name`, the version's
parts, the description as an `Option`), with the constants equal to the fields; a struct of
keys nobody gives, every field its default or `None`, `get()` made once; and four compile
errors in `tests/env_ui`, word for word: a missing key, a value that is not a number, a default
that is not one, and a type the macro does not read. Unit tests of the default check and the
float form, each form also parsed by Rust to show the check is a subset.
