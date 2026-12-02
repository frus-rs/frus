//! `{{project-name}}`: a frus plugin. It reads the device's battery: its charge and whether it
//! charges, now and as it changes, on Android, iOS, macOS, Windows, Linux and the web.
//!
//! ```no_run
//! # async fn show() -> Result<(), frus::plugin::PluginError> {
//! let battery = {{crate_name}}::battery().await?;
//! println!("{:.0} % ({:?})", battery.level * 100.0, battery.state);
//!
//! let mut changes = {{crate_name}}::battery_changes();
//! while let Some(Ok(battery)) = changes.next().await {
//!     println!("now {:.0} %", battery.level * 100.0);
//! }
//! # Ok(()) }
//! ```
//!
//! The plugin's calls and events are declared once, in the trait [`{{ClassName}}Api`] below.
//! `#[frus::plugin]` writes the functions above from it, and `frus plugins stubs` writes each
//! native side's typed base: the Java class `{{ClassName}}Api` the Android side extends
//! (`android/java`), the Swift protocol the iOS and macOS side conforms to (`apple`), the
//! TypeScript types of the web side (`web`). Windows and Linux answer in Rust, implementing the
//! trait (`src/windows.rs`, `src/linux.rs`). The tables in `Cargo.toml` tell frus where each
//! side is.
//!
//! A computer without a battery answers the code `no_battery`; a browser without the battery
//! API answers `unsupported`.

use serde::{Deserialize, Serialize};

pub use frus::plugin::PluginError;

#[cfg(any(windows, target_os = "linux"))]
mod desktop;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(windows)]
pub mod windows;

/// The battery, as every platform reports it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Battery {
    /// The charge, from 0.0 (empty) to 1.0 (full).
    pub level: f64,
    /// Whether it charges.
    pub state: BatteryState,
}

/// Whether the battery charges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatteryState {
    /// Plugged in, charging.
    Charging,
    /// On battery.
    Discharging,
    /// Plugged in, full.
    Full,
    /// The platform does not say.
    Unknown,
}

/// The error code of a device that has no battery.
pub const NO_BATTERY: &str = "no_battery";

/// The device's battery: what every side of the plugin answers. After a change here, `frus run`
/// and `frus build` write the Java, Swift and TypeScript sides' base again.
#[frus::plugin(windows = windows::handler, linux = linux::handler)]
pub trait {{ClassName}}Api {
    /// The battery, now.
    async fn battery() -> Battery;

    /// The battery each time its charge or its state changes, delivered on the interface's
    /// thread. The platform watches only while a stream is kept.
    #[event]
    fn battery_changes() -> Battery;
}
