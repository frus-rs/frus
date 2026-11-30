//! The plugin's Rust, tested on this computer with a stand-in for the platform's side:
//! `frus test`. What the platform answers is converted to `Battery` here as on a device.

use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

use frus::plugin::{register, Call, EventSink, Handler, PluginError, Reply, Value};
use {{crate_name}}::{battery, battery_changes, name, Battery, BatteryState, NO_BATTERY};

/// Runs a future to its end on this thread.
fn block_on<F: Future>(future: F) -> F::Output {
    struct Unpark(std::thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut future = std::pin::pin!(future);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut Context::from_waker(&waker)) {
            return output;
        }
        std::thread::park();
    }
}

/// What a phone would answer, in the shape every side sends: `{level, state}`.
struct Phone;

impl Handler for Phone {
    fn call(&self, call: Call, reply: Reply) {
        match call.method() {
            "battery" => reply.value(Value::map([
                ("level", Value::Float(0.8)),
                ("state", Value::from("charging")),
            ])),
            _ => reply.error(PluginError::unimplemented(call.method())),
        }
    }

    fn listen(&self, _event: &str, sink: EventSink) {
        std::thread::spawn(move || {
            sink.emit(&Battery {
                level: 0.81,
                state: BatteryState::Charging,
            });
            sink.error(PluginError::new(NO_BATTERY, "unplugged battery"));
            sink.end();
        });
    }
}

#[test]
fn the_answer_and_the_changes_arrive_typed() {
    register(name(), Phone);
    let now = block_on(battery()).unwrap();
    assert_eq!(
        now,
        Battery {
            level: 0.8,
            state: BatteryState::Charging
        }
    );
    let mut changes = battery_changes();
    let first = block_on(changes.next()).unwrap().unwrap();
    assert_eq!(first.level, 0.81);
    let error = block_on(changes.next()).unwrap().unwrap_err();
    assert_eq!(error.code, NO_BATTERY);
    assert!(block_on(changes.next()).is_none(), "the stream ended");
}
