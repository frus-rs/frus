# Milestone 965 — The project's `.env` files

Audit item T-101, the second of the typed environment configuration. Milestone 790 read a
`.env` file only when `--define-from-file` named it, so every flavor's command line carried the
file's path, and a build run without it silently took the flavor table's values.

## Objective

`frus run --flavor dev` and `frus build … --flavor dev` read the project's `.env`, then
`.env.dev`, with no flag. The usual two flavors take either spelling of the file. The build
says which files it read. What the command line gives still wins.

## What was done

- **Where and which.** The files sit beside `Cargo.toml` (`Project::root`), not in the current
  directory, so `frus run` from a sub-folder reads the same ones. `.env` is read for every
  build, flavored or not; `.env.<flavor>` only for that flavor.
- **Aliases.** `dev` also finds `.env.development`, `prod` also `.env.production`, and the
  other way round. When both spellings exist the build stops (`the flavor `dev` has two files,
  .env.dev and .env.development: keep one`) instead of picking one.
- **Order.** A key given twice takes the later of: the flavor's `defines` in `Cargo.toml`,
  `.env`, `.env.<flavor>`, a `--define-from-file` file, a `--define`. The project's files are
  the defaults a developer keeps; what is typed or named on the line is meant for this build.
- **Said.** `Defines read from .env, .env.dev.` before the build, from `frus run` and
  `frus build` alike (`variant::say_env_files`).
- **Errors name the file.** `read_define_file` takes the flag the file came from, so a broken
  `.env` is reported as `…/.env: a define's key is letters, digits and `_`…`, not as a
  `--define-from-file` the developer never typed.
- **`#[frus::env]`'s message** for a missing key now points at `.env` first.

## Tests

`variant.rs`:

- `the_project_s_env_files_sit_between_the_flavor_and_the_line`: every rung of the order, the
  shared file alone without a flavor, and another flavor not reading dev's file.
- `a_flavor_s_file_has_its_long_or_short_name`: `.env.development` for `dev`, `.env.prod` for
  `production`, nothing for `staging`, and the error when both spellings exist.
- `a_broken_env_file_is_named`.

`frus-macros`' trybuild expectation for a missing key was regenerated for the new message.

## Left

T-102 (obfuscated values), T-103 (`.gitignore` and `.env.example`), T-104 (completeness check),
T-105 (embedded obfuscated assets).
