//! What the Windows and Linux sides share: a [`Handler`] around a function that reads the
//! battery, and a watcher that reads it again every few seconds while someone listens,
//! emitting when it changed. Neither system tells a program without a window of its own
//! about the battery, and a read costs microseconds; nothing runs while nobody listens.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use frus::plugin::{Call, EventSink, Handler, PluginError, Reply};

use crate::Battery;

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

impl Handler for Desktop {
    fn call(&self, call: Call, reply: Reply) {
        match call.method() {
            "battery" => reply.send((self.read)().and_then(|b| frus::plugin::to_value(&b))),
            other => reply.error(PluginError::unimplemented(format!("no method `{other}`"))),
        }
    }

    fn listen(&self, event: &str, sink: EventSink) {
        if event != "changed" {
            sink.error(PluginError::unimplemented(format!("no event `{event}`")));
            sink.end();
            return;
        }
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
                        sink.emit(&battery);
                        last = Some(battery);
                    }
                    Ok(_) => {}
                    Err(error) => {
                        // No battery to watch: said once, and the stream ends.
                        sink.error(error);
                        sink.end();
                        return;
                    }
                }
                std::thread::sleep(EVERY);
            }
        });
    }

    fn cancel(&self, _event: &str) {
        if let Some(on) = self.watching.lock().unwrap().take() {
            on.store(false, Ordering::Relaxed);
        }
    }
}
