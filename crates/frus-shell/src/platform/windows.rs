// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Windows**: the system's API, from Rust (milestone 863).
//!
//! Windows is called directly: Win32 and COM through the `windows` crate frus is built with,
//! re-exported here so a crate matches its version without declaring it, and WinRT through
//! the same crate. A `windows` feature frus does not turn on (`Win32_System_Power`,
//! `Devices_Geolocation`...) is turned on by the crate that needs it, in its own `windows`
//! line at the same version; Cargo merges the features into the one `windows` of the build.
//!
//! ```no_run
//! use frus_shell::platform::windows;
//!
//! // The window's handle, for an API that wants an owner (a dialog, a picker).
//! if let Some(hwnd) = windows::hwnd() {
//!     # let _ = hwnd;
//! }
//! ```
//!
//! **Threads.** The interface's thread is the window's, and runs the message loop: a call
//! that wants an STA (most of COM's UI) is made there; one that blocks goes to a thread of
//! its own, which hands its answer back through [`channel`](super::channel). A WinRT
//! operation is awaited without blocking with [`winrt`].

pub use windows;
pub use windows_core;
pub use windows_future;

use std::future::Future;

use windows::Win32::Foundation::HWND;
use windows_future::{AsyncOperationCompletedHandler, AsyncStatus, IAsyncOperation};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// The application's window: its `HWND`, once it has been made.
pub fn hwnd() -> Option<HWND> {
    let window = super::main_window()?;
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// A WinRT operation as a Rust future: awaited by a task of the interface's thread without
/// blocking it. Windows completes the operation on a thread of its own; the result crosses
/// through [`channel`](super::channel).
///
/// ```no_run
/// use frus_shell::platform::windows::winrt;
/// # async fn f() -> frus_shell::platform::windows::windows_core::Result<()> {
/// # let operation: frus_shell::platform::windows::windows_future::IAsyncOperation<bool> = todo!();
/// let launched: bool = winrt(operation).await?;
/// # Ok(()) }
/// ```
pub fn winrt<T>(operation: IAsyncOperation<T>) -> impl Future<Output = windows_core::Result<T>>
where
    T: windows_core::RuntimeType + Send + 'static,
{
    let (sender, mut receiver) = super::channel::<windows_core::Result<T>>();
    let handler = AsyncOperationCompletedHandler::new(
        move |operation: windows_core::Ref<IAsyncOperation<T>>, _status: AsyncStatus| {
            let result = match operation.as_ref() {
                Some(operation) => operation.GetResults(),
                None => Err(windows_core::Error::empty()),
            };
            sender.send(result);
            Ok(())
        },
    );
    let started = operation.SetCompleted(&handler);
    async move {
        started?;
        receiver
            .recv()
            .await
            .unwrap_or_else(|| Err(windows_core::Error::empty()))
    }
}
