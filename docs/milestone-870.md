# Milestone 870 — The `windows` crates at 0.101, the tray at 0.27

## Objective

Three dependency updates came in one crate at a time: `tray-icon` 0.26.1 to 0.27.0,
`windows-collections` 0.3.2 to 0.100 and `windows-future` 0.3.2 to 0.100 (#537, #538, #539).
None compiled on Windows. The `windows` crates are one family released together: a
`windows-future` 0.100 operation is built on `windows-core` 0.100, and its result type has to
be a `RuntimeType` of that version, which a `windows` 0.62 storage item is not. The family
moves as one, and the tray with it.

## Versions

- `windows`, `windows-core`, `windows-future`, `windows-collections`: **0.101** (the newest,
  past the 0.100 the separate updates asked for).
- `tray-icon`: **0.27.0**, which brings `muda` 0.22.
- `windows-sys`: **stays at 0.61**. Two dozen crates in the tree use 0.61 (`tokio`, `mio`,
  `rustix`, `winit`'s neighbours, `rfd`, `muda`), and `tray-icon` 0.27 itself accepts only
  `>=0.60, <=0.61`. The raw bindings carry no types that cross into the `windows` crate here
  (a handle is converted where it does), so moving frus alone to 0.101 would add a second copy
  of the largest bindings crate and buy nothing.

## What changed in the code

- **The menu's handler is shared.** `muda` 0.22 takes `MenuEvent::set_event_handler` an
  `Arc` of the closure, where the tray's own handler is still taken by value; `tray.rs` wraps
  it.
- **The web view keeps the version its library is built on.** `webview2-com` 0.39, the newest,
  is built on `windows` 0.62: its interfaces take and return 0.62's `HWND`, `BOOL`, `PWSTR`,
  `IStream`. `webview2.rs` now names that version through a renamed dependency
  (`windows-webview2 = { package = "windows", version = "0.62" }`, optional, behind the
  `webview2` feature), named `windows_webview2` in that module. Not an alias shadowing
  `windows`: a name that means two crates depending on import order is a trap. 0.62 is in the
  tree anyway, through `wgpu-hal`, `gpu-allocator` and the accessibility
  bridge, so this costs no new crate. When `webview2-com` moves, the alias goes.
- **The share window's file list is marshaled.** 0.101 builds an `IIterable` from a `Vec` only
  when its values are `Send + Sync`, and a WinRT interface such as `IStorageItem` is not known
  to be usable from every thread. The share window reads the list from its own thread, so
  `share.rs` now uses `IIterable::from_marshaled`, which keeps each item through an agile
  reference that Windows marshals to the reading thread (the old conversion stored the raw
  pointers and trusted them).
- The rest (`winrt`, the connectivity, the taskbar, the video callback) compiles unchanged
  once the four crates agree.

## For plugin authors

`frus::platform::windows` re-exports `windows`, `windows_core` and `windows_future` (J863), so
their versions are part of frus's API: a plugin built against 0.62 types and calling `winrt`
or the `HWND` it is given will not compile against this frus. Use the re-exports, or depend on
0.101. The plugin guide now names the version. The plugin template's Windows side calls
`GetSystemPowerStatus` through its own `extern` block and needs no change.

## Duplicates

`windows` 0.62 and 0.101 both stay in `Cargo.lock` until `wgpu-hal`, `accesskit_windows`,
`gpu-allocator`, `tauri-winrt-notification` and `webview2-com` move. That was already true of
any update of frus's own `windows`; the choice was to follow the newest rather than wait for
all five.
