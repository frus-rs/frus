// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Waiting for a thread from a destructor**, on Windows (milestone 1038).
//!
//! A player or a camera an application keeps in a `thread_local!` is dropped when the program
//! ends. Windows has stopped every other thread by then, wherever each one was, and
//! `JoinHandle::join` panics on a thread that stopped without a result: the program ended with
//! an error in place of ending. There is nothing to wait for at that point.

use std::thread::JoinHandle;

#[link(name = "ntdll")]
extern "system" {
    /// Whether the process is on its way out: the other threads are gone.
    fn RtlDllShutdownInProgress() -> u8;
}

/// Waits for `thread` to be done, unless the program is ending and it is gone already.
pub(crate) fn join(thread: JoinHandle<()>) {
    // SAFETY: it takes nothing and reads a flag of this process.
    if unsafe { RtlDllShutdownInProgress() } == 0 {
        let _ = thread.join();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::time::Duration;

    struct Held(Option<std::thread::JoinHandle<()>>);

    impl Drop for Held {
        fn drop(&mut self) {
            super::join(self.0.take().unwrap());
        }
    }

    thread_local! {
        static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
    }

    /// A program that keeps one to its end, as this test run again as a program of its own.
    #[test]
    fn a_program_that_keeps_a_thread_ends_well() {
        const CHILD: &str = "FRUS_TEST_KEEPS_A_THREAD";
        if std::env::var_os(CHILD).is_some() {
            let thread = std::thread::spawn(|| std::thread::sleep(Duration::from_secs(60)));
            HELD.set(Some(Held(Some(thread))));
            std::process::exit(0);
        }
        let ended = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "thread_end::tests::a_program_that_keeps_a_thread_ends_well",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&ended.stderr);
        assert!(ended.status.success(), "{:?}: {said}", ended.status);
    }

    #[test]
    fn it_waits_while_the_program_runs() {
        let (tx, rx) = std::sync::mpsc::channel();
        super::join(std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            tx.send(()).unwrap();
        }));
        assert!(rx.try_recv().is_ok());
    }
}
