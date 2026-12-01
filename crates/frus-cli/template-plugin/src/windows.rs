//! The Windows side, in Rust: `GetSystemPowerStatus`.

use frus::plugin::{Handler, PluginError};

use crate::{Battery, BatteryState, {{ClassName}}Api, NO_BATTERY};

/// `SYSTEM_POWER_STATUS`.
#[repr(C)]
#[allow(dead_code)]
#[derive(Default)]
struct SystemPowerStatus {
    ac_line_status: u8,
    battery_flag: u8,
    battery_life_percent: u8,
    system_status_flag: u8,
    battery_life_time: u32,
    battery_full_life_time: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemPowerStatus(status: *mut SystemPowerStatus) -> i32;
}

/// What answers the plugin on Windows: the declaration's trait, implemented by
/// `crate::desktop::Desktop`, given to `PLUGIN` by `#[frus::plugin(windows = windows::handler)]` in
/// `src/lib.rs`, and named by `[package.metadata.frus.plugin.windows] handler`.
pub fn handler() -> Box<dyn Handler> {
    Box::new(crate::desktop::Desktop::new(read).into_handler())
}

/// The battery, now.
pub fn read() -> Result<Battery, PluginError> {
    let mut status = SystemPowerStatus::default();
    // SAFETY: a plain query filling the structure it is given.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return Err(PluginError::new(
            "failed",
            format!("GetSystemPowerStatus failed: {}", std::io::Error::last_os_error()),
        ));
    }
    from_status(&status)
}

fn from_status(status: &SystemPowerStatus) -> Result<Battery, PluginError> {
    // 128: no system battery; 255: unknown.
    if status.battery_flag & 128 != 0 || status.battery_life_percent > 100 {
        return Err(PluginError::new(NO_BATTERY, "this computer has no battery"));
    }
    let level = f64::from(status.battery_life_percent) / 100.0;
    let plugged = status.ac_line_status == 1;
    let state = if status.battery_flag & 8 != 0 {
        BatteryState::Charging
    } else if plugged {
        BatteryState::Full
    } else if status.ac_line_status == 0 {
        BatteryState::Discharging
    } else {
        BatteryState::Unknown
    };
    Ok(Battery { level, state })
}

