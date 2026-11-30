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
//! Each platform answers in its own language, by the method's name, through frus's plugin
//! connector (`frus::plugin`): Kotlin or Java on Android (`android/java`), Swift on iOS and
//! macOS (`apple`), JavaScript on the web (`web`), Rust on Windows and Linux (`src/windows.rs`,
//! `src/linux.rs`). The tables in `Cargo.toml` tell frus where each side is.
//!
//! A computer without a battery answers the code `no_battery`; a browser without the battery
//! API answers `unsupported`.

use frus::plugin::{Events, Invoke, Plugin};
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

/// The plugin, by its package's name: what each platform's side is registered under.
#[cfg(windows)]
static PLUGIN: Plugin = Plugin::new(env!("CARGO_PKG_NAME")).with_handler(windows::handler);
#[cfg(target_os = "linux")]
static PLUGIN: Plugin = Plugin::new(env!("CARGO_PKG_NAME")).with_handler(linux::handler);
#[cfg(not(any(windows, target_os = "linux")))]
static PLUGIN: Plugin = Plugin::new(env!("CARGO_PKG_NAME"));

/// The plugin's name: its package's.
pub fn name() -> &'static str {
    PLUGIN.name()
}

/// The battery, now.
pub fn battery() -> Invoke<Battery> {
    PLUGIN.invoke("battery", &())
}

/// The battery each time its charge or its state changes, delivered on the interface's thread.
/// The platform watches only while a stream is kept.
pub fn battery_changes() -> Events<Battery> {
    PLUGIN.events("changed")
}
