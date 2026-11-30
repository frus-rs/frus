//! What this computer's own side answers (Windows and Linux answer in Rust): a battery, or
//! `no_battery` on a computer without one. A test binary of its own, so no stand-in is
//! registered here.

use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

use {{crate_name}}::{battery, NO_BATTERY};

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

#[test]
fn this_computer_answers() {
    match block_on(battery()) {
        Ok(battery) => assert!((0.0..=1.0).contains(&battery.level), "{battery:?}"),
        // A desktop without a battery; macOS, whose side is Swift, linked by `frus build`.
        Err(error) => assert!(
            error.code == NO_BATTERY || error.code == "unavailable",
            "{error}"
        ),
    }
}
