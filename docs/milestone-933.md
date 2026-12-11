# Milestone 933 — Game controllers

Audit item T-40 names the gamepad among the device APIs frus did not reach. A game, a media
centre, a kiosk run from a pad: none could read one, on any platform.

## API

`frus::gamepad`, in frus-shell:

```rust
use frus::gamepad::{self, Axis, Button, EventKind};

// Once a frame:
for pad in gamepad::gamepads() {
    if let Some(state) = gamepad::state(pad.id) {
        let x = state.axis(Axis::LeftX);
        let jump = state.pressed(Button::South);
    }
}

// Or as events:
let mut pads = gamepad::watch();
while let Ok(event) = pads.next().await {
    if let EventKind::Pressed(Button::Start) = event.kind { /* pause */ }
}
```

- `gamepads()` → `Vec<Gamepad>` (`id`, `name`); `state(id)` → `Option<GamepadState>`, with
  `value(button)` (0 to 1), `pressed(button)` (from `PRESSED`, 0.5) and `axis(axis)` (-1 to 1).
- `watch()` → `GamepadWatch`; `next().await` answers a `GamepadEvent` (`gamepad`, `kind`):
  `Connected`, `Disconnected`, `Pressed(button)`, `Released(button)`, `Changed(trigger, value)`,
  `Moved(axis, value)`. A new watch first hears a `Connected` for each pad already there.
- `is_supported()`, and `GamepadError::Unsupported` where there is nothing to read.

**One layout.** `Button` has the seventeen buttons of the usual pad, in the order of the web's
standard layout, the face buttons named by position (`South`, `East`, `West`, `North`) because
the letters on them differ between makers (Nintendo's A is on the east). `Axis` has the two
sticks. Right and up are positive on every platform: Windows already reports up as positive, while
the kernel and the browser report down, and frus turns theirs.

**A round dead zone.** A stick's reading inside 0.1 of the middle is 0, and the rest of the
travel is stretched so the edge still reads 1. It is round, not per axis, so a stick pushed
diagonally keeps its direction instead of snapping to an axis. Without one, every pad at rest
sends a trickle of `Moved` events from a stick that never quite centres.

**Events from states.** Every platform here gives states, not events (Windows's reading, the
kernel's key bits and axis values, the browser's `getGamepads()`), so one place,
`Hub::update`, compares each read with the last: a pad that appears is `Connected` (and
whatever is already held on it is `Pressed`), one that goes is `Disconnected`, a button
crossing `PRESSED` is `Pressed` or `Released`, a trigger or a stick that moves by `STEP` (0.01)
or more is `Changed` or `Moved`. A move back to exactly 0 or to the end always counts, so a
stick let go always ends on a `Moved(_, 0.0)`. A pad unplugged and plugged back is a new id.

**Nothing runs unasked.** A watch starts a reader on its first `next`: a thread on the desktop,
an interval in the page on the web, reading every `PACE` (8 ms, a wired pad's rate). The
reader stops when it finds no watch alive. `gamepads()` and `state()` read the pads when called
and start nothing. An application that never touches a pad pays nothing.

## Per platform

- **Windows**: `Windows.Gaming.Input`'s `Gamepad`, the frus `windows` crate with its
  `Gaming_Input` feature, no new dependency. This covers Xbox pads and every pad that speaks XInput, which is
  most PC pads. A pad's key is its `RawGameController.NonRoamableId`, its name the controller's
  `DisplayName`. The list of pads is asked for again every 500 ms; each read is one
  `GetCurrentReading` per pad. Windows fills the list a moment after it is first asked, so the
  very first `gamepads()` can be empty; a watch sees the pads connect.
- **Linux**: the kernel's event devices, read directly with `libc` (already in the tree): no
  udev library and no system package to install. A device is a pad when it has `BTN_SOUTH`. Each
  read asks the kernel for the state (`EVIOCGKEY`, `EVIOCGABS`) instead of following the stream
  of events, which has a different layout on 32- and 64-bit systems and can overflow. `/dev/input` is
  scanned again every `RESCAN` (1 s) for new pads; a pad that goes away answers `ENODEV`.
  Three driver quirks are handled:
  - The Xbox driver (`xpad`, found through `/sys/class/input/eventN/device/device/driver`)
    reports the left face button as the code the kernel names north. The two are swapped back.
  - Pads without `ABS_RX`/`ABS_RY` carry the right stick on `ABS_Z`/`ABS_RZ`, with the triggers
    on the brake and gas axes.
  - The directional pad comes either as buttons or as the hat axes. Both are read.
- **The web**: `navigator.getGamepads()`, the standard layout read in `Button::ALL`'s order. A
  pad the browser has no layout for is read in the same order, as the best guess. The browser shows a pad to the page only
  after one of its buttons is pressed, and only on a secure origin.
- **Android**: `Unsupported`. winit hands the activity's input to frus only as keyboard and
  touch events. A pad's buttons do arrive, as keys without a name. Its sticks arrive as touch
  moves carrying only the left stick, with no way to tell them from a finger, and its triggers
  and right stick are lost. Reading pads there needs the motion events before winit turns them
  into touches, which is a change to the input path, not to this module.
- **iOS, macOS**: `Unsupported` for now (Game Controller framework, not reachable from this
  machine to test).

## Not used: gilrs

gilrs would cover Windows, Linux, macOS and the web in one dependency. It pins
`windows` at 0.62 or older (frus is on 0.101, so a second copy of that crate would be built),
and on Linux it links `libudev`, a system library every Linux build of every frus application
would then need installed. The three readers here are about 600 lines with their tests.

## Checked

- Unit tests: the hub's events (connect, disconnect, ids never reused, press and release once,
  a trigger's changes, the dead zone, a stick let go, two pads, a slow reader, the watch
  stopping when dropped). On Linux they also cover the kernel's request numbers, the ranges,
  the layout with hats and digital triggers, the Xbox swap and the right stick on Z.
- `real_pads`, an ignored test, lists this machine's pads and prints their events for eight
  seconds: `cargo test -p frus-shell --lib real_pads -- --ignored --nocapture`. On this Windows
  PC, with no pad plugged in, it lists none and the watch ends cleanly after eight seconds:
  `Windows.Gaming.Input` is reached and the reading thread starts and stops. No pad was at
  hand, so the readings of a real pad on Windows, Linux and the web are still to be seen. Do
  that before relying on the layout.
- Clippy on Windows, Linux, wasm and Android; the web half compiled and linted, not run in a
  browser with a pad.
