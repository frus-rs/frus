# Milestone 1075: Rust 1.92 as the floor

## Objective

`rfd` 0.18, the system's file dialogs, asks for Rust 1.92. It brings corrections to the dialogs of
Linux and macOS. `tray-icon` has asked for 1.92 since 0.27, which the check of the floor did not see: it
builds the workspace on Linux, where nothing turns the `tray` feature on.

## Decision

- **The floor moves to 1.92**, as milestone 507 wants it: in the manifest and in the CI job together.
  Rust 1.92 is a year old. The examples and the template of `frus create` follow.
- The README files and CONTRIBUTING still said 1.88.
- `pollster` goes to 1.0, which `rfd` asks for, so that it is built once.
- `tray-icon` 0.29 is asked for on every desktop: it is named twice, the second time for Linux.
