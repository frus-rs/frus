// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `#[frus::plugin]` (milestone 864): a declaration's functions reach a side written against the
//! trait it becomes, by name, with every argument and answer typed.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};

use frus::plugin::{register, Answer, Emitter, PluginError, Value};
use serde::{Deserialize, Serialize};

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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub level: f64,
    pub state: State,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Charging,
    Full,
}

/// A battery, declared once.
#[frus::plugin]
pub trait Meter {
    /// The reading, now.
    async fn read() -> Reading;
    /// Sets the label; answers nothing.
    async fn set_label(label: Option<String>, times: u32);
    /// Sums what it is given.
    async fn sum(values: Vec<i64>, weights: BTreeMap<String, f64>) -> f64;
    /// Each change.
    #[event]
    fn changes() -> Reading;
}

/// The stand-in: a side written against the trait.
struct StandIn {
    label: Mutex<Option<String>>,
    cancelled: Arc<Mutex<bool>>,
}

impl Meter for StandIn {
    fn read(&self, answer: Answer<Reading>) {
        answer.ok(&Reading {
            level: 0.5,
            state: State::Charging,
            label: self.label.lock().unwrap().clone(),
        });
    }

    fn set_label(&self, label: Option<String>, times: u32, answer: Answer<()>) {
        assert_eq!(times, 2);
        *self.label.lock().unwrap() = label;
        answer.ok(&());
    }

    fn sum(&self, values: Vec<i64>, weights: BTreeMap<String, f64>, answer: Answer<f64>) {
        let total = values.iter().sum::<i64>() as f64 * weights.values().sum::<f64>();
        answer.ok(&total);
    }

    fn listen_changes(&self, events: Emitter<Reading>) {
        std::thread::spawn(move || {
            events.emit(&Reading {
                level: 1.0,
                state: State::Full,
                label: None,
            });
            events.error(PluginError::new("unplugged", "the meter was unplugged"));
            events.end();
        });
    }

    fn cancel_changes(&self) {
        *self.cancelled.lock().unwrap() = true;
    }
}

#[test]
fn the_declared_functions_reach_the_side_typed() {
    let cancelled = Arc::new(Mutex::new(false));
    register(
        PLUGIN.name(),
        StandIn {
            label: Mutex::new(None),
            cancelled: cancelled.clone(),
        }
        .into_handler(),
    );
    assert_eq!(PLUGIN.name(), env!("CARGO_PKG_NAME"));

    block_on(set_label(Some("kitchen".into()), 2)).unwrap();
    let now = block_on(read()).unwrap();
    assert_eq!(
        now,
        Reading {
            level: 0.5,
            state: State::Charging,
            label: Some("kitchen".into()),
        }
    );
    let weights = BTreeMap::from([("a".to_string(), 0.5), ("b".to_string(), 1.5)]);
    assert_eq!(block_on(sum(vec![1, 2, 3], weights)).unwrap(), 12.0);

    let mut stream = changes();
    assert_eq!(block_on(stream.next()).unwrap().unwrap().state, State::Full);
    assert_eq!(
        block_on(stream.next()).unwrap().unwrap_err().code,
        "unplugged"
    );
    assert!(block_on(stream.next()).is_none());
    drop(stream);

    // What the declaration does not have: the side answers `unimplemented`.
    let missing: Result<(), _> = block_on(PLUGIN.invoke("nothing", &()));
    assert_eq!(missing.unwrap_err().code, PluginError::UNIMPLEMENTED);
    // An argument of the wrong type is named.
    let wrong: Result<(), _> = block_on(PLUGIN.invoke_with(
        "set_label",
        Ok(Value::map([
            ("label", Value::Int(3)),
            ("times", Value::Int(2)),
        ])),
    ));
    let wrong = wrong.unwrap_err();
    assert_eq!(wrong.code, PluginError::CODEC);
    assert!(wrong.message.contains("`label`"), "{}", wrong.message);
    let _ = cancelled;
}
