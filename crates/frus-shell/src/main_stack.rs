// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **A main stack of the size other systems give** (milestone 1038).
//!
//! A page is built and laid out by walking its tree, one level of widgets inside the other,
//! and Windows gives a program's first thread 1 MB of stack where Linux and macOS give 8. The
//! messenger example's conversation needed a little more than one: the program ended there,
//! with no panic and nothing on the screen.
//!
//! The size is written in the program's file by the linker, which a library has no say in. The
//! event loop cannot go to a thread of its own either: windows, the clipboard and COM belong to
//! the first one. A **fiber** is a second stack for the same thread, which is what is wanted.

use std::any::Any;
use std::ffi::c_void;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::ptr::null;

use windows_sys::Win32::System::Threading::{
    ConvertFiberToThread, ConvertThreadToFiberEx, CreateFiberEx, DeleteFiber, IsThreadAFiber,
    SwitchToFiber,
};

/// What Linux and macOS give. It is an address range: memory is taken as it is used.
const ROOM: usize = 8 * 1024 * 1024;

/// `FIBER_FLAG_FLOAT_SWITCH` of `winbase.h`: the state of the floating-point unit goes with the
/// stack. `windows-sys` does not have it.
const FIBER_FLAG_FLOAT_SWITCH: u32 = 1;

struct Call<F, R> {
    run: Option<F>,
    done: Option<Result<R, Box<dyn Any + Send>>>,
    /// The thread's own stack, to go back to.
    back: *mut c_void,
}

/// Runs `run` on this thread with [`ROOM`] of stack, and gives what it returned. A panic goes
/// on in the caller. Where the system refuses the stack, `run` has the one there is.
pub(crate) fn with_room<R, F: FnOnce() -> R>(run: F) -> R {
    // SAFETY: no argument; it only asks about this thread.
    if unsafe { IsThreadAFiber() } != 0 {
        return run();
    }
    // SAFETY: this thread is not a fiber yet; it is made a thread again below.
    let back = unsafe { ConvertThreadToFiberEx(null(), FIBER_FLAG_FLOAT_SWITCH) };
    if back.is_null() {
        return run();
    }
    let mut call = Call {
        run: Some(run),
        done: None,
        back,
    };
    // SAFETY: `enter` has the signature asked for and is instantiated for this very `Call`.
    let fiber = unsafe {
        CreateFiberEx(
            0,
            ROOM,
            FIBER_FLAG_FLOAT_SWITCH,
            Some(enter::<F, R>),
            (&raw mut call).cast(),
        )
    };
    if !fiber.is_null() {
        // SAFETY: `fiber` was just made on this thread. `enter` comes back here once, its work
        // done, with nothing left on its stack; `call` lives until then.
        unsafe {
            SwitchToFiber(fiber);
            DeleteFiber(fiber);
        }
    }
    // SAFETY: made a fiber above, and the only one left.
    unsafe { ConvertFiberToThread() };
    match (call.done, call.run) {
        (Some(Ok(value)), _) => value,
        (Some(Err(panic)), _) => resume_unwind(panic),
        (None, run) => run.expect("not run: no fiber was made")(),
    }
}

unsafe extern "system" fn enter<F: FnOnce() -> R, R>(call: *mut c_void) {
    // SAFETY: the `Call` of `with_room`, which waits for this fiber and touches it no more.
    let call = unsafe { &mut *call.cast::<Call<F, R>>() };
    if let Some(run) = call.run.take() {
        // Nothing may unwind out of a fiber: there is no frame above this one.
        call.done = Some(catch_unwind(AssertUnwindSafe(run)));
    }
    // SAFETY: the stack this fiber was entered from, which has not moved. This one is never
    // entered again.
    unsafe { SwitchToFiber(call.back) };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Goes `levels` deep with a frame of 8 KB or more, and says how deep it went.
    #[inline(never)]
    fn deep(levels: usize) -> usize {
        let frame = std::hint::black_box([1u8; 8 * 1024]);
        match levels {
            0 => 0,
            _ => deep(levels - 1) + usize::from(frame[levels % frame.len()]),
        }
    }

    /// At least 2 MB of frames on a thread that has 1, as the first thread of a program has.
    #[test]
    fn a_deep_walk_has_the_room() {
        let thread = std::thread::Builder::new().stack_size(1024 * 1024);
        let walked = thread.spawn(|| {
            let here = std::thread::current().id();
            let walked = with_room(|| {
                assert_eq!(std::thread::current().id(), here, "the same thread");
                // A second call inside the first has the room already.
                with_room(|| deep(256))
            });
            // And the thread is an ordinary one again.
            (walked, with_room(|| deep(8)))
        });
        assert_eq!(walked.unwrap().join().unwrap(), (256, 8));
    }

    #[test]
    fn a_panic_goes_on_in_the_caller() {
        let caught = catch_unwind(|| with_room(|| -> () { panic!("in the loop") }));
        let said = caught.unwrap_err();
        assert_eq!(said.downcast_ref::<&str>(), Some(&"in the loop"));
        assert_eq!(with_room(|| 7), 7);
    }
}
