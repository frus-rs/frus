// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! A folder laid out as the kernel's stands for the sensors.

use std::sync::atomic::{AtomicU32, Ordering};
use std::task::{Poll, Waker};

use super::*;

/// The kernel's folder and udev's, taken away at the end.
struct Fake {
    root: PathBuf,
    places: Places,
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Fake {
    fn new() -> Fake {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "frus-sensors-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let places = Places {
            devices: root.join("devices"),
            udev: root.join("udev"),
        };
        fs::create_dir_all(&places.devices).unwrap();
        fs::create_dir_all(&places.udev).unwrap();
        Fake { root, places }
    }

    /// Writes files of device `n`, as the kernel does: with a line's end.
    fn device(&self, n: u32, files: &[(&str, &str)]) -> PathBuf {
        let device = self.places.devices.join(format!("iio:device{n}"));
        fs::create_dir_all(&device).unwrap();
        fs::write(device.join("dev"), format!("240:{n}\n")).unwrap();
        for (file, text) in files {
            fs::write(device.join(file), format!("{text}\n")).unwrap();
        }
        device
    }

    fn udev(&self, n: u32, text: &str) {
        fs::write(self.places.udev.join(format!("c240:{n}")), text).unwrap();
    }

    fn reads(&self, sensor: Sensor) -> [f64; 3] {
        let read = find(&self.places, sensor).expect("the sensor").read();
        read.expect("a reading")
            .map(|n| (n * 1000.0).round() / 1000.0)
    }

    fn watch(&self, sensor: Sensor, interval: Duration) -> (Arc<Queue>, Source) {
        let queue = Arc::new(Queue::default());
        let source = Source::start_at(&self.places, sensor, interval, queue.clone());
        (queue, source.unwrap_or_else(|e| panic!("{e}")))
    }

    fn refuses(&self, sensor: Sensor) -> SensorError {
        let queue = Arc::new(Queue::default());
        let started = Source::start_at(&self.places, sensor, FASTEST, queue);
        started.err().expect("no watch")
    }
}

/// An accelerometer lying face up, as a desktop has it: gravity, −9.8 on z.
const FACE_UP: [(&str, &str); 4] = [
    ("in_accel_x_raw", "0"),
    ("in_accel_y_raw", "0"),
    ("in_accel_z_raw", "-1000"),
    ("in_accel_scale", "0.00980665"),
];

/// The next reading, waited for.
fn next(queue: &Queue) -> Result<Reading, SensorError> {
    let limit = Instant::now() + Duration::from_secs(20);
    loop {
        if let Poll::Ready(answer) = queue.poll(Waker::noop()) {
            return answer;
        }
        assert!(Instant::now() < limit, "nothing came");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_matrix_reads_as_the_kernel_writes_it() {
    let turned = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    assert_eq!(matrix("0, -1, 0; 1, 0, 0; 0, 0, 1\n"), Some(turned));
    assert_eq!(matrix("0,-1.0,0;1,0,0;0,0,1"), Some(turned));
    for wrong in [
        "",
        "1, 0, 0; 0, 1, 0",
        "1, 0; 0, 1; 0, 0",
        "1, 0, 0, 0; 0, 1, 0; 0, 0, 1",
        "1, 0, 0; 0, 1, 0; 0, 0, 1; 0, 0, 1",
        "1, 0, 0; 0, 0, 0; 0, 0, 1",
        "a, 0, 0; 0, 1, 0; 0, 0, 1",
        "NaN, 0, 0; 0, 1, 0; 0, 0, 1",
    ] {
        assert_eq!(matrix(wrong), None, "{wrong:?}");
    }
}

#[test]
fn an_accelerometer_reads_up_as_frus_does() {
    let fake = Fake::new();
    let device = fake.device(0, &FACE_UP);
    assert_eq!(fake.reads(Sensor::Accelerometer), [0.0, 0.0, 9.807]);
    // Upright.
    fs::write(device.join("in_accel_y_raw"), "-1000").unwrap();
    fs::write(device.join("in_accel_z_raw"), "0").unwrap();
    assert_eq!(fake.reads(Sensor::Accelerometer), [0.0, 9.807, 0.0]);
}

#[test]
fn offsets_and_scales_are_an_axis_s_or_all_axes() {
    let fake = Fake::new();
    fake.device(
        0,
        &[
            ("in_accel_x_raw", "10"),
            ("in_accel_y_raw", "10"),
            ("in_accel_z_raw", "10"),
            ("in_accel_offset", "-2"),
            ("in_accel_scale", "0.5"),
            ("in_accel_y_offset", "5"),
            ("in_accel_z_scale", "2"),
        ],
    );
    assert_eq!(fake.reads(Sensor::Accelerometer), [-4.0, -7.5, -16.0]);
}

#[test]
fn a_chip_mounted_sideways_is_turned() {
    let fake = Fake::new();
    let device = fake.device(0, &FACE_UP);
    fs::write(device.join("in_accel_x_raw"), "100").unwrap();
    // The chip's x is the device's y.
    fs::write(device.join("mount_matrix"), "0, 1, 0; 1, 0, 0; 0, 0, 1").unwrap();
    assert_eq!(fake.reads(Sensor::Accelerometer), [0.0, -0.981, 9.807]);
    // The accelerometer's own goes before the chip's.
    fs::write(
        device.join("in_accel_mount_matrix"),
        "-1, 0, 0; 0, 1, 0; 0, 0, 1",
    )
    .unwrap();
    assert_eq!(fake.reads(Sensor::Accelerometer), [0.981, 0.0, 9.807]);
    // And systemd's list before the kernel's.
    fake.udev(
        0,
        "S:x\nE:ID=1\nE:ACCEL_MOUNT_MATRIX=1, 0, 0; 0, 1, 0; 0, 0, -1\n",
    );
    assert_eq!(fake.reads(Sensor::Accelerometer), [-0.981, 0.0, -9.807]);
    // A matrix that says nothing changes nothing.
    fake.udev(0, "E:ACCEL_MOUNT_MATRIX=0, 0, 0; 0, 0, 0; 0, 0, 0\n");
    assert_eq!(fake.reads(Sensor::Accelerometer), [0.981, 0.0, 9.807]);
}

#[test]
fn a_gyroscope_is_turned_by_the_list_only_when_it_turns() {
    let fake = Fake::new();
    let device = fake.device(
        0,
        &[
            ("in_anglvel_x_raw", "1000"),
            ("in_anglvel_y_raw", "0"),
            ("in_anglvel_z_raw", "0"),
            ("in_anglvel_scale", "0.001"),
        ],
    );
    assert_eq!(fake.reads(Sensor::Gyroscope), [1.0, 0.0, 0.0]);
    // A quarter turn holds for the whole chip.
    fake.udev(0, "E:ACCEL_MOUNT_MATRIX=0, -1, 0; 1, 0, 0; 0, 0, 1\n");
    assert_eq!(fake.reads(Sensor::Gyroscope), [0.0, 1.0, 0.0]);
    // A mirror does not.
    fake.udev(0, "E:ACCEL_MOUNT_MATRIX=-1, 0, 0; 0, 1, 0; 0, 0, 1\n");
    assert_eq!(fake.reads(Sensor::Gyroscope), [1.0, 0.0, 0.0]);
    // The gyroscope's own goes before.
    fake.udev(0, "E:ACCEL_MOUNT_MATRIX=0, -1, 0; 1, 0, 0; 0, 0, 1\n");
    fs::write(
        device.join("in_anglvel_mount_matrix"),
        "-1, 0, 0; 0, -1, 0; 0, 0, 1",
    )
    .unwrap();
    assert_eq!(fake.reads(Sensor::Gyroscope), [-1.0, 0.0, 0.0]);
}

#[test]
fn of_two_accelerometers_the_screen_s_is_read() {
    let base = [
        ("in_accel_x_raw", "7"),
        ("in_accel_y_raw", "7"),
        ("in_accel_z_raw", "7"),
    ];
    for said in ["label", "location", "udev"] {
        let fake = Fake::new();
        let device = fake.device(0, &base);
        match said {
            "label" => fs::write(device.join("label"), "accel-base\n").unwrap(),
            "location" => fs::write(device.join("location"), "base\n").unwrap(),
            _ => fake.udev(0, "E:ACCEL_LOCATION=base\n"),
        }
        // Alone, it is better than none.
        assert_eq!(fake.reads(Sensor::Accelerometer), [-7.0; 3], "{said}");
        fake.device(1, &FACE_UP);
        assert_eq!(
            fake.reads(Sensor::Accelerometer),
            [0.0, 0.0, 9.807],
            "{said}"
        );
    }
}

#[test]
fn a_compass_and_a_barometer_read_in_frus_s_units() {
    let fake = Fake::new();
    fake.device(
        0,
        &[
            // Gauss.
            ("in_magn_x_raw", "200"),
            ("in_magn_y_raw", "0"),
            ("in_magn_z_raw", "-400"),
            ("in_magn_scale", "0.001"),
        ],
    );
    // Kilopascals, already worked out by the driver.
    fake.device(1, &[("in_pressure_input", "101.325000")]);
    assert_eq!(fake.reads(Sensor::Magnetometer), [20.0, 0.0, -40.0]);
    assert_eq!(fake.reads(Sensor::Barometer), [1013.25, 0.0, 0.0]);

    let raw = Fake::new();
    raw.device(
        0,
        &[
            ("in_pressure_raw", "4150272"),
            ("in_pressure_scale", "0.000024414"),
        ],
    );
    assert_eq!(raw.reads(Sensor::Barometer), [1013.247, 0.0, 0.0]);
}

#[test]
fn a_sensor_the_device_lacks_is_not_available() {
    let fake = Fake::new();
    // Two axes are no accelerometer.
    fake.device(0, &FACE_UP[1..]);
    for sensor in [
        Sensor::Accelerometer,
        Sensor::UserAccelerometer,
        Sensor::Gyroscope,
        Sensor::Magnetometer,
        Sensor::Barometer,
        Sensor::StepCounter,
    ] {
        assert!(find(&fake.places, sensor).is_none());
        assert_eq!(fake.refuses(sensor), SensorError::NotAvailable);
    }
    assert_eq!(fake.refuses(Sensor::HeartRate), SensorError::Unsupported);
    // No folder at all, as in a container.
    fs::remove_dir_all(&fake.root).unwrap();
    assert_eq!(
        fake.refuses(Sensor::Accelerometer),
        SensorError::NotAvailable
    );
}

#[test]
fn gravity_is_the_device_s_to_take_out_when_it_can() {
    let fake = Fake::new();
    let device = fake.device(0, &FACE_UP);
    let estimated = |fake: &Fake| match find(&fake.places, Sensor::UserAccelerometer) {
        Some(Found::Axes {
            without_gravity, ..
        }) => without_gravity,
        other => panic!("{other:?}"),
    };
    assert!(estimated(&fake));
    for (file, text) in [
        ("in_accel_linear_x_raw", "3"),
        ("in_accel_linear_y_raw", "0"),
        ("in_accel_linear_z_raw", "0"),
        ("in_accel_linear_scale", "0.5"),
        ("in_accel_mount_matrix", "0, 1, 0; 1, 0, 0; 0, 0, 1"),
    ] {
        fs::write(device.join(file), text).unwrap();
    }
    assert!(!estimated(&fake));
    assert_eq!(fake.reads(Sensor::UserAccelerometer), [0.0, -1.5, 0.0]);
}

#[test]
fn estimated_gravity_leaves_the_push_and_follows_a_turn() {
    let mut gravity = Gravity::default();
    let mut now = Duration::ZERO;
    let step = Duration::from_millis(20);
    // At rest from the first reading.
    for _ in 0..10 {
        assert_eq!(gravity.taken_out([0.0, 0.0, 9.8], now), [0.0; 3]);
        now += step;
    }
    // A push shows nearly whole.
    let [x, _, z] = gravity.taken_out([5.0, 0.0, 9.8], now);
    assert!((4.5..5.0).contains(&x), "{x}");
    assert!(z.abs() < 1e-9, "{z}");
    // Held upright from now on: half a second in, about a third is left, then nothing.
    let mut left = 0.0;
    for _ in 0..25 {
        now += step;
        left = gravity.taken_out([0.0, 9.8, 0.0], now)[1];
    }
    assert!((3.0..4.5).contains(&left), "{left}");
    for _ in 0..200 {
        now += step;
        left = gravity.taken_out([0.0, 9.8, 0.0], now)[1];
    }
    assert!(left.abs() < 0.01, "{left}");
}

#[test]
fn a_watch_follows_the_sensor_and_stops_when_dropped() {
    let fake = Fake::new();
    let device = fake.device(0, &FACE_UP);
    let (queue, source) = fake.watch(Sensor::Accelerometer, Duration::from_millis(5));
    let first = next(&queue).unwrap();
    assert!((first.z - 9.80665).abs() < 1e-9);
    let second = next(&queue).unwrap();
    assert!(second.timestamp - first.timestamp >= Duration::from_millis(4));
    // Moved into place: a reader never finds half of it.
    fs::write(device.join("new"), "1000\n").unwrap();
    fs::rename(device.join("new"), device.join("in_accel_z_raw")).unwrap();
    while next(&queue).unwrap().z > 0.0 {}

    // The thread holds the queue for as long as it lives.
    drop(source);
    let limit = Instant::now() + Duration::from_secs(10);
    while Arc::strong_count(&queue) > 1 {
        assert!(Instant::now() < limit, "still reading");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_long_interval_does_not_keep_a_dropped_watch() {
    let fake = Fake::new();
    fake.device(0, &FACE_UP);
    let (queue, source) = fake.watch(Sensor::Accelerometer, Duration::from_secs(3600));
    next(&queue).unwrap();
    drop(source);
    let limit = Instant::now() + Duration::from_secs(10);
    while Arc::strong_count(&queue) > 1 {
        assert!(Instant::now() < limit, "still waiting");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn gravity_is_followed_faster_than_the_watch_asks() {
    let fake = Fake::new();
    fake.device(0, &FACE_UP);
    let (queue, _source) = fake.watch(Sensor::UserAccelerometer, Duration::from_secs(3600));
    for _ in 0..3 {
        assert_eq!(next(&queue).unwrap().magnitude(), 0.0);
    }
}

#[test]
fn a_busy_sensor_is_waited_for_and_a_lost_one_ends_the_watch() {
    let fake = Fake::new();
    let device = fake.device(0, &FACE_UP);
    let (queue, _source) = fake.watch(Sensor::Accelerometer, Duration::from_millis(5));
    next(&queue).unwrap();
    // Gone for a moment.
    let file = device.join("in_accel_z_raw");
    let away = device.join("away");
    fs::rename(&file, &away).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    while let Poll::Ready(answer) = queue.poll(Waker::noop()) {
        answer.expect("still watching");
    }
    fs::rename(&away, &file).unwrap();
    next(&queue).expect("back again");
    // Gone for good.
    let lost = Instant::now();
    fs::remove_file(&file).unwrap();
    let error = loop {
        if let Err(error) = next(&queue) {
            break error;
        }
    };
    assert_eq!(error, SensorError::NotAvailable);
    assert!(lost.elapsed() >= PATIENCE - Duration::from_millis(100));
}

#[test]
fn steps_come_when_the_count_changes() {
    let fake = Fake::new();
    let device = fake.device(0, &[("in_steps_input", "41"), ("in_steps_en", "0")]);
    let (queue, _source) = fake.watch(Sensor::StepCounter, Duration::from_millis(5));
    // It was off.
    let switch = fs::read_to_string(device.join("in_steps_en")).unwrap();
    assert_eq!(switch.trim(), "1");
    assert_eq!(next(&queue).unwrap().steps(), 41);
    std::thread::sleep(Duration::from_millis(100));
    assert!(queue.poll(Waker::noop()).is_pending());
    fs::write(device.join("new"), "42\n").unwrap();
    fs::rename(device.join("new"), device.join("in_steps_input")).unwrap();
    assert_eq!(next(&queue).unwrap().steps(), 42);
}

#[test]
fn a_step_counter_only_the_administrator_turns_on_is_refused() {
    let fake = Fake::new();
    let device = fake.device(0, &[("in_steps_input", "0")]);
    let switch = device.join("in_steps_en");
    fs::write(&switch, "0\n").unwrap();
    let mut permissions = fs::metadata(&switch).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&switch, permissions).unwrap();
    if fs::write(&switch, "0\n").is_ok() {
        // Root writes to it all the same.
        return;
    }
    assert_eq!(
        fake.refuses(Sensor::StepCounter),
        SensorError::PermissionDenied
    );
}
