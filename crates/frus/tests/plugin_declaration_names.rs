// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `#[frus::plugin]` (milestone 864, review of #532): no parameter name is reserved (`answer`,
//! `reply`, `call` were the generated code's own), and a raw identifier is its plain name on
//! the wire. A test binary of its own: the registry is the process's.

use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

use frus::plugin::{register, Answer, Call, Emitter, PluginError, Reply, Value};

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

#[frus::plugin]
pub trait Names {
    async fn sum(answer: i64, reply: i64, call: i64, frus_answer_1: i64) -> i64;
    async fn r#type(r#in: String) -> String;
    #[event]
    fn r#loop() -> u8;
}

struct Side;

impl Names for Side {
    fn sum(&self, answer: i64, reply: i64, call: i64, extra: i64, out: Answer<i64>) {
        out.ok(&(answer + reply * 10 + call * 100 + extra * 1000));
    }

    fn r#type(&self, r#in: String, out: Answer<String>) {
        out.ok(&format!("type {}", r#in));
    }

    fn listen_loop(&self, events: Emitter<u8>) {
        events.emit(&7);
        events.end();
    }
}

#[test]
fn any_parameter_name_and_raw_identifiers() {
    register(PLUGIN.name(), Side.into_handler());
    assert_eq!(block_on(sum(1, 2, 3, 4)).unwrap(), 4321);
    assert_eq!(block_on(r#type("x".into())).unwrap(), "type x");
    let mut stream = r#loop();
    assert_eq!(block_on(stream.next()).unwrap().unwrap(), 7);

    // On the wire the names are plain: what a Java or Swift side receives and answers.
    register(PLUGIN.name(), |call: Call, reply: Reply| {
        match call.method() {
            "type" => reply.value(Value::String(format!(
                "wire {}",
                call.value()
                    .get("in")
                    .and_then(Value::as_str)
                    .unwrap_or("?")
            ))),
            "sum" => reply.value(Value::Int(
                ["answer", "reply", "call", "frus_answer_1"]
                    .iter()
                    .map(|k| call.value().get(k).and_then(Value::as_i64).unwrap())
                    .sum(),
            )),
            other => reply.error(PluginError::unimplemented(other)),
        }
    });
    assert_eq!(block_on(r#type("y".into())).unwrap(), "wire y");
    assert_eq!(block_on(sum(1, 2, 3, 4)).unwrap(), 10);
}
