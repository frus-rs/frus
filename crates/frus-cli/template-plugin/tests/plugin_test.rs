//! The plugin's Rust, tested on this computer with a stand-in for the platform's side:
//! `frus test`. The stand-in implements the declaration's trait, as the Windows and Linux sides
//! do; what it answers travels the way a phone's answer does.

use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

use frus::plugin::{register, Answer, Call, Emitter, PluginError, Reply, Value};
use {{crate_name}}::{
    battery, battery_changes, Battery, BatteryState, {{ClassName}}Api, NO_BATTERY, PLUGIN,
};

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

/// A phone, as the declaration's trait has it.
struct Phone;

impl {{ClassName}}Api for Phone {
    fn battery(&self, answer: Answer<Battery>) {
        answer.ok(&Battery {
            level: 0.8,
            state: BatteryState::Charging,
        });
    }

    fn listen_battery_changes(&self, events: Emitter<Battery>) {
        std::thread::spawn(move || {
            events.emit(&Battery {
                level: 0.81,
                state: BatteryState::Charging,
            });
            events.error(PluginError::new(NO_BATTERY, "unplugged battery"));
            events.end();
        });
    }
}

#[test]
fn the_answer_and_the_changes_arrive_typed() {
    // What the Java, Swift and JavaScript sides send: a map of the fields, the state's name.
    register(PLUGIN.name(), |call: Call, reply: Reply| match call.method() {
        "battery" => reply.value(Value::map([
            ("level", Value::Float(0.5)),
            ("state", Value::from("full")),
        ])),
        _ => reply.error(PluginError::unimplemented(call.method())),
    });
    assert_eq!(block_on(battery()).unwrap().state, BatteryState::Full);

    register(PLUGIN.name(), Phone.into_handler());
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
