# Milestone 967 — Obfuscated build values

Audit item T-102 of the typed environment configuration. A `#[frus::env]` field is a constant
of the build: its value, an API address or a maps key, sits in plain bytes in the shipped
binary, where `strings`, `grep` or unzipping the package shows it.

## Objective

A text field marked `#[obfuscate]`, or every text field under `#[frus::env(obfuscate)]`, is
stored encrypted and decrypted on first access, so a passive look at the release binary does not
find it. The docs say plainly that this is obfuscation, not secrecy.

## What was done

- **The macro reads the value itself.** Through `option_env!`, the generated code would hold the
  plain text and the compiler would write it out. For an obfuscated field the macro reads
  `FRUS_DEFINE_<KEY>` with `std::env::var` while the crate compiles and emits
  `obfuscate::reveal_block` (milestone 876): the bytes XORed with a splitmix64 keystream, the key
  split in four parts, a `black_box` against constant folding, a `OnceLock` so it decrypts once.
  The field's `const` check is unchanged and still names the variable with `option_env!`: cargo
  builds again when the value changes, a missing key still stops the build, and the check, being
  evaluated at compile time, leaves no bytes in the binary (the artifact check below proves it).
- **Per-build key**, from `obfuscated!`: fresh each build; `FRUS_OBFUSCATION_SEED` pins it for a
  reproducible build.
- **Only text.** `#[obfuscate]` on a number or a boolean is a compile error saying why: `strings`
  finds text, not the bytes of a number. The struct's `obfuscate` covers its text fields and
  leaves the numbers as they were, constants included.
- **No constant.** An obfuscated field has no associated constant (`Env::API_URL`): a constant is
  written out wherever it is used. It is read from `Env::get()`. A default is obfuscated with
  the value; an `Option` with no value given is a plain `None`.
- **Args.** `#[frus::env(prefix = "…", obfuscate)]`, `obfuscate = true|false`.

## Tests

- `env.rs`: `obfuscated_fields_carry_no_plain_text`, on the expansion: the default's text is
  absent, the obfuscated field has no constant and a number keeps its own, the helper attribute
  is taken off, `obfuscate = false` changes nothing, a number marked and `#[obfuscate(yes)]` are
  errors.
- `tests/env.rs`: `obfuscated_values_read_back_as_given`: cargo's own `CARGO_PKG_*` read through
  the struct's `obfuscate` (a `&'static str`, a `String`, an `Option`) equal `env!`'s, a number
  is still a constant, and a marked default decrypts to itself.
- `scripts/strings-hardening-check.sh`: two more probes, a `#[frus::env]` struct whose
  `&'static str` and `String` fields are given the sentinel URL as `FRUS_DEFINE_URL`, plain and
  `#[obfuscate]`d, built in release (fat LTO). The sentinel and its chunks are present in the
  plain desktop executable and `.wasm` and absent from the obfuscated ones (PASS, run on Windows:
  executable 100 864 → 107 008 bytes, `.wasm` 16 158 → 18 128).

## Left

T-105 (embedded obfuscated assets). The hardening check is not in CI (it builds four release
programs); run it after changing obfuscation.
