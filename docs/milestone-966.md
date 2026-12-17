# Milestone 966 — `frus env init` and `frus env check`

Audit items T-103 and T-104 of the typed environment configuration. J964 made a missing key a
compile error and J965 read the project's `.env` files; what was left was knowing the keys
without reading the structs, keeping the files out of the repository, and finding a missing
production key before a release build, not during it.

## Objective

- `frus env init`: `.env.example` with every key and no value; `.gitignore` keeps `.env` and
  `.env.<flavor>` out and `.env.example` in. `frus create` writes the same `.gitignore`.
- `frus env check`: for every flavor, the required keys no source gives and the values the build
  would refuse, failing when there is one, so it can be a CI step.

## What was done

- **The structs are read from the sources** (`crates/frus-cli/src/env.rs`), not compiled: the
  command must answer on a machine that has not built the application, and in a second.
  `src/**/*.rs` is scanned for `#[frus::env]` or `#[env]`; comments are blanked first (a `//`
  inside a string, a URL default, stays), raw strings are blanked whole (an attribute written in
  one is not code), and a character literal such as `'"'` does not open a string. Each field
  gives its key (`#[key("…")]`, or the name in capitals, `r#` dropped), its type, whether it is
  an `Option` (`Option<T>` or a path to it) and whether it has a `#[default]`. A struct with a
  `prefix` of its own reads other variables than the defines and is left out.
- **Values are judged by the macro's rules**: `true`, `false`, `1`, `0` for a `bool`; an
  optional `-` then digits, within the type's range, for an integer (no `+`, as the macro); the
  macro's float grammar (no `inf`). A `&'static str` or a `String` takes anything.
- **`init`.** `.env.example` groups the keys by struct with the file it is in, each with its
  type in a comment. A key with a default or an `Option` is commented out (`# DEBUG=`): the file
  copied as it is to `.env` then gives no empty value the build would refuse for a number or a
  boolean, which a test checks by reading the example back as a `.env`. `.gitignore` gets the
  lines it lacks, under a comment; run again, it is left alone and the example rewritten.
- **`check`** builds each flavor's defines with `Variant::apply`, the code the build runs, so the
  sources and their order cannot drift apart: the flavor's `defines`, `.env`, `.env.<flavor>`,
  then `--define-from-file` and `--define` from the command line (what CI holds in its
  secrets). Without `--flavor`, every declared flavor; with none declared, the plain build.
  `--release`, `--build-name` and the like are refused: they change nothing it checks.
- **Template.** `crates/frus-cli/template/.gitignore` has the three lines; `create`'s test
  checks that a new application's `.gitignore` lacks none of them.
- **Usage.** `frus help env`, a line in `frus help`, the CLI README's table, and a section of
  the build-variants guide.

## Tests

`env.rs`: `structs_are_read_as_the_macro_reads_them` (commented, block-commented, raw-string
and prefixed structs skipped; keys, `Option` paths, defaults, `r#`, nested generics),
`values_are_judged_as_the_macro_judges_them`, `init_writes_the_keys_and_keeps_the_values_out_of_git`,
`check_names_each_flavor_s_missing_and_unreadable_keys` (an alias file, the flavor table, the
command line, the plain build). `main.rs`: the parsing of `frus env`. `create.rs`: the
template's `.gitignore`.

End to end, on a scratch application with two flavors: `init` wrote the example and the
`.gitignore`; `check` passed dev, failed prod on a missing `RETRIES` (exit 1), failed it on
`--define RETRIES=70000` (not a `u16`), and passed with `--define RETRIES=7`.

## Left

T-102 (obfuscated values), T-105 (embedded obfuscated assets).
