//! What an application sees on this computer: `cargo run --example demo`. (On a phone or in
//! a browser, an application calls the same functions; see the README.)

use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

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

fn main() {
    match block_on({{crate_name}}::battery()) {
        Ok(battery) => println!(
            "{{project-name}}: {:.0} % ({:?})",
            battery.level * 100.0,
            battery.state
        ),
        Err(error) => println!("{{project-name}}: {error}"),
    }
}
