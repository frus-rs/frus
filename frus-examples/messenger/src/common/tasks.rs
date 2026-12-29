//! Two ways to wait inside a task of the interface (`frus::spawn_local`).

use std::cell::RefCell;
use std::time::Duration;

use futures_channel::oneshot;

/// Lets `delay` pass.
pub async fn sleep(delay: Duration) {
    let (done, waited) = oneshot::channel::<()>();
    let done = RefCell::new(Some(done));
    frus::host::after(delay, move || {
        if let Some(done) = done.borrow_mut().take() {
            let _ = done.send(());
        }
    });
    let _ = waited.await;
}

/// Runs something slow on another thread, a file to read or to copy, and waits for it.
pub async fn off_thread<R: Send + 'static>(work: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    let (done, made) = oneshot::channel();
    let done = RefCell::new(Some(done));
    frus::host::spawn(work, move |result| {
        if let Some(done) = done.borrow_mut().take() {
            let _ = done.send(result);
        }
    });
    made.await.ok()
}
