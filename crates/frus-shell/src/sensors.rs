// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **The device's motion sensors** (milestone 901): the accelerometer, the gyroscope, the
//! magnetometer and the barometer, read as they report.
//!
//! ```no_run
//! use frus_shell::sensors::{self, Sensor, SensorWatch};
//!
//! # async fn f() {
//! let mut tilt = sensors::watch(Sensor::Accelerometer).interval(SensorWatch::UI);
//! while let Ok(reading) = tilt.next().await {
//!     // Lying flat, face up: x ≈ 0, y ≈ 0, z ≈ 9.8.
//!     let _ = (reading.x, reading.y, reading.z);
//! }
//! # }
//! ```
//!
//! The axes are the device's own, in its natural orientation (portrait on a phone): **x** points
//! to the right edge, **y** to the top edge, **z** out of the screen, toward the person looking
//! at it. They do not turn with the interface. Every platform's numbers are brought to these
//! axes and to these units:
//!
//! | Sensor | Reads | Unit |
//! | --- | --- | --- |
//! | [`Sensor::Accelerometer`] | the acceleration, gravity included | m/s² |
//! | [`Sensor::UserAccelerometer`] | the acceleration the person gives, gravity taken out | m/s² |
//! | [`Sensor::Gyroscope`] | the rotation around each axis, counter-clockwise positive | rad/s |
//! | [`Sensor::Magnetometer`] | the magnetic field | µT |
//! | [`Sensor::Barometer`] | the air pressure, in `x` ([`Reading::pressure`]) | hPa |
//! | [`Sensor::StepCounter`] | the steps since the device started, in `x` ([`Reading::steps`]) | steps |
//! | [`Sensor::HeartRate`] | the heart rate, in `x` ([`Reading::beats_per_minute`]) | beats/min |
//!
//! A watch starts on its first [`SensorWatch::next`] and the sensor is let go of when it is
//! dropped: a sensor costs battery only while somebody reads it. Readings come no faster than
//! the [`interval`](SensorWatch::interval) asked for; the platform may send them slower. Up to
//! [`QUEUED`] readings wait for a reader, then the oldest go.
//!
//! What each platform does:
//!
//! - **Android**: the `SensorManager`, through the bundled dex, on a thread of its own. No
//!   permission is needed for the motion sensors. An interval under 5 ms is taken as 5 ms
//!   (faster asks for a permission from Android 12). The step counter is the system's
//!   `TYPE_STEP_COUNTER`, behind the physical activity permission from Android 10. The heart
//!   rate is `TYPE_HEART_RATE`, a watch's or a phone's monitor, behind the body sensors
//!   permission; a reading the monitor makes with no contact with the skin is left out.
//! - **Windows**: `Windows.Devices.Sensors`, which tablets and many laptops have. Windows
//!   reports in g and degrees per second, and gravity with the opposite sign; frus converts.
//!   No step counter or heart rate yet ([`SensorError::Unsupported`]).
//! - **The web**: the page's `devicemotion` events for the accelerometers and the gyroscope,
//!   the browser's `Magnetometer` where it has one, no barometer, step counter or heart rate
//!   (browsers give none). The browser sets the pace; the interval only drops readings. Safari asks the
//!   person first, and only from a tap: start the watch from a button's handler there.
//! - **Linux** (milestone 1030): the kernel's own files (IIO), which any program may read, on
//!   the tablets and folding laptops that have the sensors; of two accelerometers, the
//!   screen's. A chip mounted sideways is turned as the kernel, or systemd's list of devices,
//!   says. Where the device takes no gravity out itself, [`Sensor::UserAccelerometer`] is an
//!   estimate: gravity is what the accelerometer reads over the last half second or so. A
//!   sensor that another program keeps for itself ends the watch with
//!   [`SensorError::NotAvailable`] after three seconds. The step counter counts where the
//!   kernel has one; it answers [`SensorError::PermissionDenied`] where only the administrator
//!   may turn it on. No heart rate ([`SensorError::Unsupported`]).
//! - **macOS, iOS**: [`SensorError::Unsupported`] for now.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::time::Duration;

/// A sensor of the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Sensor {
    /// The acceleration of the device, gravity included, in m/s²: lying still, face up, it
    /// reads about 9.8 on z.
    Accelerometer,
    /// The acceleration the person gives the device, gravity taken out, in m/s²: lying still,
    /// it reads about 0 on every axis.
    UserAccelerometer,
    /// How fast the device turns around each axis, in radians per second, counter-clockwise
    /// positive looking down the axis.
    Gyroscope,
    /// The magnetic field around the device, in microtesla: the Earth's, and anything
    /// magnetic nearby.
    Magnetometer,
    /// The air pressure, in hectopascals, in `x`.
    Barometer,
    /// The steps the person took since the device last started, in `x`
    /// ([`Reading::steps`]): the pedometer (milestone 951). A reading comes when the count
    /// changes, and the newest is never dropped for the interval. Android asks for
    /// [`Permission::ActivityRecognition`](crate::Permission::ActivityRecognition) from
    /// Android 10: request it first, or the watch ends with [`SensorError::PermissionDenied`].
    StepCounter,
    /// The person's heart rate, in beats per minute, in `x` ([`Reading::beats_per_minute`]):
    /// a heart rate monitor on the device, as a watch has (milestone 963). A reading comes
    /// when the rate changes, and the newest is never dropped for the interval. Android asks
    /// for [`Permission::BodySensors`](crate::Permission::BodySensors): request it first, or
    /// the watch ends with [`SensorError::PermissionDenied`]. Most phones have no monitor:
    /// [`is_available`] says.
    HeartRate,
}

/// One report of a sensor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// Along the device's x axis (toward its right edge), or the pressure for the barometer.
    pub x: f64,
    /// Along the device's y axis (toward its top edge); 0 for the barometer.
    pub y: f64,
    /// Along the device's z axis (out of the screen); 0 for the barometer.
    pub z: f64,
    /// When the sensor measured it, on the sensor's own clock: only the time between two
    /// readings of one watch means anything.
    pub timestamp: Duration,
}

impl Reading {
    /// The barometer's pressure, in hectopascals: `x`.
    pub fn pressure(&self) -> f64 {
        self.x
    }

    /// The step counter's count, since the device last started: `x`, as a whole number. The
    /// steps taken while a page watched are the difference between two readings.
    pub fn steps(&self) -> u64 {
        self.x.max(0.0).round() as u64
    }

    /// The heart rate monitor's rate, in beats per minute: `x`.
    pub fn beats_per_minute(&self) -> f64 {
        self.x
    }

    /// The length of the vector, `√(x² + y² + z²)`: about 9.8 for an accelerometer at rest.
    pub fn magnitude(&self) -> f64 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
}

/// Why no reading came.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SensorError {
    /// The device has no such sensor.
    NotAvailable,
    /// The person, or the browser, refused the motion sensors, the physical activity the step
    /// counter needs, or the body sensors the heart rate needs.
    PermissionDenied,
    /// This platform gives no sensor to frus applications (yet).
    Unsupported,
}

impl fmt::Display for SensorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SensorError::NotAvailable => "the device has no such sensor",
            SensorError::PermissionDenied => "the permission the sensor needs was refused",
            SensorError::Unsupported => "this platform gives no sensor",
        })
    }
}

impl std::error::Error for SensorError {}

/// How many readings wait for a reader before the oldest go.
pub const QUEUED: usize = 128;

/// Whether the device has `sensor`. On the web it says whether the browser has the events,
/// not whether the device has the hardware: a desktop browser says yes and sends nothing.
pub fn is_available(sensor: Sensor) -> bool {
    platform::available(sensor)
}

/// Watches `sensor`, every [`SensorWatch::NORMAL`] unless [`SensorWatch::interval`] says
/// otherwise. Nothing is read until the first [`SensorWatch::next`].
pub fn watch(sensor: Sensor) -> SensorWatch {
    SensorWatch {
        sensor,
        interval: SensorWatch::NORMAL,
        queue: Arc::new(Queue::default()),
        source: None,
    }
}

/// A sensor's readings as they come, from [`watch`]. Dropping it lets the sensor go.
pub struct SensorWatch {
    sensor: Sensor,
    interval: Duration,
    queue: Arc<Queue>,
    /// The platform's subscription, from the first read on.
    source: Option<Result<platform::Source, SensorError>>,
}

impl fmt::Debug for SensorWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SensorWatch")
            .field("sensor", &self.sensor)
            .field("interval", &self.interval)
            .finish_non_exhaustive()
    }
}

impl SensorWatch {
    /// Five readings a second: enough to know how the device is held.
    pub const NORMAL: Duration = Duration::from_millis(200);
    /// About fifteen a second: an interface following the device.
    pub const UI: Duration = Duration::from_micros(66_667);
    /// Fifty a second: a game steered by tilting.
    pub const GAME: Duration = Duration::from_millis(20);

    /// How often a reading should come, at most. Taken into account when the watch starts, on
    /// the first [`next`](Self::next).
    pub fn interval(mut self, interval: Duration) -> Self {
        self.interval = interval;
        self
    }

    /// The sensor this watch reads.
    pub fn sensor(&self) -> Sensor {
        self.sensor
    }

    /// The next reading: waits until the sensor reports. Starts the sensor the first time.
    pub async fn next(&mut self) -> Result<Reading, SensorError> {
        if self.source.is_none() {
            // A count or a rate reports when it changes: dropping one for the pace could lose
            // the last.
            let pace = if matches!(self.sensor, Sensor::StepCounter | Sensor::HeartRate) {
                Duration::ZERO
            } else {
                self.interval
            };
            self.queue.set_interval(pace);
            self.source = Some(platform::Source::start(
                self.sensor,
                self.interval,
                self.queue.clone(),
            ));
        }
        if let Some(Err(error)) = &self.source {
            return Err(*error);
        }
        let queue = self.queue.clone();
        std::future::poll_fn(move |cx| queue.poll(cx.waker())).await
    }
}

/// Where a platform leaves readings for the watch, from any thread.
#[derive(Default)]
pub(crate) struct Queue {
    state: Mutex<QueueState>,
}

#[derive(Default)]
struct QueueState {
    readings: VecDeque<Reading>,
    waker: Option<Waker>,
    /// What ends the watch, once the platform says so.
    ended: Option<SensorError>,
    /// The fewest time between two readings kept.
    interval: Duration,
    /// When the last reading kept was measured.
    #[cfg_attr(target_vendor = "apple", allow(dead_code))]
    last: Option<Duration>,
}

impl Queue {
    fn lock(&self) -> std::sync::MutexGuard<'_, QueueState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set_interval(&self, interval: Duration) {
        self.lock().interval = interval;
    }

    /// A reading from the platform: kept unless it comes sooner than the interval allows (with
    /// a tenth of slack, as platforms deliver a little early as often as late).
    #[cfg_attr(all(target_vendor = "apple", not(test)), allow(dead_code))]
    pub(crate) fn push(&self, reading: Reading) {
        let mut state = self.lock();
        if let Some(last) = state.last {
            let since = reading.timestamp.saturating_sub(last);
            // A clock going back (a new source) starts afresh.
            if reading.timestamp >= last && since < state.interval.mul_f64(0.9) {
                return;
            }
        }
        state.last = Some(reading.timestamp);
        if state.readings.len() == QUEUED {
            state.readings.pop_front();
        }
        state.readings.push_back(reading);
        if let Some(waker) = state.waker.take() {
            waker.wake();
        }
    }

    /// The platform will send nothing more.
    #[cfg_attr(any(android, windows, target_vendor = "apple"), allow(dead_code))]
    pub(crate) fn end(&self, error: SensorError) {
        let mut state = self.lock();
        state.ended = Some(error);
        if let Some(waker) = state.waker.take() {
            waker.wake();
        }
    }

    fn poll(&self, waker: &Waker) -> Poll<Result<Reading, SensorError>> {
        let mut state = self.lock();
        if let Some(reading) = state.readings.pop_front() {
            return Poll::Ready(Ok(reading));
        }
        if let Some(error) = state.ended {
            return Poll::Ready(Err(error));
        }
        state.waker = Some(waker.clone());
        Poll::Pending
    }
}

/// The platforms without sensors in frus.
#[cfg(target_vendor = "apple")]
mod platform {
    use std::sync::Arc;
    use std::time::Duration;

    use super::{Queue, Sensor, SensorError};

    pub(super) fn available(_sensor: Sensor) -> bool {
        false
    }

    pub(super) struct Source;

    impl Source {
        pub(super) fn start(
            _sensor: Sensor,
            _interval: Duration,
            _queue: Arc<Queue>,
        ) -> Result<Self, SensorError> {
            Err(SensorError::Unsupported)
        }
    }
}

#[cfg(android)]
mod platform {
    pub(super) use crate::android_sensors::{available, Source};
}

/// Linux: the kernel's files.
#[cfg(all(unix, desktop, not(target_os = "macos")))]
#[path = "sensors_linux.rs"]
mod platform;

/// Windows: `Windows.Devices.Sensors`.
#[cfg(windows)]
mod platform {
    use std::sync::Arc;
    use std::time::Duration;

    use windows::core::Ref;
    use windows::Devices::Sensors::{
        Accelerometer, AccelerometerReadingChangedEventArgs, AccelerometerReadingType, Barometer,
        BarometerReadingChangedEventArgs, Gyrometer, GyrometerReadingChangedEventArgs,
        Magnetometer, MagnetometerReadingChangedEventArgs,
    };
    use windows::Foundation::{DateTime, TypedEventHandler};

    use super::{Queue, Reading, Sensor, SensorError};

    /// Standard gravity: Windows's accelerometers report in g.
    const G: f64 = 9.806_65;

    /// WinRT needs an apartment on the calling thread. The interface's thread has one already
    /// (that answer is an error, and harmless); a bare thread joins the shared one.
    fn join_apartment() {
        use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
        // SAFETY: initialising the thread's apartment has no precondition; a thread already in
        // one answers an error, which is ignored.
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    }

    fn accelerometer(kind: AccelerometerReadingType) -> Option<Accelerometer> {
        Accelerometer::GetDefaultWithAccelerometerReadingType(kind).ok()
    }

    pub(super) fn available(sensor: Sensor) -> bool {
        join_apartment();
        match sensor {
            Sensor::Accelerometer => accelerometer(AccelerometerReadingType::Standard).is_some(),
            Sensor::UserAccelerometer => accelerometer(AccelerometerReadingType::Linear).is_some(),
            Sensor::Gyroscope => Gyrometer::GetDefault().is_ok(),
            Sensor::Magnetometer => Magnetometer::GetDefault().is_ok(),
            Sensor::Barometer => Barometer::GetDefault().is_ok(),
            Sensor::StepCounter | Sensor::HeartRate => false,
        }
    }

    /// A `DateTime` (100 ns ticks since 1601) as a duration.
    fn ticks(time: DateTime) -> Duration {
        Duration::from_nanos((time.universal_time.max(0) as u64).saturating_mul(100))
    }

    /// The report interval Windows is asked for: the one wanted, in milliseconds, but no
    /// shorter than the sensor allows.
    fn report_interval(wanted: Duration, minimum: windows::core::Result<u32>) -> u32 {
        let wanted = u32::try_from(wanted.as_millis()).unwrap_or(u32::MAX).max(1);
        wanted.max(minimum.unwrap_or(0))
    }

    /// One subscription; dropping it unsubscribes and gives the sensor its default pace back.
    pub(super) struct Source {
        stop: Option<Box<dyn FnOnce() + Send>>,
    }

    impl Drop for Source {
        fn drop(&mut self) {
            if let Some(stop) = self.stop.take() {
                stop();
            }
        }
    }

    impl Source {
        pub(super) fn start(
            sensor: Sensor,
            interval: Duration,
            queue: Arc<Queue>,
        ) -> Result<Self, SensorError> {
            join_apartment();
            let stop: Box<dyn FnOnce() + Send> = match sensor {
                Sensor::StepCounter | Sensor::HeartRate => return Err(SensorError::Unsupported),
                Sensor::Accelerometer | Sensor::UserAccelerometer => {
                    let kind = if sensor == Sensor::Accelerometer {
                        AccelerometerReadingType::Standard
                    } else {
                        AccelerometerReadingType::Linear
                    };
                    let device = accelerometer(kind).ok_or(SensorError::NotAvailable)?;
                    let _ = device.SetReportInterval(report_interval(
                        interval,
                        device.MinimumReportInterval(),
                    ));
                    let handler = TypedEventHandler::new(
                        move |_: Ref<Accelerometer>, args: Ref<AccelerometerReadingChangedEventArgs>| {
                            let reading = args.ok()?.Reading()?;
                            // Windows reports gravity pointing down, the other platforms the
                            // reaction to it: lying face up, Windows says z = -1 g.
                            queue.push(Reading {
                                x: -reading.AccelerationX()? * G,
                                y: -reading.AccelerationY()? * G,
                                z: -reading.AccelerationZ()? * G,
                                timestamp: ticks(reading.Timestamp()?),
                            });
                            Ok(())
                        },
                    );
                    let token = device
                        .ReadingChanged(&handler)
                        .map_err(|_| SensorError::NotAvailable)?;
                    Box::new(move || {
                        let _ = device.RemoveReadingChanged(token);
                        let _ = device.SetReportInterval(0);
                    })
                }
                Sensor::Gyroscope => {
                    let device = Gyrometer::GetDefault().map_err(|_| SensorError::NotAvailable)?;
                    let _ = device.SetReportInterval(report_interval(
                        interval,
                        device.MinimumReportInterval(),
                    ));
                    let handler = TypedEventHandler::new(
                        move |_: Ref<Gyrometer>, args: Ref<GyrometerReadingChangedEventArgs>| {
                            let reading = args.ok()?.Reading()?;
                            queue.push(Reading {
                                x: reading.AngularVelocityX()?.to_radians(),
                                y: reading.AngularVelocityY()?.to_radians(),
                                z: reading.AngularVelocityZ()?.to_radians(),
                                timestamp: ticks(reading.Timestamp()?),
                            });
                            Ok(())
                        },
                    );
                    let token = device
                        .ReadingChanged(&handler)
                        .map_err(|_| SensorError::NotAvailable)?;
                    Box::new(move || {
                        let _ = device.RemoveReadingChanged(token);
                        let _ = device.SetReportInterval(0);
                    })
                }
                Sensor::Magnetometer => {
                    let device =
                        Magnetometer::GetDefault().map_err(|_| SensorError::NotAvailable)?;
                    let _ = device.SetReportInterval(report_interval(
                        interval,
                        device.MinimumReportInterval(),
                    ));
                    let handler = TypedEventHandler::new(
                        move |_: Ref<Magnetometer>, args: Ref<MagnetometerReadingChangedEventArgs>| {
                            let reading = args.ok()?.Reading()?;
                            queue.push(Reading {
                                x: f64::from(reading.MagneticFieldX()?),
                                y: f64::from(reading.MagneticFieldY()?),
                                z: f64::from(reading.MagneticFieldZ()?),
                                timestamp: ticks(reading.Timestamp()?),
                            });
                            Ok(())
                        },
                    );
                    let token = device
                        .ReadingChanged(&handler)
                        .map_err(|_| SensorError::NotAvailable)?;
                    Box::new(move || {
                        let _ = device.RemoveReadingChanged(token);
                        let _ = device.SetReportInterval(0);
                    })
                }
                Sensor::Barometer => {
                    let device = Barometer::GetDefault().map_err(|_| SensorError::NotAvailable)?;
                    let _ = device.SetReportInterval(report_interval(
                        interval,
                        device.MinimumReportInterval(),
                    ));
                    let handler = TypedEventHandler::new(
                        move |_: Ref<Barometer>, args: Ref<BarometerReadingChangedEventArgs>| {
                            let reading = args.ok()?.Reading()?;
                            queue.push(Reading {
                                x: reading.StationPressureInHectopascals()?,
                                y: 0.0,
                                z: 0.0,
                                timestamp: ticks(reading.Timestamp()?),
                            });
                            Ok(())
                        },
                    );
                    let token = device
                        .ReadingChanged(&handler)
                        .map_err(|_| SensorError::NotAvailable)?;
                    Box::new(move || {
                        let _ = device.RemoveReadingChanged(token);
                        let _ = device.SetReportInterval(0);
                    })
                }
            };
            Ok(Source { stop: Some(stop) })
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_interval_asked_is_never_under_the_sensors_minimum() {
            assert_eq!(report_interval(Duration::from_millis(200), Ok(16)), 200);
            assert_eq!(report_interval(Duration::from_millis(2), Ok(16)), 16);
            assert_eq!(report_interval(Duration::ZERO, Ok(0)), 1);
            assert_eq!(
                report_interval(
                    Duration::from_millis(20),
                    Err(windows::core::Error::empty())
                ),
                20
            );
        }

        #[test]
        fn ticks_are_hundreds_of_nanoseconds() {
            let time = DateTime {
                universal_time: 12_345,
            };
            assert_eq!(ticks(time), Duration::from_nanos(1_234_500));
            assert_eq!(ticks(DateTime { universal_time: -5 }), Duration::ZERO);
        }
    }
}

/// The web: `devicemotion` events, and the Generic Sensor API's `Magnetometer`.
#[cfg(web)]
mod platform {
    use std::sync::Arc;
    use std::time::Duration;

    use js_sys::{Array, Function, Object, Promise, Reflect};
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    use super::{Queue, Reading, Sensor, SensorError};

    fn get(target: &JsValue, key: &str) -> Option<JsValue> {
        Reflect::get(target, &JsValue::from_str(key))
            .ok()
            .filter(|value| !value.is_undefined() && !value.is_null())
    }

    fn call(target: &JsValue, method: &str, args: &[JsValue]) -> Option<JsValue> {
        let function: Function = get(target, method)?.dyn_into().ok()?;
        function
            .apply(target, &args.iter().cloned().collect::<Array>())
            .ok()
    }

    fn number(target: &JsValue, key: &str) -> Option<f64> {
        get(target, key)
            .and_then(|value| value.as_f64())
            .filter(|value| value.is_finite())
    }

    pub(super) fn available(sensor: Sensor) -> bool {
        let global = js_sys::global();
        match sensor {
            Sensor::Accelerometer | Sensor::UserAccelerometer | Sensor::Gyroscope => {
                get(&global, "DeviceMotionEvent").is_some()
            }
            Sensor::Magnetometer => get(&global, "Magnetometer").is_some(),
            Sensor::Barometer | Sensor::StepCounter | Sensor::HeartRate => false,
        }
    }

    /// A `devicemotion` event as a reading of `sensor`, or `None` when the event carries
    /// nothing for it (a desktop browser's empty events).
    fn from_motion(sensor: Sensor, event: &JsValue) -> Option<Reading> {
        let timestamp = Duration::from_secs_f64(number(event, "timeStamp")?.max(0.0) / 1000.0);
        let reading = |source: JsValue, keys: [&str; 3], scale: f64| {
            Some(Reading {
                x: number(&source, keys[0])? * scale,
                y: number(&source, keys[1])? * scale,
                z: number(&source, keys[2])? * scale,
                timestamp,
            })
        };
        match sensor {
            Sensor::Accelerometer => reading(
                get(event, "accelerationIncludingGravity")?,
                ["x", "y", "z"],
                1.0,
            ),
            Sensor::UserAccelerometer => reading(get(event, "acceleration")?, ["x", "y", "z"], 1.0),
            // `rotationRate` is in degrees per second, its alpha around z, beta around x and
            // gamma around y.
            Sensor::Gyroscope => reading(
                get(event, "rotationRate")?,
                ["beta", "gamma", "alpha"],
                std::f64::consts::PI / 180.0,
            ),
            Sensor::Magnetometer | Sensor::Barometer | Sensor::StepCounter | Sensor::HeartRate => {
                None
            }
        }
    }

    type Callback = Closure<dyn FnMut(JsValue)>;

    pub(super) struct Source {
        /// The `Magnetometer` object, or the window for `devicemotion`.
        target: JsValue,
        event: &'static str,
        callback: Callback,
        _others: Vec<Callback>,
    }

    impl Drop for Source {
        fn drop(&mut self) {
            let _ = call(
                &self.target,
                "removeEventListener",
                &[self.event.into(), self.callback.as_ref().clone()],
            );
            if self.event == "reading" {
                let _ = call(&self.target, "stop", &[]);
            }
        }
    }

    impl Source {
        pub(super) fn start(
            sensor: Sensor,
            interval: Duration,
            queue: Arc<Queue>,
        ) -> Result<Self, SensorError> {
            if matches!(sensor, Sensor::StepCounter | Sensor::HeartRate) {
                // Browsers give pages no step counter and no heart rate.
                return Err(SensorError::Unsupported);
            }
            if !available(sensor) {
                return Err(SensorError::NotAvailable);
            }
            let global = js_sys::global();
            if sensor == Sensor::Magnetometer {
                return magnetometer(&global, interval, queue);
            }
            // Safari asks the person, and only from a tap: the question has to be put now,
            // while the handler that started the watch runs.
            if let Some(motion) = get(&global, "DeviceMotionEvent") {
                if let Some(asked) = call(&motion, "requestPermission", &[]) {
                    let queue = queue.clone();
                    wasm_bindgen_futures::spawn_local(async move {
                        let answer = JsFuture::from(Promise::from(asked)).await;
                        if answer.ok().and_then(|value| value.as_string()).as_deref()
                            != Some("granted")
                        {
                            queue.end(SensorError::PermissionDenied);
                        }
                    });
                }
            }
            let callback = Closure::<dyn FnMut(JsValue)>::new(move |event: JsValue| {
                if let Some(reading) = from_motion(sensor, &event) {
                    queue.push(reading);
                }
            });
            call(
                &global,
                "addEventListener",
                &["devicemotion".into(), callback.as_ref().clone()],
            )
            .ok_or(SensorError::Unsupported)?;
            Ok(Source {
                target: global.into(),
                event: "devicemotion",
                callback,
                _others: Vec::new(),
            })
        }
    }

    /// The Generic Sensor API's `Magnetometer`, where the browser has it.
    fn magnetometer(
        global: &JsValue,
        interval: Duration,
        queue: Arc<Queue>,
    ) -> Result<Source, SensorError> {
        let class: Function = get(global, "Magnetometer")
            .and_then(|class| class.dyn_into().ok())
            .ok_or(SensorError::NotAvailable)?;
        let options = Object::new();
        let frequency = 1.0 / interval.as_secs_f64().max(0.001);
        let _ = Reflect::set(&options, &"frequency".into(), &JsValue::from_f64(frequency));
        let sensor = Reflect::construct(&class, &Array::of1(&options))
            .map_err(|_| SensorError::PermissionDenied)?;
        let target = sensor.clone();
        let reading_queue = queue.clone();
        let callback = Closure::<dyn FnMut(JsValue)>::new(move |_event: JsValue| {
            let read = || {
                Some(Reading {
                    x: number(&target, "x")?,
                    y: number(&target, "y")?,
                    z: number(&target, "z")?,
                    timestamp: Duration::from_secs_f64(
                        number(&target, "timestamp")?.max(0.0) / 1000.0,
                    ),
                })
            };
            if let Some(reading) = read() {
                reading_queue.push(reading);
            }
        });
        // A refusal or a missing sensor arrives as an `error` event.
        let failed = Closure::<dyn FnMut(JsValue)>::new(move |event: JsValue| {
            let name = get(&event, "error")
                .and_then(|error| get(&error, "name"))
                .and_then(|name| name.as_string());
            queue.end(if name.as_deref() == Some("NotAllowedError") {
                SensorError::PermissionDenied
            } else {
                SensorError::NotAvailable
            });
        });
        let _ = call(
            &sensor,
            "addEventListener",
            &["reading".into(), callback.as_ref().clone()],
        );
        let _ = call(
            &sensor,
            "addEventListener",
            &["error".into(), failed.as_ref().clone()],
        );
        let _ = call(&sensor, "start", &[]);
        Ok(Source {
            target: sensor,
            event: "reading",
            callback,
            _others: vec![failed],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::Wake;

    fn at(millis: u64) -> Reading {
        Reading {
            x: millis as f64,
            y: 0.0,
            z: 0.0,
            timestamp: Duration::from_millis(millis),
        }
    }

    struct Count(AtomicUsize);

    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn drain(queue: &Queue) -> Vec<f64> {
        let waker = Waker::noop();
        let mut out = Vec::new();
        while let Poll::Ready(Ok(reading)) = queue.poll(waker) {
            out.push(reading.x);
        }
        out
    }

    #[test]
    fn readings_sooner_than_the_interval_are_dropped() {
        let queue = Queue::default();
        queue.set_interval(Duration::from_millis(100));
        for millis in [0, 50, 95, 100, 189, 200, 260, 400] {
            queue.push(at(millis));
        }
        // 95 is within the tenth of slack; 189 is 94 after 95.
        assert_eq!(drain(&queue), vec![0.0, 95.0, 189.0, 400.0]);
    }

    #[test]
    fn a_clock_going_back_starts_afresh() {
        let queue = Queue::default();
        queue.set_interval(Duration::from_millis(100));
        queue.push(at(1_000));
        queue.push(at(10));
        assert_eq!(drain(&queue), vec![1_000.0, 10.0]);
    }

    #[test]
    fn a_full_queue_lets_the_oldest_go() {
        let queue = Queue::default();
        for millis in 0..(QUEUED as u64 + 3) {
            queue.push(at(millis));
        }
        let kept = drain(&queue);
        assert_eq!(kept.len(), QUEUED);
        assert_eq!(kept[0], 3.0);
    }

    #[test]
    fn a_waiting_reader_is_woken_by_a_reading_and_by_the_end() {
        let queue = Queue::default();
        let count = Arc::new(Count(AtomicUsize::new(0)));
        let waker = Waker::from(count.clone());
        assert!(queue.poll(&waker).is_pending());
        queue.push(at(0));
        assert_eq!(count.0.load(Ordering::Relaxed), 1);
        assert_eq!(queue.poll(&waker), Poll::Ready(Ok(at(0))));
        assert!(queue.poll(&waker).is_pending());
        queue.end(SensorError::PermissionDenied);
        assert_eq!(count.0.load(Ordering::Relaxed), 2);
        assert_eq!(
            queue.poll(&waker),
            Poll::Ready(Err(SensorError::PermissionDenied))
        );
    }

    #[test]
    fn a_reading_knows_its_length_and_pressure() {
        let reading = Reading {
            x: 3.0,
            y: 4.0,
            z: 12.0,
            timestamp: Duration::ZERO,
        };
        assert_eq!(reading.magnitude(), 13.0);
        assert_eq!(reading.pressure(), 3.0);
    }

    #[test]
    fn a_step_count_is_a_whole_number() {
        let count = |x| Reading {
            x,
            y: 0.0,
            z: 0.0,
            timestamp: Duration::ZERO,
        };
        assert_eq!(count(1234.0).steps(), 1234);
        assert_eq!(count(1233.6).steps(), 1234, "Android sends a float");
        assert_eq!(count(-1.0).steps(), 0);
    }

    #[test]
    fn a_heart_rate_reads_in_beats_per_minute() {
        let reading = Reading {
            x: 72.0,
            y: 0.0,
            z: 0.0,
            timestamp: Duration::ZERO,
        };
        assert_eq!(reading.beats_per_minute(), 72.0);
    }

    #[test]
    fn a_step_count_is_never_dropped_for_the_pace() {
        // What `next` sets for the step counter: every change is kept, even the last of a
        // burst that comes sooner than the interval.
        let queue = Queue::default();
        queue.set_interval(Duration::ZERO);
        for millis in [0, 1, 2] {
            queue.push(at(millis));
        }
        assert_eq!(drain(&queue), vec![0.0, 1.0, 2.0]);
    }

    #[cfg(target_vendor = "apple")]
    #[test]
    fn a_platform_without_sensors_says_so() {
        let mut watch = watch(Sensor::StepCounter);
        assert_eq!(
            futures_lite_block_on(watch.next()),
            Err(SensorError::Unsupported)
        );
        assert!(!is_available(Sensor::StepCounter));
        let mut heart = super::watch(Sensor::HeartRate);
        assert_eq!(
            futures_lite_block_on(heart.next()),
            Err(SensorError::Unsupported)
        );
    }

    /// A minimal executor for a future that is ready at once.
    #[cfg(target_vendor = "apple")]
    fn futures_lite_block_on<F: std::future::Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut cx = std::task::Context::from_waker(Waker::noop());
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(output) => output,
            Poll::Pending => panic!("not ready at once"),
        }
    }

    #[test]
    fn a_watch_keeps_its_interval_until_it_starts() {
        let watch = watch(Sensor::Gyroscope).interval(SensorWatch::GAME);
        assert_eq!(watch.sensor(), Sensor::Gyroscope);
        assert_eq!(watch.interval, Duration::from_millis(20));
        assert!(watch.source.is_none());
    }

    #[test]
    fn errors_say_what_happened() {
        for error in [
            SensorError::NotAvailable,
            SensorError::PermissionDenied,
            SensorError::Unsupported,
        ] {
            assert!(!error.to_string().is_empty());
        }
    }
}
