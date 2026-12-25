# Milestone 1005: `frus env build`, a crate of every `.env` key

`#[frus::env]` (J964) reads the keys an application declares in a struct. An application whose
keys live in its `.env` files had to write that struct by hand and keep it in step with the
files. This milestone writes it: a crate of the application's own that reads every key of the
files, typed and obfuscated.

## Objective

- `frus env build` writes `packages/env` (or the name `--output-dir` gives) and adds it to the
  application's `[dependencies]`.
- The code reads a value by field (`env::get().api_url`) or by key
  (`env::value(env::Key::ApiUrl)`), lists the keys (`env::Key::ALL`), and knows its flavor
  (`env::FLAVOR`).
- A key some flavor does not give is visible in the type.
- `frus env init` writes examples in `.env.example`.

## The crate

- **Which keys.** Each declared flavor's build is resolved as a build would resolve it
  (`Variant::apply` with no flag: its `defines`, `.env`, its file, encrypted or not), or the
  build without a flavor when none is declared. The keys are their union, in the order they
  first come.
- **Which type.** A key every build gives is a `&'static str`. One some build lacks is an
  `Option<&'static str>`, its doc naming the builds without it. Every value stays text: a
  `.env` file does not say a value is a number, and `#[frus::env]` already reads typed fields
  for an application that wants them.
- **Names.** A field is the key's words in small letters, split at `_` and where small letters
  turn to capitals: `API_URL`, `apiUrl` and `ApiURL` are all `api_url`. A keyword gets
  `_value`, a leading digit `key_`. `Key`'s variants are the words with capitals (`ApiUrl`).
  Two keys with one name, or that differ only in capitals, are an error: Windows reads the
  variables of a build without regard to capitals, so the second would read the first's
  value.
- **No value in it.** The struct is `#[frus::env(obfuscate)]` with a `#[key("…")]` on every
  field, so the values come from the same `FRUS_DEFINE_*` variables as every define, and are
  stored encrypted in the binary. The crate can be committed and need not be written again
  when a value changes, unlike a generated file holding the values.
- **Its manifest.** Version 1.0.0, `publish = false`, and the application's `frus` dependency
  as written (a version, a path made relative to the crate, a git repository, `workspace =
  true`), with `default-features = false` so it adds nothing to the build. A
  `[package.metadata.frus.env]` table marks it as written by the command: `frus env build`
  writes again only such a crate, and `Project::find` and the application search pass it by,
  so `frus run` from inside it runs the application.
- **The macro.** `#[key("…")]` took capitals only. A key written out may now hold small
  letters (`[A-Za-z_][A-Za-z0-9_]*`); such a field has no associated constant, since a
  constant is named by its key, and is read in `get()` alone. A field's own name still makes a
  key in capitals.

## Around it

- **`frus env check`** reads the crate's struct with the application's, and adds a note, which
  does not fail, when the builds give a key the crate does not read yet.
- **`frus env init`** lists after the structs' keys those only the `.env` files hold, with the
  files that give them, and a comment showing how a line reads (J1003). A project with no key
  gets `API_URL=https://api.example.com`, `API_KEY=` and `DEBUG=false` to replace. A file that
  does not read is named, not fatal.
- `frus env build` says when a `.env.<name>` file belongs to no declared flavor, which no build
  reads, and completes `.gitignore`.

## Alternatives weighed

- **Every flavor's values in one binary**, picked at run time. One build would carry the
  production and development keys together, and frus already builds one flavor at a time,
  with the flavor's values only.
- **Generating into `src/`.** A generated file among the application's own is edited by
  mistake and reviewed by habit; a crate of its own is plainly the command's, and its name is a
  short path (`env::`).
- **A build script reading the files.** It would run on every build, and the CLI already
  resolves the files once for all platforms.

## Tests

`env_package`: names, optional keys and conflicts, the generated text read back as the macro
reads it, the `frus` dependency in its forms, the dependency added once (CRLF kept), crate
names. `env::tests::build_writes_a_crate_of_every_key`: a project with two flavors and the
crate written, the project found from inside it, the check's note, a folder of the user's own
refused. `env::tests::init_gives_examples_and_the_files_keys`. In frus-macros,
`a_written_key_may_hold_small_letters`. End to end: an application with a flavor whose file is
encrypted, `frus env build`, then built and run with the dev flavor's values: each field holds
its value, the missing key is `None`, and the binary does not contain the values.
