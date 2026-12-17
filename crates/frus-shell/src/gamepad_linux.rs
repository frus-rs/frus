// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The game controllers on Linux (milestone 933): the kernel's event devices that have the
//! gamepad buttons, read through their `ioctl`s.
//!
//! Each read asks the kernel where every key and axis of the pad is now (`EVIOCGKEY`,
//! `EVIOCGABS`) rather than following its stream of events: the state is all frus needs, the
//! layout of an event differs between 32- and 64-bit systems, and nothing can be missed by
//! falling behind. A pad that goes away answers `ENODEV`.

use std::ffi::CString;
use std::os::raw::c_ulong;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::gamepad::{Button, GamepadState, Sample, Source, RESCAN};

pub(crate) const SUPPORTED: bool = true;

const EV_KEY: u32 = 0x01;
const EV_ABS: u32 = 0x03;
const KEY_MAX: usize = 0x2ff;
const ABS_MAX: usize = 0x3f;

const BTN_SOUTH: usize = 0x130;
const BTN_EAST: usize = 0x131;
const BTN_NORTH: usize = 0x133;
const BTN_WEST: usize = 0x134;
const BTN_TL: usize = 0x136;
const BTN_TR: usize = 0x137;
const BTN_TL2: usize = 0x138;
const BTN_TR2: usize = 0x139;
const BTN_SELECT: usize = 0x13a;
const BTN_START: usize = 0x13b;
const BTN_MODE: usize = 0x13c;
const BTN_THUMBL: usize = 0x13d;
const BTN_THUMBR: usize = 0x13e;
const BTN_DPAD_UP: usize = 0x220;
const BTN_DPAD_DOWN: usize = 0x221;
const BTN_DPAD_LEFT: usize = 0x222;
const BTN_DPAD_RIGHT: usize = 0x223;

const ABS_X: usize = 0x00;
const ABS_Y: usize = 0x01;
const ABS_Z: usize = 0x02;
const ABS_RX: usize = 0x03;
const ABS_RY: usize = 0x04;
const ABS_RZ: usize = 0x05;
const ABS_GAS: usize = 0x09;
const ABS_BRAKE: usize = 0x0a;
const ABS_HAT0X: usize = 0x10;
const ABS_HAT0Y: usize = 0x11;

/// `_IOC(_IOC_READ, 'E', nr, size)`, in the layout of x86, Arm and RISC-V.
const fn ior(nr: u32, size: usize) -> c_ulong {
    ((2 << 30) | ((size as u32) << 16) | ((b'E' as u32) << 8) | nr) as c_ulong
}

const fn eviocgname(len: usize) -> c_ulong {
    ior(0x06, len)
}

const fn eviocgkey(len: usize) -> c_ulong {
    ior(0x18, len)
}

const fn eviocgbit(ev: u32, len: usize) -> c_ulong {
    ior(0x20 + ev, len)
}

const fn eviocgabs(abs: usize) -> c_ulong {
    ior(
        0x40 + abs as u32,
        std::mem::size_of::<libc::input_absinfo>(),
    )
}

/// Whether bit `bit` is set in a kernel bit array.
fn bit(bits: &[u8], bit: usize) -> bool {
    bits.get(bit / 8)
        .is_some_and(|byte| byte & (1 << (bit % 8)) != 0)
}

/// An open event device that is a pad.
struct Device {
    path: PathBuf,
    fd: libc::c_int,
    name: String,
    /// The pad's axes the kernel knows, with their ranges.
    ranges: Vec<(usize, i32, i32)>,
    /// The Xbox driver names the top and left face buttons the other way round.
    swap_north_west: bool,
    /// Whether the right stick is on Z and RZ (pads without RX and RY), and the triggers then
    /// on the brake and gas axes.
    right_on_z: bool,
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: `fd` was opened by `Device::open` and is closed once, here.
        unsafe { libc::close(self.fd) };
    }
}

impl Device {
    /// Opens `path` if it is a pad the user may read.
    fn open(path: &Path) -> Option<Device> {
        let c_path = CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
        // SAFETY: a valid C string; the descriptor is owned by the `Device` made below or
        // closed at once.
        let fd = unsafe {
            libc::open(
                c_path.as_ptr(),
                libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return None;
        }
        let mut keys = [0u8; KEY_MAX / 8 + 1];
        // SAFETY: the kernel writes at most `keys.len()` bytes into `keys`.
        let ok = unsafe { libc::ioctl(fd, eviocgbit(EV_KEY, keys.len()) as _, keys.as_mut_ptr()) };
        if ok < 0 || !bit(&keys, BTN_SOUTH) {
            // SAFETY: opened above, not kept.
            unsafe { libc::close(fd) };
            return None;
        }
        let mut name = [0u8; 256];
        // SAFETY: the kernel writes at most `name.len()` bytes into `name`.
        let length = unsafe { libc::ioctl(fd, eviocgname(name.len()) as _, name.as_mut_ptr()) };
        let name = if length > 0 {
            let end = name.iter().position(|&b| b == 0).unwrap_or(name.len());
            String::from_utf8_lossy(&name[..end]).into_owned()
        } else {
            "Gamepad".to_owned()
        };
        let mut abs = [0u8; ABS_MAX / 8 + 1];
        // SAFETY: the kernel writes at most `abs.len()` bytes into `abs`.
        unsafe { libc::ioctl(fd, eviocgbit(EV_ABS, abs.len()) as _, abs.as_mut_ptr()) };
        let mut ranges = Vec::new();
        for code in [
            ABS_X, ABS_Y, ABS_Z, ABS_RX, ABS_RY, ABS_RZ, ABS_GAS, ABS_BRAKE, ABS_HAT0X, ABS_HAT0Y,
        ] {
            if bit(&abs, code) {
                if let Some(info) = absinfo(fd, code) {
                    ranges.push((code, info.minimum, info.maximum));
                }
            }
        }
        let has = |code| ranges.iter().any(|(c, ..)| *c == code);
        let right_on_z = !has(ABS_RX) && !has(ABS_RY) && has(ABS_Z) && has(ABS_RZ);
        Some(Device {
            swap_north_west: driver(path).is_some_and(|driver| driver == "xpad"),
            path: path.to_owned(),
            fd,
            name,
            ranges,
            right_on_z,
        })
    }

    /// Where every key and axis is now, or `None` once the pad is gone.
    fn read(&self) -> Option<GamepadState> {
        let mut keys = [0u8; KEY_MAX / 8 + 1];
        // SAFETY: the kernel writes at most `keys.len()` bytes into `keys`.
        let ok = unsafe { libc::ioctl(self.fd, eviocgkey(keys.len()) as _, keys.as_mut_ptr()) };
        if ok < 0 {
            return None;
        }
        let mut values = Vec::with_capacity(self.ranges.len());
        for &(code, min, max) in &self.ranges {
            let info = absinfo(self.fd, code)?;
            values.push((code, info.value, min, max));
        }
        Some(state(
            |code| bit(&keys, code),
            &values,
            self.swap_north_west,
            self.right_on_z,
        ))
    }
}

fn absinfo(fd: libc::c_int, code: usize) -> Option<libc::input_absinfo> {
    // SAFETY: `input_absinfo` is plain integers; the kernel fills it whole.
    let mut info: libc::input_absinfo = unsafe { std::mem::zeroed() };
    // SAFETY: the kernel writes one `input_absinfo` into `info`.
    let ok = unsafe { libc::ioctl(fd, eviocgabs(code) as _, &mut info) };
    (ok >= 0).then_some(info)
}

/// The name of the kernel driver behind the event device at `path` (`xpad`, `playstation`...).
fn driver(path: &Path) -> Option<String> {
    let event = path.file_name()?;
    let link = Path::new("/sys/class/input")
        .join(event)
        .join("device/device/driver");
    let target = std::fs::read_link(link).ok()?;
    Some(target.file_name()?.to_string_lossy().into_owned())
}

/// `value` from `min..=max` to `-1..=1`.
fn centred(value: i32, min: i32, max: i32) -> f32 {
    if max <= min {
        return 0.0;
    }
    let unit = (value as f64 - min as f64) / (max as f64 - min as f64);
    (unit * 2.0 - 1.0) as f32
}

/// `value` from `min..=max` to `0..=1`.
fn ranged(value: i32, min: i32, max: i32) -> f32 {
    if max <= min {
        return 0.0;
    }
    ((value as f64 - min as f64) / (max as f64 - min as f64)) as f32
}

/// The kernel's keys and axes in frus's layout. `values` holds `(code, value, min, max)` for
/// each axis the pad has. The kernel's y axes point down; frus's point up.
fn state(
    key: impl Fn(usize) -> bool,
    values: &[(usize, i32, i32, i32)],
    swap_north_west: bool,
    right_on_z: bool,
) -> GamepadState {
    let axis = |code| {
        values
            .iter()
            .find(|(c, ..)| *c == code)
            .map(|&(_, value, min, max)| (value, min, max))
    };
    let stick = |code| axis(code).map_or(0.0, |(v, min, max)| centred(v, min, max));
    let trigger = |code| axis(code).map_or(0.0, |(v, min, max)| ranged(v, min, max));
    let hat = |code| axis(code).map_or(0, |(v, ..)| v.signum());
    let pressed = |code| if key(code) { 1.0f32 } else { 0.0 };

    let (north, west) = if swap_north_west {
        (BTN_WEST, BTN_NORTH)
    } else {
        (BTN_NORTH, BTN_WEST)
    };
    let (right_x, right_y, left_trigger, right_trigger) = if right_on_z {
        (ABS_Z, ABS_RZ, ABS_BRAKE, ABS_GAS)
    } else {
        (ABS_RX, ABS_RY, ABS_Z, ABS_RZ)
    };
    let mut state = GamepadState::default();
    for (button, value) in [
        (Button::South, pressed(BTN_SOUTH)),
        (Button::East, pressed(BTN_EAST)),
        (Button::West, pressed(west)),
        (Button::North, pressed(north)),
        (Button::LeftBumper, pressed(BTN_TL)),
        (Button::RightBumper, pressed(BTN_TR)),
        (
            Button::LeftTrigger,
            pressed(BTN_TL2).max(trigger(left_trigger)),
        ),
        (
            Button::RightTrigger,
            pressed(BTN_TR2).max(trigger(right_trigger)),
        ),
        (Button::Select, pressed(BTN_SELECT)),
        (Button::Start, pressed(BTN_START)),
        (Button::LeftStick, pressed(BTN_THUMBL)),
        (Button::RightStick, pressed(BTN_THUMBR)),
        (
            Button::DpadUp,
            pressed(BTN_DPAD_UP).max(f32::from(hat(ABS_HAT0Y) < 0)),
        ),
        (
            Button::DpadDown,
            pressed(BTN_DPAD_DOWN).max(f32::from(hat(ABS_HAT0Y) > 0)),
        ),
        (
            Button::DpadLeft,
            pressed(BTN_DPAD_LEFT).max(f32::from(hat(ABS_HAT0X) < 0)),
        ),
        (
            Button::DpadRight,
            pressed(BTN_DPAD_RIGHT).max(f32::from(hat(ABS_HAT0X) > 0)),
        ),
        (Button::Mode, pressed(BTN_MODE)),
    ] {
        state = state.with_button(button, value);
    }
    use crate::gamepad::Axis;
    state
        .with_axis(Axis::LeftX, stick(ABS_X))
        .with_axis(Axis::LeftY, -stick(ABS_Y))
        .with_axis(Axis::RightX, stick(right_x))
        .with_axis(Axis::RightY, -stick(right_y))
}

/// The pads among the kernel's event devices.
pub(crate) struct Platform {
    devices: Vec<Device>,
    /// The event devices looked at and found not to be pads (or not readable), until the next
    /// rescan finds them gone.
    others: Vec<PathBuf>,
    scanned: Option<Instant>,
}

impl Platform {
    pub(crate) fn new() -> Self {
        Platform {
            devices: Vec::new(),
            others: Vec::new(),
            scanned: None,
        }
    }

    /// Opens the event devices not seen before.
    fn scan(&mut self) {
        self.scanned = Some(Instant::now());
        let Ok(entries) = std::fs::read_dir("/dev/input") else {
            return;
        };
        let mut present = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let is_event = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("event"));
            if !is_event {
                continue;
            }
            present.push(path.clone());
            if self.devices.iter().any(|d| d.path == path) || self.others.contains(&path) {
                continue;
            }
            match Device::open(&path) {
                Some(device) => self.devices.push(device),
                None => self.others.push(path),
            }
        }
        // A device number given back to the system can come again as something else.
        self.others.retain(|path| present.contains(path));
    }
}

impl Source for Platform {
    fn sample(&mut self) -> Vec<Sample> {
        if self.scanned.is_none_or(|at| at.elapsed() >= RESCAN) {
            self.scan();
        }
        let mut samples = Vec::new();
        self.devices.retain(|device| match device.read() {
            Some(state) => {
                samples.push(Sample {
                    key: device.path.to_string_lossy().into_owned(),
                    name: device.name.clone(),
                    state,
                });
                true
            }
            None => false,
        });
        samples
    }
}

pub(crate) fn join_thread() {}

pub(crate) fn drive() {
    crate::gamepad::drive_on_a_thread();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad::Axis;

    #[test]
    fn the_request_numbers_are_the_kernels() {
        // From <linux/input.h> on x86-64.
        assert_eq!(eviocgname(256), 0x8100_4506);
        assert_eq!(eviocgkey(96), 0x8060_4518);
        assert_eq!(eviocgbit(EV_KEY, 96), 0x8060_4521);
        assert_eq!(eviocgabs(ABS_Y), 0x8018_4541);
    }

    #[test]
    fn ranges_are_brought_to_the_units() {
        assert_eq!(centred(-32768, -32768, 32767), -1.0);
        assert_eq!(centred(32767, -32768, 32767), 1.0);
        assert!(centred(0, -32768, 32767).abs() < 1e-4);
        assert_eq!(centred(128, 0, 256), 0.0);
        assert_eq!(ranged(1023, 0, 1023), 1.0);
        assert_eq!(ranged(0, 0, 255), 0.0);
        assert_eq!(centred(5, 3, 3), 0.0, "an empty range reads the middle");
    }

    #[test]
    fn a_pad_is_read_in_frus_layout() {
        let held = [BTN_SOUTH, BTN_NORTH, BTN_TR2];
        let values = [
            (ABS_X, 32767, -32768, 32767),
            // Pushed up: the kernel's y is negative.
            (ABS_Y, -32768, -32768, 32767),
            (ABS_Z, 510, 0, 1020),
            (ABS_HAT0X, -1, -1, 1),
            (ABS_HAT0Y, 1, -1, 1),
        ];
        let state = state(|code| held.contains(&code), &values, false, false);
        assert!(state.pressed(Button::South));
        assert!(state.pressed(Button::North));
        assert!(!state.pressed(Button::West));
        assert_eq!(
            state.value(Button::RightTrigger),
            1.0,
            "a digital trigger reads 1"
        );
        assert_eq!(state.value(Button::LeftTrigger), 0.5);
        assert_eq!(state.axis(Axis::LeftX), 1.0);
        assert_eq!(state.axis(Axis::LeftY), 1.0, "up is positive");
        assert!(state.pressed(Button::DpadLeft) && state.pressed(Button::DpadDown));
        assert!(!state.pressed(Button::DpadUp) && !state.pressed(Button::DpadRight));
    }

    #[test]
    fn the_xbox_driver_has_its_top_and_left_buttons_swapped() {
        // xpad reports the left face button (X) as 0x133, which the kernel names north.
        let state = state(|code| code == BTN_NORTH, &[], true, false);
        assert!(state.pressed(Button::West));
        assert!(!state.pressed(Button::North));
    }

    #[test]
    fn a_pad_without_rx_ry_has_its_right_stick_on_z() {
        let values = [
            (ABS_Z, 255, 0, 255),
            (ABS_RZ, 0, 0, 255),
            (ABS_GAS, 255, 0, 255),
        ];
        let state = state(|_| false, &values, false, true);
        assert_eq!(state.axis(Axis::RightX), 1.0);
        assert_eq!(state.axis(Axis::RightY), 1.0);
        assert_eq!(state.value(Button::RightTrigger), 1.0);
        assert_eq!(state.value(Button::LeftTrigger), 0.0);
    }
}
