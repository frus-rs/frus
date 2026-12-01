//! The Linux side, in Rust: the kernel's power supplies, `/sys/class/power_supply/*` (what
//! UPower itself reads).

use std::path::Path;

use frus::plugin::{Handler, PluginError};

use crate::{Battery, BatteryState, {{ClassName}}Api, NO_BATTERY};

/// What answers the plugin on Linux: the declaration's trait, implemented by
/// `crate::desktop::Desktop`, given to `PLUGIN` by `#[frus::plugin(linux = linux::handler)]` in
/// `src/lib.rs`, and named by `[package.metadata.frus.plugin.linux] handler`.
pub fn handler() -> Box<dyn Handler> {
    Box::new(crate::desktop::Desktop::new(read).into_handler())
}

/// The battery, now: the first power supply of type `Battery`.
pub fn read() -> Result<Battery, PluginError> {
    read_from(Path::new("/sys/class/power_supply"))
}

fn read_from(root: &Path) -> Result<Battery, PluginError> {
    let mut supplies: Vec<_> = std::fs::read_dir(root)
        .map(|dir| dir.filter_map(Result::ok).map(|e| e.path()).collect())
        .unwrap_or_default();
    supplies.sort();
    let field = |dir: &Path, name: &str| {
        std::fs::read_to_string(dir.join(name))
            .ok()
            .map(|text| text.trim().to_string())
    };
    for dir in supplies {
        if field(&dir, "type").as_deref() != Some("Battery") {
            continue;
        }
        // A battery that is there but absent (a laptop's second bay) is skipped.
        if field(&dir, "present").as_deref() == Some("0") {
            continue;
        }
        let Some(percent) = field(&dir, "capacity").and_then(|c| c.parse::<f64>().ok()) else {
            continue;
        };
        let state = match field(&dir, "status").as_deref() {
            Some("Charging") => BatteryState::Charging,
            Some("Discharging") => BatteryState::Discharging,
            Some("Full") | Some("Not charging") => BatteryState::Full,
            _ => BatteryState::Unknown,
        };
        return Ok(Battery {
            level: (percent / 100.0).clamp(0.0, 1.0),
            state,
        });
    }
    Err(PluginError::new(NO_BATTERY, "this computer has no battery"))
}

