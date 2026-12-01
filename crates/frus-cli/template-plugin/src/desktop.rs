//! What the Windows and Linux sides share: the declaration's trait around a function that
//! reads the battery, and a watcher that reads it again every few seconds while someone
//! listens, emitting when it changed. Neither system tells a program without a window of its
//! own about the battery, and a read costs microseconds; nothing runs while nobody listens.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use frus::plugin::{Answer, Emitter, PluginError};

use crate::{Battery, {{ClassName}}Api};

/// How often a watched battery is read again.
const EVERY: Duration = Duration::from_secs(5);

pub(crate) struct Desktop {
    read: fn() -> Result<Battery, PluginError>,
    /// The watcher's switch, while one runs.
    watching: Mutex<Option<Arc<AtomicBool>>>,
}

impl Desktop {
    pub(crate) fn new(read: fn() -> Result<Battery, PluginError>) -> Self {
        Desktop {
            read,
            watching: Mutex::new(None),
        }
    }
}

impl {{ClassName}}Api for Desktop {
    fn battery(&self, answer: Answer<Battery>) {
        match (self.read)() {
            Ok(battery) => answer.ok(&battery),
            Err(error) => answer.error(error),
        }
    }

    fn listen_battery_changes(&self, events: Emitter<Battery>) {
        let on = Arc::new(AtomicBool::new(true));
        if let Some(old) = self.watching.lock().unwrap().replace(on.clone()) {
            old.store(false, Ordering::Relaxed);
        }
        let read = self.read;
        std::thread::spawn(move || {
            let mut last = None;
            while on.load(Ordering::Relaxed) {
                match read() {
                    Ok(battery) if Some(battery) != last => {
                        events.emit(&battery);
                        last = Some(battery);
                    }
                    Ok(_) => {}
                    Err(error) => {
                        // No battery to watch: said once, and the stream ends.
                        events.error(error);
                        events.end();
                        return;
                    }
                }
                std::thread::sleep(EVERY);
            }
        });
    }

    fn cancel_battery_changes(&self) {
        if let Some(on) = self.watching.lock().unwrap().take() {
            on.store(false, Ordering::Relaxed);
        }
    }
}
