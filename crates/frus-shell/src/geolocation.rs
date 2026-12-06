// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Where the device is** (milestone 896): the position once with [`current_position`], or as
//! it changes with [`watch_position`].
//!
//! Reading the position does not ask for the permission: ask first with
//! [`Permission::Location`](crate::Permission::Location)'s `request`, and a read without it
//! answers [`LocationError::PermissionDenied`]. That keeps the moment the person is asked in the
//! application's hands — after it has explained why, for instance.
//!
//! ```no_run
//! use frus_shell::geolocation::{current_position, LocationError};
//! use frus_shell::Permission;
//!
//! async fn where_am_i() -> Result<(f64, f64), LocationError> {
//!     Permission::Location.request().await;
//!     let position = current_position().await?;
//!     Ok((position.latitude, position.longitude))
//! }
//! ```
//!
//! On Android the satellite and the network providers are listened to together, and a read
//! that hears nothing fresh within 15 seconds settles for the newest fix a provider still holds.
//! The application's manifest must name `ACCESS_FINE_LOCATION` and `ACCESS_COARSE_LOCATION`. On
//! the Web it is the browser's `navigator.geolocation`, on a secure page only. The desktops and
//! iOS answer [`LocationError::Unsupported`] for now.

use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A position of the device, as the platform reported it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    /// Degrees north of the equator, from -90 to 90.
    pub latitude: f64,
    /// Degrees east of Greenwich, from -180 to 180.
    pub longitude: f64,
    /// How far off the position may be, in metres: the radius of the circle the device is in,
    /// with about 68% confidence.
    pub accuracy: f64,
    /// Metres above the reference ellipsoid, when the platform knows it.
    pub altitude: Option<f64>,
    /// Metres per second over the ground, when the platform knows it.
    pub speed: Option<f64>,
    /// Degrees clockwise from true north the device is moving toward, when the platform knows
    /// it.
    pub heading: Option<f64>,
    /// When the position was measured.
    pub timestamp: SystemTime,
}

/// Why no position came.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LocationError {
    /// The application may not know where the device is: ask with
    /// [`Permission::Location`](crate::Permission::Location) first.
    PermissionDenied,
    /// The person turned the device's location off.
    ServiceDisabled,
    /// No position came in time.
    Timeout,
    /// The platform could not tell where the device is.
    Unavailable,
    /// This platform gives no position to frus applications.
    Unsupported,
}

impl fmt::Display for LocationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            LocationError::PermissionDenied => "the location permission is not granted",
            LocationError::ServiceDisabled => "the device's location is turned off",
            LocationError::Timeout => "no position came in time",
            LocationError::Unavailable => "the position could not be determined",
            LocationError::Unsupported => "this platform gives no position",
        })
    }
}

impl std::error::Error for LocationError {}

/// The position now.
pub async fn current_position() -> Result<Position, LocationError> {
    #[cfg(android)]
    {
        crate::android_location::current_position().await
    }
    #[cfg(web)]
    {
        web::current_position().await
    }
    #[cfg(not(any(android, web)))]
    {
        Err(LocationError::Unsupported)
    }
}

/// Watches the position: each [`PositionWatch::next`] answers the next new one. The platform
/// keeps reporting until the watch is dropped.
pub fn watch_position() -> PositionWatch {
    PositionWatch {
        #[cfg(android)]
        inner: crate::android_location::Watch::start(),
        #[cfg(web)]
        inner: web::Watch::start(),
    }
}

/// The positions as they change, from [`watch_position`]. Dropping it stops them.
pub struct PositionWatch {
    #[cfg(android)]
    inner: crate::android_location::Watch,
    #[cfg(web)]
    inner: web::Watch,
}

impl fmt::Debug for PositionWatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PositionWatch").finish_non_exhaustive()
    }
}

impl PositionWatch {
    /// The next position the platform reports, a new one each time: waits until there is one.
    /// Positions reported while nobody was waiting are not queued; the freshest one is kept.
    pub async fn next(&mut self) -> Result<Position, LocationError> {
        #[cfg(any(android, web))]
        {
            self.inner.next().await
        }
        #[cfg(not(any(android, web)))]
        {
            Err(LocationError::Unsupported)
        }
    }
}

/// How many numbers the Android bridge sends for a fix.
#[cfg_attr(not(android), allow(dead_code))]
pub(crate) const FIX_LEN: usize = 10;

/// A fix as the Android bridge sends it: latitude, longitude, accuracy, altitude, speed,
/// bearing, time in milliseconds since the epoch, then whether the altitude, the speed and the
/// bearing are known (1 or 0). `None` for anything else.
#[cfg_attr(not(android), allow(dead_code))]
pub(crate) fn from_fix(fix: &[f64]) -> Option<Position> {
    let [latitude, longitude, accuracy, altitude, speed, bearing, time, has_altitude, has_speed, has_bearing] =
        *fix
    else {
        return None;
    };
    if !latitude.is_finite() || !longitude.is_finite() || !time.is_finite() || time < 0.0 {
        return None;
    }
    let known = |flag: f64, value: f64| (flag != 0.0 && value.is_finite()).then_some(value);
    Some(Position {
        latitude,
        longitude,
        accuracy,
        altitude: known(has_altitude, altitude),
        speed: known(has_speed, speed),
        heading: known(has_bearing, bearing),
        timestamp: UNIX_EPOCH + Duration::from_millis(time as u64),
    })
}

/// When `position` was measured, in milliseconds since the epoch.
#[cfg_attr(not(android), allow(dead_code))]
pub(crate) fn millis(position: &Position) -> f64 {
    position
        .timestamp
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_millis() as f64)
}

/// The browser's `navigator.geolocation`, through `js_sys::Reflect` like the permissions.
#[cfg(web)]
mod web {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::task::{Poll, Waker};
    use std::time::{Duration, UNIX_EPOCH};

    use js_sys::{Array, Function, Object, Promise, Reflect};
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    use super::{LocationError, Position};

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

    /// `navigator.geolocation`, on a page allowed to use it.
    fn geolocation() -> Result<JsValue, LocationError> {
        let secure = get(&js_sys::global(), "isSecureContext")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        if !secure {
            return Err(LocationError::Unsupported);
        }
        get(&js_sys::global(), "navigator")
            .and_then(|navigator| get(&navigator, "geolocation"))
            .ok_or(LocationError::Unsupported)
    }

    /// The best position the browser can give, fresh, within 15 seconds.
    fn options() -> JsValue {
        let options = Object::new();
        let _ = Reflect::set(&options, &"enableHighAccuracy".into(), &JsValue::TRUE);
        let _ = Reflect::set(&options, &"timeout".into(), &JsValue::from_f64(15_000.0));
        let _ = Reflect::set(&options, &"maximumAge".into(), &JsValue::from_f64(0.0));
        options.into()
    }

    fn number(target: &JsValue, key: &str) -> Option<f64> {
        get(target, key)
            .and_then(|value| value.as_f64())
            .filter(|value| value.is_finite())
    }

    fn to_position(value: &JsValue) -> Option<Position> {
        let coords = get(value, "coords")?;
        let time = number(value, "timestamp").unwrap_or(0.0).max(0.0);
        Some(Position {
            latitude: number(&coords, "latitude")?,
            longitude: number(&coords, "longitude")?,
            accuracy: number(&coords, "accuracy").unwrap_or(f64::INFINITY),
            altitude: number(&coords, "altitude"),
            speed: number(&coords, "speed"),
            heading: number(&coords, "heading"),
            timestamp: UNIX_EPOCH + Duration::from_millis(time as u64),
        })
    }

    /// `GeolocationPositionError`'s code: 1 denied, 2 unavailable, 3 timed out.
    fn to_error(value: &JsValue) -> LocationError {
        match number(value, "code") {
            Some(1.0) => LocationError::PermissionDenied,
            Some(3.0) => LocationError::Timeout,
            _ => LocationError::Unavailable,
        }
    }

    pub(super) async fn current_position() -> Result<Position, LocationError> {
        let geolocation = geolocation()?;
        let mut ask = |resolve: Function, reject: Function| {
            let _ = call(
                &geolocation,
                "getCurrentPosition",
                &[resolve.into(), reject.into(), options()],
            );
        };
        match JsFuture::from(Promise::new(&mut ask)).await {
            Ok(value) => to_position(&value).ok_or(LocationError::Unavailable),
            Err(error) => Err(to_error(&error)),
        }
    }

    #[derive(Default)]
    struct Slot {
        /// The freshest report nobody has read yet.
        pending: Option<Result<Position, LocationError>>,
        waker: Option<Waker>,
    }

    type Callback = Closure<dyn FnMut(JsValue)>;

    pub(super) struct Watch {
        /// What `watchPosition` answered, for `clearWatch`.
        id: Option<JsValue>,
        slot: Rc<RefCell<Slot>>,
        /// Kept alive for as long as the browser may call them.
        _callbacks: Option<(Callback, Callback)>,
        /// Why the watch could not start, answered by every read.
        failed: Option<LocationError>,
    }

    impl Watch {
        pub(super) fn start() -> Self {
            let slot = Rc::new(RefCell::new(Slot::default()));
            let geolocation = match geolocation() {
                Ok(geolocation) => geolocation,
                Err(error) => {
                    return Watch {
                        id: None,
                        slot,
                        _callbacks: None,
                        failed: Some(error),
                    }
                }
            };
            let report =
                |slot: Rc<RefCell<Slot>>, read: fn(&JsValue) -> Result<Position, LocationError>| {
                    Closure::<dyn FnMut(JsValue)>::new(move |value: JsValue| {
                        let mut slot = slot.borrow_mut();
                        slot.pending = Some(read(&value));
                        if let Some(waker) = slot.waker.take() {
                            waker.wake();
                        }
                    })
                };
            let found = report(slot.clone(), |value| {
                to_position(value).ok_or(LocationError::Unavailable)
            });
            let failed = report(slot.clone(), |value| Err(to_error(value)));
            let id = call(
                &geolocation,
                "watchPosition",
                &[found.as_ref().clone(), failed.as_ref().clone(), options()],
            );
            Watch {
                failed: id.is_none().then_some(LocationError::Unavailable),
                id,
                slot,
                _callbacks: Some((found, failed)),
            }
        }

        pub(super) async fn next(&mut self) -> Result<Position, LocationError> {
            if let Some(error) = self.failed {
                return Err(error);
            }
            std::future::poll_fn(|cx| {
                let mut slot = self.slot.borrow_mut();
                match slot.pending.take() {
                    Some(report) => Poll::Ready(report),
                    None => {
                        slot.waker = Some(cx.waker().clone());
                        Poll::Pending
                    }
                }
            })
            .await
        }
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            if let (Some(id), Ok(geolocation)) = (self.id.take(), geolocation()) {
                let _ = call(&geolocation, "clearWatch", &[id]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fix() -> [f64; FIX_LEN] {
        [
            5.348,
            -4.027,
            12.5,
            41.0,
            1.5,
            270.0,
            1_765_000_000_123.0,
            1.0,
            1.0,
            1.0,
        ]
    }

    #[test]
    fn a_full_fix_becomes_a_position() {
        let position = from_fix(&fix()).expect("a fix");
        assert_eq!(position.latitude, 5.348);
        assert_eq!(position.longitude, -4.027);
        assert_eq!(position.accuracy, 12.5);
        assert_eq!(position.altitude, Some(41.0));
        assert_eq!(position.speed, Some(1.5));
        assert_eq!(position.heading, Some(270.0));
        assert_eq!(millis(&position), 1_765_000_000_123.0);
    }

    #[test]
    fn what_the_provider_does_not_know_is_none() {
        let mut values = fix();
        values[7] = 0.0;
        values[8] = 0.0;
        values[9] = 0.0;
        let position = from_fix(&values).expect("a fix");
        assert_eq!(position.altitude, None);
        assert_eq!(position.speed, None);
        assert_eq!(position.heading, None);
    }

    #[test]
    fn a_malformed_fix_is_no_position() {
        assert_eq!(from_fix(&fix()[..9]), None);
        assert_eq!(from_fix(&[0.0; 11]), None);
        let mut values = fix();
        values[0] = f64::NAN;
        assert_eq!(from_fix(&values), None);
        let mut values = fix();
        values[6] = -1.0;
        assert_eq!(from_fix(&values), None);
    }

    #[test]
    fn the_errors_say_what_happened() {
        assert_eq!(
            LocationError::PermissionDenied.to_string(),
            "the location permission is not granted"
        );
        assert_eq!(
            LocationError::ServiceDisabled.to_string(),
            "the device's location is turned off"
        );
    }

    #[cfg(not(any(android, web)))]
    #[test]
    fn the_desktop_says_it_has_no_position() {
        assert_eq!(
            frus_core_block_on(current_position()),
            Err(LocationError::Unsupported)
        );
        let mut watch = watch_position();
        assert_eq!(
            frus_core_block_on(watch.next()),
            Err(LocationError::Unsupported)
        );
    }

    #[cfg(not(any(android, web)))]
    fn frus_core_block_on<F: std::future::Future>(future: F) -> F::Output {
        pollster::block_on(future)
    }
}
