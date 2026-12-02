# Milestone 869 — What `frus create` makes starts at 1.0.0

## Objective

An application, a package or a plugin made by `frus create` started at `version = "0.1.0"`.
The project's rule is that a newly created frus project starts at `1.0.0`: the version an
application ships under, and the first version a package or plugin is published with.

## Change

- `crates/frus-cli/template/Cargo.toml.liquid`, `template-package/Cargo.toml.liquid` and
  `template-plugin/Cargo.toml.liquid` write `version = "1.0.0"`.
- The application template's README (release commands and the files a release attaches)
  and its release workflow's comment say `v1.0.0`; the CLI README's illustration shows
  `my_app v1.0.0`.

Nothing else reads the template's version: Android's `versionName` comes from the manifest
(`1.0.0`) and its `versionCode` is derived from it as before (`1.0.0` gives `1 << 24 | 1 << 16`).

## Alternatives weighed

- **Keep `0.1.0`**, cargo's own default. Rejected: the project's choice is that what frus
  makes is a first release, not a pre-release.
- **Ask for the version in `frus create`.** One more question for every project; the
  version is one line of `Cargo.toml` to change.

## Tests

`cargo test -p frus-cli`: the template tests render all three templates.
