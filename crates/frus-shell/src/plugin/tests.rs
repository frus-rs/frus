// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The connector's dispatch, threading and events, with Rust and C sides standing in for the
//! platform's. Each test uses a plugin name of its own: the registry is the process's.

use super::*;
use pollster::block_on;
use serde::Deserialize;
use std::sync::atomic::AtomicUsize;

#[derive(Debug, Deserialize, PartialEq)]
struct Battery {
    level: f64,
    charging: bool,
}

struct Echo;

impl Handler for Echo {
    fn call(&self, call: Call, reply: Reply) {
        match call.method() {
            "echo" => reply.value(call.value().clone()),
            "battery" => reply.ok(&Value::map([
                ("level", Value::Float(0.42)),
                ("charging", Value::Bool(true)),
            ])),
            "later" => {
                // Answered from another thread, after the caller started waiting.
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    reply.ok(&"from a thread");
                });
            }
            "fail" => reply.error(
                PluginError::new("no_battery", "this computer has none")
                    .with_details(Value::from("AC")),
            ),
            "forget" => drop(reply),
            "panic" => panic!("the side broke"),
            other => reply.error(PluginError::unimplemented(other)),
        }
    }
}

#[test]
fn a_call_is_answered_by_the_registered_side_and_typed() {
    register("t-echo", Echo);
    let plugin = Plugin::new("t-echo");
    let text: String = block_on(plugin.invoke("echo", "hello")).unwrap();
    assert_eq!(text, "hello");
    let battery: Battery = block_on(plugin.invoke("battery", &())).unwrap();
    assert_eq!(
        battery,
        Battery {
            level: 0.42,
            charging: true
        }
    );
    let later: String = block_on(plugin.invoke("later", &())).unwrap();
    assert_eq!(later, "from a thread");
}

#[test]
fn errors_arrive_typed() {
    register("t-errors", Echo);
    let plugin = Plugin::new("t-errors");
    let error = block_on(plugin.invoke::<_, ()>("fail", &())).unwrap_err();
    assert_eq!(error.code, "no_battery");
    assert_eq!(error.message, "this computer has none");
    assert_eq!(error.details_as::<String>().unwrap(), "AC");
    let error = block_on(plugin.invoke::<_, ()>("nope", &())).unwrap_err();
    assert_eq!(error.code, PluginError::UNIMPLEMENTED);
    // An answer of the wrong type is a codec error, not a panic.
    let error = block_on(plugin.invoke::<_, u32>("echo", "text")).unwrap_err();
    assert_eq!(error.code, PluginError::CODEC);
}

#[test]
fn a_side_that_forgets_or_panics_still_answers() {
    register("t-careless", Echo);
    let plugin = Plugin::new("t-careless");
    let error = block_on(plugin.invoke::<_, ()>("forget", &())).unwrap_err();
    assert_eq!(error.code, PluginError::CANCELLED);
    let error = block_on(plugin.invoke::<_, ()>("panic", &())).unwrap_err();
    assert_eq!(error.code, PluginError::EXCEPTION);
}

#[test]
fn no_side_is_unavailable_and_says_where() {
    let error = block_on(Plugin::new("t-nobody").invoke::<_, ()>("x", &())).unwrap_err();
    assert_eq!(error.code, PluginError::UNAVAILABLE);
    assert!(error.message.contains("t-nobody"), "{}", error.message);
}

#[test]
fn a_plugin_s_own_rust_side_is_made_once_on_the_first_call() {
    static MADE: AtomicUsize = AtomicUsize::new(0);
    static OWN: Plugin = Plugin::new("t-own").with_handler(|| {
        MADE.fetch_add(1, Ordering::SeqCst);
        Box::new(|call: Call, reply: Reply| reply.ok(&format!("own {}", call.method())))
    });
    assert_eq!(MADE.load(Ordering::SeqCst), 0, "nothing made before a call");
    let a: String = block_on(OWN.invoke("a", &())).unwrap();
    let b: String = block_on(OWN.invoke("b", &())).unwrap();
    assert_eq!((a.as_str(), b.as_str()), ("own a", "own b"));
    assert_eq!(MADE.load(Ordering::SeqCst), 1);
    // A test stands in for it.
    register("t-own", |_: Call, reply: Reply| reply.ok(&"stand-in"));
    let c: String = block_on(OWN.invoke("c", &())).unwrap();
    assert_eq!(c, "stand-in");
}

#[test]
fn calls_from_many_threads_each_get_their_own_answer() {
    register("t-threads", Echo);
    let threads: Vec<_> = (0..8)
        .map(|i| {
            std::thread::spawn(move || {
                let plugin = Plugin::new("t-threads");
                for j in 0..50 {
                    let n: i64 = block_on(plugin.invoke("echo", &(i * 1000 + j))).unwrap();
                    assert_eq!(n, i * 1000 + j);
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
}

/// A side whose events come from a thread of its own while anyone listens.
#[derive(Default)]
struct Ticker {
    listening: Arc<Mutex<Vec<String>>>,
    cancelled: Arc<Mutex<Vec<String>>>,
}

impl Handler for Ticker {
    fn call(&self, _call: Call, reply: Reply) {
        reply.value(Value::Null);
    }

    fn listen(&self, event: &str, sink: EventSink) {
        self.listening.lock().unwrap().push(event.to_owned());
        if event == "short" {
            std::thread::spawn(move || {
                for n in 1..=3 {
                    sink.emit(&n);
                }
                sink.error(PluginError::new("hiccup", "one failed"));
                sink.emit(&4);
                sink.end();
            });
        }
    }

    fn cancel(&self, event: &str) {
        self.cancelled.lock().unwrap().push(event.to_owned());
    }
}

#[test]
fn events_arrive_in_order_with_errors_then_end() {
    register("t-events", Ticker::default());
    let mut events = Plugin::new("t-events").events::<i64>("short");
    let mut got = Vec::new();
    while let Some(item) = block_on(events.next()) {
        got.push(item.map_err(|e| e.code));
    }
    assert_eq!(got, [Ok(1), Ok(2), Ok(3), Err("hiccup".to_string()), Ok(4)]);
}

#[test]
fn the_side_starts_at_the_first_subscriber_and_stops_after_the_last() {
    let ticker = Ticker::default();
    let listening = ticker.listening.clone();
    let cancelled = ticker.cancelled.clone();
    register("t-life", ticker);
    let plugin = Plugin::new("t-life");
    let a = plugin.events::<i64>("tick");
    let b = plugin.events::<i64>("tick");
    assert_eq!(*listening.lock().unwrap(), ["tick"], "started once");
    drop(a);
    assert!(cancelled.lock().unwrap().is_empty(), "one subscriber left");
    // Both subscribers get every value.
    let mut c = plugin.events::<i64>("tick");
    EventSink::new("t-life", "tick").emit(&7);
    assert_eq!(block_on(c.next()).unwrap().unwrap(), 7);
    drop(b);
    drop(c);
    assert_eq!(*cancelled.lock().unwrap(), ["tick"], "stopped once");
    assert!(!EventSink::new("t-life", "tick").is_open());
    // A new subscriber starts it again.
    let _d = plugin.events::<i64>("tick");
    assert_eq!(listening.lock().unwrap().len(), 2);
}

#[test]
fn events_without_a_side_end_with_the_reason() {
    let mut events = Plugin::new("t-nobody-events").events::<i64>("x");
    let error = block_on(events.next()).unwrap().unwrap_err();
    assert_eq!(error.code, PluginError::UNAVAILABLE);
    assert!(block_on(events.next()).is_none());
    // A side without the event says so.
    register("t-no-event", |_: Call, reply: Reply| {
        reply.value(Value::Null)
    });
    let mut events = Plugin::new("t-no-event").events::<i64>("x");
    let error = block_on(events.next()).unwrap().unwrap_err();
    assert_eq!(error.code, PluginError::UNIMPLEMENTED);
    assert!(block_on(events.next()).is_none());
}

#[test]
fn events_wake_a_task_of_the_interface_thread() {
    register("t-ui", Ticker::default());
    let frames = Arc::new(AtomicUsize::new(0));
    let asked = frames.clone();
    frus_widgets::set_local_wake(move || {
        asked.fetch_add(1, Ordering::SeqCst);
    });
    let got = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = got.clone();
    let mut events = Plugin::new("t-ui").events::<String>("news");
    frus_widgets::spawn_local(async move {
        while let Some(Ok(item)) = events.next().await {
            seen.borrow_mut().push(item);
        }
    });
    while frus_widgets::run_local_tasks() {}
    let before = frames.load(Ordering::SeqCst);
    std::thread::spawn(|| EventSink::new("t-ui", "news").emit("from a system thread"))
        .join()
        .unwrap();
    assert!(
        frames.load(Ordering::SeqCst) > before,
        "a frame was asked for"
    );
    while frus_widgets::run_local_tasks() {}
    assert_eq!(*got.borrow(), ["from a system thread"]);
}

// --- A C side --------------------------------------------------------------------------------

/// The C side's own state: the emit function and stream it was handed.
static C_STREAM: Mutex<Option<(CEmitFn, u64)>> = Mutex::new(None);

unsafe extern "C" fn c_call(
    method: *const c_char,
    args: *const u8,
    len: usize,
    call: u64,
    reply: CReplyFn,
) {
    let method = unsafe { std::ffi::CStr::from_ptr(method) }
        .to_str()
        .unwrap();
    let args = unsafe { std::slice::from_raw_parts(args, len) };
    match method {
        "double" => {
            let Value::Int(n) = codec::decode(args).unwrap() else {
                panic!()
            };
            let answer = codec::encode(&Value::Int(n * 2));
            reply(call, 1, answer.as_ptr(), answer.len());
        }
        _ => {
            let error = codec::encode_error(&PluginError::unimplemented(method));
            reply(call, 0, error.as_ptr(), error.len());
        }
    }
}

unsafe extern "C" fn c_listen(_event: *const c_char, stream: u64, emit: CEmitFn) {
    *C_STREAM.lock().unwrap() = Some((emit, stream));
}

unsafe extern "C" fn c_cancel(_event: *const c_char) {
    *C_STREAM.lock().unwrap() = None;
}

use std::ffi::c_char;

#[test]
fn a_c_side_answers_through_the_wire_format() {
    // SAFETY: the functions above keep the contract.
    register("t-c", unsafe {
        CHandler::from_fns(c_call, Some(c_listen), Some(c_cancel))
    });
    let plugin = Plugin::new("t-c");
    let n: i64 = block_on(plugin.invoke("double", &21)).unwrap();
    assert_eq!(n, 42);
    let error = block_on(plugin.invoke::<_, ()>("triple", &1)).unwrap_err();
    assert_eq!(error.code, PluginError::UNIMPLEMENTED);

    let mut events = plugin.events::<String>("level");
    let (emit, stream) = C_STREAM.lock().unwrap().expect("listen was called");
    let bytes = codec::encode(&Value::from("low"));
    std::thread::spawn(move || {
        emit(stream, 0, bytes.as_ptr(), bytes.len());
        emit(stream, 2, std::ptr::null(), 0);
    })
    .join()
    .unwrap();
    assert_eq!(block_on(events.next()).unwrap().unwrap(), "low");
    assert!(block_on(events.next()).is_none());
}

#[test]
fn a_library_that_is_not_there_is_unavailable() {
    let error = CHandler::load("no-such-library-863.dll", "x").unwrap_err();
    assert_eq!(error.code, PluginError::UNAVAILABLE);
}

#[test]
fn a_byte_side_s_answer_reaches_its_call_once() {
    let (sender, mut receiver) = channel::<Outcome>();
    let id = wire::hold(Reply::new(sender));
    wire::complete(id, true, &codec::encode(&Value::Int(5)));
    // A second answer to the same number is ignored.
    wire::complete(id, true, &codec::encode(&Value::Int(6)));
    assert_eq!(receiver.try_recv(), Some(Ok(Value::Int(5))));
    assert_eq!(receiver.try_recv(), None);
    // A corrupt answer is a codec error for the caller.
    let (sender, mut receiver) = channel::<Outcome>();
    let id = wire::hold(Reply::new(sender));
    wire::complete(id, true, &[9, 9]);
    assert_eq!(receiver.try_recv().unwrap().unwrap_err().code, "codec");
}

/// Two C sides' streams, by the plugin they are for.
static C_A: Mutex<Option<(CEmitFn, u64)>> = Mutex::new(None);
static C_B: Mutex<Option<(CEmitFn, u64)>> = Mutex::new(None);

unsafe extern "C" fn c_listen_a(_event: *const c_char, stream: u64, emit: CEmitFn) {
    *C_A.lock().unwrap() = Some((emit, stream));
}

unsafe extern "C" fn c_listen_b(_event: *const c_char, stream: u64, emit: CEmitFn) {
    *C_B.lock().unwrap() = Some((emit, stream));
}

unsafe extern "C" fn c_cancel_none(_event: *const c_char) {}

#[test]
fn stopping_one_c_side_leaves_another_s_stream_of_the_same_name() {
    // SAFETY: the functions above keep the contract.
    register("t-c-a", unsafe {
        CHandler::from_fns(c_call, Some(c_listen_a), Some(c_cancel_none))
    });
    register("t-c-b", unsafe {
        CHandler::from_fns(c_call, Some(c_listen_b), Some(c_cancel_none))
    });
    let a = Plugin::new("t-c-a").events::<i64>("changed");
    let mut b = Plugin::new("t-c-b").events::<i64>("changed");
    let (_, stream_a) = C_A.lock().unwrap().expect("a listens");
    let (emit_b, stream_b) = C_B.lock().unwrap().expect("b listens");
    drop(a);
    assert!(!cabi::stream_known(stream_a), "a's stream is forgotten");
    assert!(
        cabi::stream_known(stream_b),
        "b's stream of the same name is not"
    );
    let bytes = codec::encode(&Value::Int(9));
    emit_b(stream_b, 0, bytes.as_ptr(), bytes.len());
    assert_eq!(block_on(b.next()).unwrap().unwrap(), 9);
    // The side ending its stream forgets it too.
    emit_b(stream_b, 2, std::ptr::null(), 0);
    assert!(block_on(b.next()).is_none());
    assert!(!cabi::stream_known(stream_b));
}

/// A side that counts its starts and stops.
#[derive(Default)]
struct Counting {
    listens: Arc<AtomicUsize>,
    cancels: Arc<AtomicUsize>,
}

impl Handler for Counting {
    fn call(&self, _call: Call, reply: Reply) {
        reply.value(Value::Null);
    }

    fn listen(&self, _event: &str, _sink: EventSink) {
        self.listens.fetch_add(1, Ordering::SeqCst);
    }

    fn cancel(&self, _event: &str) {
        self.cancels.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn concurrent_subscribers_never_leave_the_side_stopped() {
    let counting = Counting::default();
    let (listens, cancels) = (counting.listens.clone(), counting.cancels.clone());
    register("t-race", counting);
    let threads: Vec<_> = (0..8)
        .map(|_| {
            std::thread::spawn(|| {
                for _ in 0..200 {
                    drop(Plugin::new("t-race").events::<i64>("tick"));
                }
            })
        })
        .collect();
    let kept = Plugin::new("t-race").events::<i64>("tick");
    for thread in threads {
        thread.join().unwrap();
    }
    // One stream is kept: the side was told to start once more than to stop.
    assert_eq!(
        listens.load(Ordering::SeqCst),
        cancels.load(Ordering::SeqCst) + 1
    );
    drop(kept);
    assert_eq!(
        listens.load(Ordering::SeqCst),
        cancels.load(Ordering::SeqCst)
    );
}

/// What a `#[frus::plugin]` declaration generates calls through (milestone 864): arguments by
/// name, a typed answer and a typed emitter.
#[test]
fn named_arguments_and_typed_answers() {
    register("t-typed", |call: Call, reply: Reply| match call.method() {
        "scale" => {
            let level: f64 = match call.arg("level") {
                Ok(level) => level,
                Err(error) => return reply.error(error),
            };
            let label: Option<String> = call.arg("label").unwrap();
            assert_eq!(label, None, "a missing argument reads as null");
            Answer::<f64>::new(reply).ok(&(level * 2.0));
        }
        _ => reply.error(PluginError::unimplemented(call.method())),
    });
    let plugin = Plugin::new("t-typed");
    let doubled: f64 =
        block_on(plugin.invoke_with("scale", args([("level", to_value(&0.25))]))).unwrap();
    assert_eq!(doubled, 0.5);
    let wrong: Result<f64, _> =
        block_on(plugin.invoke_with("scale", args([("level", to_value(&"high"))])));
    let wrong = wrong.unwrap_err();
    assert_eq!(wrong.code, PluginError::CODEC);
    assert!(
        wrong.message.contains("the argument `level` of `scale`"),
        "{}",
        wrong.message
    );
    // An argument that does not convert is the call's error, before any side sees it.
    let failed = args([
        ("a", Ok(Value::Int(1))),
        ("b", Err(PluginError::codec("not a number"))),
    ])
    .unwrap_err();
    assert!(
        failed.message.contains("the argument `b`: not a number"),
        "{}",
        failed.message
    );

    register("t-emitter", Echo);
    let emitter = Emitter::<u32>::new(EventSink::new("t-emitter", "ticks"));
    assert!(!emitter.is_open());
    let mut ticks = Plugin::new("t-emitter").events::<u32>("ticks");
    // Echo has no events: its stream ends at once, unimplemented.
    assert_eq!(
        block_on(ticks.next()).unwrap().unwrap_err().code,
        PluginError::UNIMPLEMENTED
    );
    assert!(block_on(ticks.next()).is_none());
}
