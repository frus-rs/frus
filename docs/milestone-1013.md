# Milestone 1013: `.env` values in every build, and every flavor in one binary

J1012's crate, `packages/env`, compiled only in the builds frus started. An editor's test button
runs `cargo test` on its own, and the crate failed on its first key:

```text
error[E0080]: evaluation panicked: frus::env: `API_URL` is not given. …
```

though `.env` gave it. Comparing the crate with what the other tools of the kind generate also
showed what it lacked: a flavor enum, every flavor's values in one binary for the applications
that pick one as they run, a warning for each key a flavor lacks, a choice of files, an offer
to encrypt at the end, a test.

## Objective

- `#[frus::env]` compiles in a build cargo starts on its own, with the values of the plain
  `.env` files.
- `frus test` builds the tests with the values `frus run` gives.
- `frus env build --all-flavors`: every flavor's values in the binary, picked as the
  application runs; the default stays one flavor per binary.
- The crate's other gaps: `env::Flavor`, readable field docs, `tests/keys.rs`, per-key
  warnings, `--env-file`, the offer to encrypt.

## Values without frus

- **Who reads the files.** The macro, at expansion. frus sets `FRUS_DEFINES=1` in every build
  it starts; without it, the macro reads `.env`, then `.env.<flavor>` (any spelling of the
  flavor's group) when `FRUS_FLAVOR` is set, from the application's folder: the crate's own,
  or two folders up for the crate `frus env build` wrote (its manifest marked). A variable
  that is set still wins over the file.
- **One reader.** The rules (quotes, `#` comments, `$NAME`, `export`) are J1010's. Their code
  moved to `dotenv.rs`, kept byte for byte in `frus-cli` and `frus-macros`; a test of
  `frus-cli` compares the two, so a file never reads one way in a build and another in the
  editor. A shared crate was weighed: a proc-macro crate cannot be a library for the CLI, and a
  third published crate for 200 lines costs more than a guarded copy.
- **Builds again.** The generated code holds `option_env!("FRUS_DEFINES")`,
  `option_env!("FRUS_FLAVOR")` and an `include_bytes!` of each file read, in `const _` items
  that leave nothing in the binary, so cargo builds again when frus starts building, when the
  flavor changes, or when a file changes.
- **What it does not read.** The encrypted files (no password can be typed into a macro) and a
  flavor's `defines` in `Cargo.toml`. A key only they give stops the build with a message
  that says cargo built without frus, names the files read, and says what to do.

## `frus test`

It ran `cargo test` with no value at all. It now prepares the build as `frus run` does
(`variant::prepare`, shared by run, build and test): the flavor's `defines`, `.env`,
`.env.<flavor>` or its encrypted copy, the flags. It takes `--flavor`, `--define` and
`--define-from-file`, and adds `--package` for the application and each generated crate, whose
tests `cargo test` alone would skip.

## Every flavor in one binary

- **Opt-in.** By default a binary holds its own flavor's values: the production build carries
  no development key. `--all-flavors` is for the applications that pick a flavor as they run.
  The manifest records the choice (`flavors = "all"` under the marker), so writing the crate
  again keeps it; `--one-flavor` goes back.
- **Where the values come from.** Each flavor is a `#[frus::env(obfuscate, flavor = "…")]`
  struct in a private module, read from `FRUS_FLAVOR_<len>_<name>_DEFINE_<KEY>`; the name's
  length keeps `a` with `B_C` and `a_B` with `C` apart. frus sets them, and
  `FRUS_FLAVOR_<len>_<name>_DEFINES`, only when a crate of every flavor is in the project, so
  an ordinary build never asks for another flavor's password. The flavor built gets the
  build's values, the command line's included; the others their own sources.
- **The API.** `Env` is a plain struct of the same fields; `Flavor::env()` builds it once per
  flavor from that flavor's struct. `get()` reads the flavor built. Built without one, it
  panics with a message saying so: handing another flavor's values to a build of unknown
  flavor could put development keys in production.
- **Checks.** `frus env check` reads a flavor's struct against that flavor only, and
  `frus env init` writes each key once.

## The rest

- `env::Flavor` (`ALL`, `name`, `from_name`) and `env::flavor()` in both modes; `env::FLAVOR`
  stays, the name of the flavor built.
- Each field's doc is a sentence: "The value of `API_URL`; `None` in the build of prod, which
  does not give it."
- `tests/keys.rs`: every key and flavor reads back by name; in a crate of every flavor, every
  flavor's values are read.
- One line per key a flavor lacks, and one saying what the binary holds.
- `--env-file .env.dev,.env.prod` (or the flag again) writes the crate for those flavors;
  `.env.development` and `.env.dev.encrypted` name `dev` too, `.env` only an application with
  no flavor.
- At a terminal (input and error output both), the build offers to encrypt the `.env` files
  with `frus env encrypt`'s code; `--no-encrypt` does not ask. The plain files stay, as with
  `frus env encrypt`.

## Verified

- In a project made by `frus create` with flavors `dev` and `prod`, `.env.prod` encrypted: the
  editor's command (`cargo test --package envapp --test counter_test -- env_test --exact`)
  passes; `frus test` passes with the crate's tests; `frus test --flavor dev` and
  `--flavor prod` give each flavor's values, prod's from the encrypted file.
- With `--all-flavors`: `Flavor::Dev.env()` and `Flavor::Prod.env()` give each flavor's values
  in the same test binary; `frus run --flavor prod` logs prod's; no value, development's
  included, is found in the binary with `grep`; `get()` without a flavor stops with its
  message; plain `cargo test -p env` compiles and passes.
- Clippy 1.101 is clean on the generated crate in both modes.
