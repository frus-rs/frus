# Milestone 981 — Hot reload end to end on Linux, with `R`

Part of #288: run `frus run` (hot reload) end to end on Linux and macOS. Milestone 843 ran it
on Linux (WSL) on 2026-11-24: a label patched in, a change that does not compile reported and
then fixed, and `q`. `R` (restart afresh) was not part of that run, and much has changed in frus
since. This milestone runs all four checks of #288 again on the current code, `R` included, and
keeps the script that does it in the repository, so the macOS half can be run the same way.

## The script

`scripts/hot-reload-e2e.sh <frus program> <work folder> [frus checkout]`:

- `frus create` makes an application built against the checkout. Its counter's state is
  changed to count by itself, so a kept state shows as a count that went on.
- `frus run -d linux` (`-d macos` on a Mac) runs it with its input from a named pipe. The
  script drives the run through its keys, as a developer would.
- It waits for each line it expects (`Patched`, the error, `Screenshot written`) and fails
  within seconds when `frus run` ends. It never blocks on the run's input, and it stops what it
  started.
- The application's process is found by its path. The engine runs a copy of the program from
  its build folder, with a hash added to the name (`hotapp-df646f7b`), so the program's own name
  matches nothing.
- It uses `perl -pi`, not `sed -i`, which takes different arguments on macOS. It uses `setsid`
  only where it exists.

## The run

WSL (Ubuntu 24.04, WSLg, llvmpipe Vulkan), 2026-12-20. The engine was already installed
(milestone 843's revision). The first build of the application for the engine took 736 s.

| Step | What happened |
|---|---|
| start | ready 48 s after `frus run` (the build already cached), first frame 2.7 s after launch, the window through X11 |
| label changed | "Patched src/counter.rs in 2.1 s", same process; the screenshot went from `3` to `Count: 10` |
| change that does not compile | `src/counter.rs:72:50: error[E0277]: cannot add &str to i32` reported, the application untouched |
| the fix | "Patched src/counter.rs in 3.0 s", same process; `Count = 23`, still counting |
| `R` | a new process 43 s later (a full build), the old one gone; `Count = 3`, counted afresh |
| `q` | `frus run` exit 0; `dx` and the application gone within 1 s |

The screenshots show the kept state: the count went on across both patches, and only `R` set
it back.

## Found on the way

- **WSL's network.** WSL had lost its outgoing connections (the gateway answered ARP, nothing
  went further), and `wsl --shutdown` did not bring them back. The run was made offline
  (`CARGO_NET_OFFLINE=true`). The engine's `cargo metadata` wants the crates of every platform,
  `accesskit_ios` among them, which a Linux build never downloads. They were fetched on Windows
  and copied into WSL's cache. This is about the machine, not frus.
- **A run stopped from outside leaves the application.** When the script stopped a failed run
  by killing `frus run`'s process group, the application went on running. It is in the engine's
  own group, which only `q` and `R` stop. `q` itself was checked and leaves nothing, and the
  script now stops the application by its path when it fails.

## Left

- macOS, the other half of #288: the script is ready for it.
