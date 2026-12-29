// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The sensors on Linux** (milestone 1030): the kernel's own files, `/sys/bus/iio/devices`,
//! which every program may read. The desktop's sensor service only tells which way up the
//! screen is, not what the sensors measure.
//!
//! The kernel's drivers give a number, an offset and a scale; frus gives the units. Two things
//! are brought to frus's axes:
//!
//! - **the mounting**: a matrix turns the chip's axes into the device's. The kernel has it from
//!   the device's description, and udev, for many laptops and tablets, from systemd's list;
//! - **the sign of the accelerometer**: upright, a desktop expects −9.8 on y, as Windows does.
//!   The kernel's documentation says otherwise, but the desktops' screen rotation, systemd's
//!   list and Chromium all take it so.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use super::{Queue, Reading, Sensor, SensorError, SensorWatch};

/// Where the kernel and udev say what they know.
#[derive(Clone, Debug)]
struct Places {
    devices: PathBuf,
    udev: PathBuf,
}

impl Places {
    fn of_the_system() -> Places {
        Places {
            devices: "/sys/bus/iio/devices".into(),
            udev: "/run/udev/data".into(),
        }
    }
}

/// The shortest time between two readings, as on Android.
const FASTEST: Duration = Duration::from_millis(5);
/// How long a sensor may fail before the watch ends: it is busy, or gone.
const PATIENCE: Duration = Duration::from_secs(3);
/// How fast the estimate of gravity follows the accelerometer.
const GRAVITY: f64 = 0.5;

type Matrix = [[f64; 3]; 3];

const UNTURNED: Matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn read(path: &Path) -> Option<String> {
    Some(fs::read_to_string(path).ok()?.trim().to_string())
}

fn number(path: &Path) -> Option<f64> {
    read(path)?.parse().ok().filter(|n: &f64| n.is_finite())
}

/// A matrix as the kernel and udev write it: `1, 0, 0; 0, 1, 0; 0, 0, 1`.
fn matrix(text: &str) -> Option<Matrix> {
    let mut rows = text.trim().split(';').map(|row| {
        let mut cells = row
            .split(',')
            .map(|cell| cell.trim().parse::<f64>().ok().filter(|n| n.is_finite()));
        let row = [cells.next()??, cells.next()??, cells.next()??];
        (cells.next().is_none() && row != [0.0; 3]).then_some(row)
    });
    let matrix = [rows.next()??, rows.next()??, rows.next()??];
    rows.next().is_none().then_some(matrix)
}

fn turned(m: &Matrix, v: [f64; 3]) -> [f64; 3] {
    m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}

/// Whether `m` turns, and does not mirror: only then does it hold for a rotation's axes too.
fn turns(m: &Matrix) -> bool {
    let [a, b, c] = m;
    let determinant = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
        + a[2] * (b[0] * c[1] - b[1] * c[0]);
    determinant > 0.0
}

/// What udev knows of a device, such as the mounting systemd's list has for it.
fn udev(places: &Places, device: &Path, name: &str) -> Option<String> {
    let number = read(&device.join("dev"))?;
    let known = fs::read_to_string(places.udev.join(format!("c{number}"))).ok()?;
    let value = known.lines().find_map(|line| {
        line.strip_prefix("E:")?
            .strip_prefix(name)?
            .strip_prefix('=')
    });
    value.map(str::to_string)
}

/// Whether the sensor is in the keyboard's half of a laptop that folds, and not the screen's.
fn is_in_the_base(places: &Places, device: &Path) -> bool {
    read(&device.join("label")).is_some_and(|label| label == "accel-base")
        || read(&device.join("location")).is_some_and(|location| location == "base")
        || udev(places, device, "ACCEL_LOCATION").is_some_and(|location| location == "base")
}

/// One number of a sensor: its file, and what brings it to the kernel's unit.
#[derive(Clone, Debug)]
struct Channel {
    file: PathBuf,
    offset: f64,
    scale: f64,
}

impl Channel {
    /// The channel `name` of `device`, whose offset and scale may be the whole `kind`'s.
    fn find(device: &Path, kind: &str, name: &str) -> Option<Channel> {
        let done = device.join(format!("{name}_input"));
        if done.exists() {
            return Some(Channel {
                file: done,
                offset: 0.0,
                scale: 1.0,
            });
        }
        let file = device.join(format!("{name}_raw"));
        if !file.exists() {
            return None;
        }
        let own_or_shared = |what: &str| {
            number(&device.join(format!("{name}_{what}")))
                .or_else(|| number(&device.join(format!("{kind}_{what}"))))
        };
        Some(Channel {
            file,
            offset: own_or_shared("offset").unwrap_or(0.0),
            scale: own_or_shared("scale").unwrap_or(1.0),
        })
    }

    fn read(&self) -> Option<f64> {
        Some((number(&self.file)? + self.offset) * self.scale)
    }
}

/// How a sensor's numbers become a reading.
#[derive(Clone, Debug)]
enum Found {
    Axes {
        channels: [Channel; 3],
        mounting: Matrix,
        /// From the kernel's unit and sign to frus's.
        factor: f64,
        /// Gravity is estimated, and taken out.
        without_gravity: bool,
    },
    One {
        channel: Channel,
        factor: f64,
    },
}

fn devices(places: &Places) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(&places.devices) else {
        return Vec::new();
    };
    let mut devices: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("iio:device")
        })
        .map(|entry| entry.path())
        .collect();
    devices.sort();
    devices
}

/// The mounting of `device`'s sensor `kind`.
fn mounting(places: &Places, device: &Path, kind: &str) -> Matrix {
    let accelerometer = kind.starts_with("in_accel");
    let listed = udev(places, device, "ACCEL_MOUNT_MATRIX").and_then(|text| matrix(&text));
    let shared = kind.trim_end_matches("_linear");
    let files = [
        format!("{shared}_mount_matrix"),
        "in_mount_matrix".into(),
        "mount_matrix".into(),
    ];
    let kernel = files
        .iter()
        .find_map(|file| matrix(&read(&device.join(file))?));
    match accelerometer {
        // As the desktops do: the list corrects what the kernel says.
        true => listed.or(kernel),
        // The list was made for the accelerometer. It holds for the same chip's other sensors
        // when it is a rotation; some of its matrices mirror an axis nobody checked.
        false => kernel.or(listed.filter(turns)),
    }
    .unwrap_or(UNTURNED)
}

fn axes(places: &Places, kind: &str, factor: f64) -> Option<Found> {
    let mut found: Vec<(PathBuf, [Channel; 3])> = devices(places)
        .into_iter()
        .filter_map(|device| {
            let axis = |axis: &str| Channel::find(&device, kind, &format!("{kind}_{axis}"));
            let channels = [axis("x")?, axis("y")?, axis("z")?];
            Some((device, channels))
        })
        .collect();
    // The screen's half first; the order is otherwise kept.
    found.sort_by_key(|(device, _)| is_in_the_base(places, device));
    let (device, channels) = found.into_iter().next()?;
    Some(Found::Axes {
        channels,
        mounting: mounting(places, &device, kind),
        factor,
        without_gravity: false,
    })
}

fn one(places: &Places, name: &str, factor: f64) -> Option<Found> {
    let channel = devices(places)
        .iter()
        .find_map(|device| Channel::find(device, name, name))?;
    Some(Found::One { channel, factor })
}

fn find(places: &Places, sensor: Sensor) -> Option<Found> {
    match sensor {
        Sensor::Accelerometer => axes(places, "in_accel", -1.0),
        Sensor::UserAccelerometer => axes(places, "in_accel_linear", -1.0).or_else(|| {
            let mut found = axes(places, "in_accel", -1.0)?;
            if let Found::Axes {
                without_gravity, ..
            } = &mut found
            {
                *without_gravity = true;
            }
            Some(found)
        }),
        Sensor::Gyroscope => axes(places, "in_anglvel", 1.0),
        // From gauss to microtesla.
        Sensor::Magnetometer => axes(places, "in_magn", 100.0),
        // From kilopascals to hectopascals.
        Sensor::Barometer => one(places, "in_pressure", 10.0),
        Sensor::StepCounter => one(places, "in_steps", 1.0),
        // The kernel has no such kind of sensor.
        Sensor::HeartRate => None,
    }
}

impl Found {
    fn read(&self) -> Option<[f64; 3]> {
        match self {
            Found::Axes {
                channels: [x, y, z],
                mounting,
                factor,
                ..
            } => {
                let raw = [x.read()?, y.read()?, z.read()?];
                // Plus zero: no "-0" for an axis at rest.
                Some(turned(mounting, raw).map(|n| n * factor + 0.0))
            }
            Found::One { channel, factor } => Some([channel.read()? * factor, 0.0, 0.0]),
        }
    }
}

/// Gravity, followed slowly, taken out of what the accelerometer reads.
#[derive(Default)]
struct Gravity {
    estimate: Option<([f64; 3], Duration)>,
}

impl Gravity {
    fn taken_out(&mut self, read: [f64; 3], now: Duration) -> [f64; 3] {
        let (mut gravity, last) = self.estimate.unwrap_or((read, now));
        let since = now.saturating_sub(last).as_secs_f64();
        let share = since / (GRAVITY + since);
        for (gravity, read) in gravity.iter_mut().zip(read) {
            *gravity += (read - *gravity) * share;
        }
        self.estimate = Some((gravity, now));
        [0, 1, 2].map(|i| read[i] - gravity[i])
    }
}

pub(super) fn available(sensor: Sensor) -> bool {
    find(&Places::of_the_system(), sensor).is_some()
}

/// Told when the watch is dropped.
#[derive(Default)]
struct Stop {
    stopped: Mutex<bool>,
    told: Condvar,
}

impl Stop {
    /// Waits for `wait`, or less when told to stop; whether it was.
    fn within(&self, wait: Duration) -> bool {
        let stopped = self.stopped.lock().unwrap_or_else(|e| e.into_inner());
        let (stopped, _) = self
            .told
            .wait_timeout_while(stopped, wait, |stopped| !*stopped)
            .unwrap_or_else(|e| e.into_inner());
        *stopped
    }
}

/// One watch: a thread that reads the files until it is dropped.
pub(super) struct Source {
    stop: Arc<Stop>,
}

impl Drop for Source {
    fn drop(&mut self) {
        // Not waited for: some sensors take long to answer.
        *self.stop.stopped.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.stop.told.notify_all();
    }
}

impl Source {
    pub(super) fn start(
        sensor: Sensor,
        interval: Duration,
        queue: Arc<Queue>,
    ) -> Result<Self, SensorError> {
        Source::start_at(&Places::of_the_system(), sensor, interval, queue)
    }

    fn start_at(
        places: &Places,
        sensor: Sensor,
        interval: Duration,
        queue: Arc<Queue>,
    ) -> Result<Self, SensorError> {
        if sensor == Sensor::HeartRate {
            return Err(SensorError::Unsupported);
        }
        let found = find(places, sensor).ok_or(SensorError::NotAvailable)?;
        if let (Sensor::StepCounter, Found::One { channel, .. }) = (sensor, &found) {
            // Some count only once they are told to, which may take root.
            let switch = channel.file.with_file_name("in_steps_en");
            if number(&switch) == Some(0.0) && fs::write(&switch, "1").is_err() {
                log::warn!(
                    "sensors: the step counter is off: {} is 0",
                    switch.display()
                );
                return Err(SensorError::PermissionDenied);
            }
        }
        let without_gravity = matches!(
            found,
            Found::Axes {
                without_gravity: true,
                ..
            }
        );
        // Gravity is followed at a good pace, whatever the watch keeps.
        let interval = match without_gravity {
            true => interval.min(SensorWatch::UI),
            false => interval,
        }
        .max(FASTEST);
        let stop = Arc::new(Stop::default());
        let told = stop.clone();
        std::thread::Builder::new()
            .name("frus-sensor".into())
            .spawn(move || watch(&found, sensor, interval, without_gravity, &queue, &told))
            .map_err(|_| SensorError::NotAvailable)?;
        Ok(Source { stop })
    }
}

fn watch(
    found: &Found,
    sensor: Sensor,
    interval: Duration,
    without_gravity: bool,
    queue: &Queue,
    stop: &Stop,
) {
    let start = Instant::now();
    let mut heard = start;
    let mut gravity = Gravity::default();
    let mut steps = None;
    let mut wait = Duration::ZERO;
    while !stop.within(wait) {
        let asked = Instant::now();
        match found.read() {
            Some(read) => {
                let timestamp = asked - start;
                heard = asked;
                let [x, y, z] = match without_gravity {
                    true => gravity.taken_out(read, timestamp),
                    false => read,
                };
                // A count reports when it changes.
                if sensor != Sensor::StepCounter || steps.replace(x) != Some(x) {
                    queue.push(Reading { x, y, z, timestamp });
                }
            }
            None if heard.elapsed() >= PATIENCE => {
                log::warn!("sensors: {sensor:?} no longer answers: it is busy, or gone");
                queue.end(SensorError::NotAvailable);
                return;
            }
            None => {}
        }
        // The time it took to read counts.
        wait = interval.saturating_sub(asked.elapsed());
    }
}

#[cfg(test)]
#[path = "sensors_linux_tests.rs"]
mod tests;
