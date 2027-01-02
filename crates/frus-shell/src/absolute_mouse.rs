// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! A mouse that says where it is rather than how far it went, on Windows (milestone 1072): the one
//! of a remote desktop, and of many virtual machines.
//!
//! winit takes the places for movements, and a camera would leap by thousands of pixels. So while the
//! mouse is captured frus reads these messages before winit, which does not get them, and makes the
//! movements of a captured mouse from one place to the next. The pointer is on the machine of the
//! person, and stops at the edge of their screen: it is put back in the middle of the window before
//! it gets there, which a remote desktop does over there too, provided that the
//! pointer is not hidden (milestone 1073).

use std::time::{Duration, Instant};

/// The places, made into movements. Everything is in pixels of the screen.
#[derive(Debug, Default)]
pub(crate) struct Track {
    last: (i32, i32),
    /// Where the pointer was sent and when, until it is seen to have gone.
    sent: Option<((i32, i32), Instant)>,
}

/// How long before the pointer is sent again: a place that was on its way when it was sent puts it
/// back where it was. Longer than a remote desktop takes to answer.
const PATIENCE: Duration = Duration::from_millis(250);

impl Track {
    /// The mouse is captured, with the pointer at `at`.
    pub fn new(at: (i32, i32)) -> Self {
        Self {
            last: at,
            ..Self::default()
        }
    }

    /// The mouse is at `at`: how far it went.
    pub fn read(&mut self, at: (i32, i32)) -> (i32, i32) {
        let mut from = self.last;
        if let Some((sent, _)) = self.sent {
            // It arrived: what the mouse did is counted from there. Until then, the places are
            // those of before.
            if far(at, sent) < far(at, from) {
                from = sent;
                self.sent = None;
            }
        }
        self.last = at;
        (at.0 - from.0, at.1 - from.1)
    }

    /// Where to send the pointer now, in a window that goes from `corner` to `end`: its middle, once
    /// the pointer is halfway from there to an edge.
    pub fn send(
        &mut self,
        (corner, end): ((i32, i32), (i32, i32)),
        now: Instant,
    ) -> Option<(i32, i32)> {
        let middle = ((corner.0 + end.0) / 2, (corner.1 + end.1) / 2);
        let away = (self.last.0 - middle.0).abs() * 4 > end.0 - corner.0
            || (self.last.1 - middle.1).abs() * 4 > end.1 - corner.1;
        let waits = |(_, when)| now.duration_since(when) < PATIENCE;
        if !away || self.sent.is_some_and(waits) {
            return None;
        }
        self.sent = Some((middle, now));
        Some(middle)
    }
}

/// The square of the distance.
fn far(a: (i32, i32), b: (i32, i32)) -> i64 {
    let (x, y) = (i64::from(a.0 - b.0), i64::from(a.1 - b.1));
    x * x + y * y
}

/// The pixel a place names, from 0 to 65535 over a screen that begins at `start`.
#[cfg_attr(not(windows), allow(dead_code))]
fn pixel(place: i32, start: i32, length: i32) -> i32 {
    start + (f64::from(place) * f64::from(length) / 65536.0) as i32
}

#[cfg(windows)]
pub(crate) use system::{capture, hear, keep_in, places, put, release, window_area};

/// A pointer with nothing in it, which is not a hidden one.
#[cfg(windows)]
pub(crate) fn clear_cursor(
    event_loop: &winit::event_loop::ActiveEventLoop,
) -> Option<winit::window::CustomCursor> {
    const SIDE: u16 = 32;
    let pixels = vec![0; usize::from(SIDE) * usize::from(SIDE) * 4];
    let source = winit::window::CustomCursor::from_rgba(pixels, SIDE, SIDE, 0, 0).ok()?;
    Some(event_loop.create_custom_cursor(source))
}

#[cfg(windows)]
mod system {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::Input::{
        GetRawInputData, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, MOUSE_VIRTUAL_DESKTOP, RAWINPUT,
        RAWINPUTHEADER, RID_INPUT, RIM_TYPEMOUSE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        ClipCursor, DefWindowProcW, GetClientRect, GetCursorPos, GetSystemMetrics, SetCursorPos,
        MSG, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN, WM_INPUT,
    };

    /// Whether a window holds the mouse: otherwise nothing is read.
    static HELD: AtomicBool = AtomicBool::new(false);
    /// The places that came, in pixels of the screen, not read yet.
    static PLACES: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new());

    /// The places that came since the last time.
    pub(crate) fn places() -> Vec<(i32, i32)> {
        std::mem::take(&mut *PLACES.lock().unwrap_or_else(|held| held.into_inner()))
    }

    /// Begins to listen: where the pointer is.
    pub(crate) fn capture() -> (i32, i32) {
        places();
        HELD.store(true, Ordering::Relaxed);
        let mut at = POINT { x: 0, y: 0 };
        // SAFETY: it writes one `POINT`.
        unsafe { GetCursorPos(&mut at) };
        (at.x, at.y)
    }

    /// Listens no more, and lets the pointer go everywhere.
    pub(crate) fn release() {
        HELD.store(false, Ordering::Relaxed);
        // SAFETY: no rectangle is no limit.
        unsafe { ClipCursor(std::ptr::null()) };
    }

    /// The content of `window` on the screen: its corner, and the one across.
    pub(crate) fn window_area(window: &winit::window::Window) -> Option<((i32, i32), (i32, i32))> {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let window = match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => handle.hwnd.get() as HWND,
            _ => return None,
        };
        let mut area = RECT::default();
        let mut corner = POINT { x: 0, y: 0 };
        // SAFETY: both write what they are given, and a window gone answers 0.
        let read = unsafe {
            GetClientRect(window, &mut area) != 0 && ClientToScreen(window, &mut corner) != 0
        };
        read.then_some((
            (corner.x, corner.y),
            (corner.x + area.right, corner.y + area.bottom),
        ))
    }

    /// Lets the pointer go over that part of the screen, and no further.
    pub(crate) fn keep_in((corner, end): ((i32, i32), (i32, i32))) {
        let area = RECT {
            left: corner.0,
            top: corner.1,
            right: end.0,
            bottom: end.1,
        };
        // SAFETY: a rectangle, read at once.
        unsafe { ClipCursor(&area) };
    }

    /// Sends the pointer to `at`.
    pub(crate) fn put(at: (i32, i32)) {
        // SAFETY: two numbers.
        unsafe { SetCursorPos(at.0, at.1) };
    }

    /// Reads one message of the loop: whether it was a place, which winit must not have.
    pub(crate) fn hear(message: *const c_void) -> bool {
        if !HELD.load(Ordering::Relaxed) {
            return false;
        }
        // SAFETY: winit's hook gives the `MSG` it is about to dispatch.
        let message = unsafe { &*message.cast::<MSG>() };
        if message.message != WM_INPUT {
            return false;
        }
        // SAFETY: an all-zero `RAWINPUT` is one.
        let mut input: RAWINPUT = unsafe { std::mem::zeroed() };
        let mut size = std::mem::size_of::<RAWINPUT>() as u32;
        // SAFETY: the handle is the message's own until it is dispatched, and no more than `size`
        // bytes are written. What is longer than a `RAWINPUT` is not a mouse's, and fails.
        let read = unsafe {
            GetRawInputData(
                message.lParam as HRAWINPUT,
                RID_INPUT,
                (&raw mut input).cast(),
                &mut size,
                std::mem::size_of::<RAWINPUTHEADER>() as u32,
            )
        };
        if read == u32::MAX || read == 0 || input.header.dwType != RIM_TYPEMOUSE {
            return false;
        }
        // SAFETY: the header says it is the mouse's part.
        let mouse = unsafe { input.data.mouse };
        if mouse.usFlags & MOUSE_MOVE_ABSOLUTE == 0 {
            return false;
        }
        // SAFETY: numbers of the system.
        let metric = |index| unsafe { GetSystemMetrics(index) };
        let (x, y, width, height) = match mouse.usFlags & MOUSE_VIRTUAL_DESKTOP != 0 {
            true => (
                metric(SM_XVIRTUALSCREEN),
                metric(SM_YVIRTUALSCREEN),
                metric(SM_CXVIRTUALSCREEN),
                metric(SM_CYVIRTUALSCREEN),
            ),
            false => (0, 0, metric(SM_CXSCREEN), metric(SM_CYSCREEN)),
        };
        let at = (
            super::pixel(mouse.lLastX, x, width),
            super::pixel(mouse.lLastY, y, height),
        );
        PLACES
            .lock()
            .unwrap_or_else(|held| held.into_inner())
            .push(at);
        // SAFETY: the message as it came. The system is told that it was read.
        unsafe {
            DefWindowProcW(
                message.hwnd,
                message.message,
                message.wParam,
                message.lParam,
            )
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: ((i32, i32), (i32, i32)) = ((100, 100), (900, 700));
    const MIDDLE: (i32, i32) = (500, 400);

    /// A pointer on a screen 1000 wide, moved by `by` every 40 milliseconds, that goes where it is
    /// sent `late` events after, or never: how far the mouse is said to have gone.
    fn gone(by: i32, times: u32, late: impl Fn(u32) -> Option<u32>) -> i32 {
        let (mut track, start, mut sent) = (Track::new(MIDDLE), Instant::now(), 0);
        let (mut at, mut sum, mut going) = (MIDDLE, 0, None);
        for time in 0..times {
            if let Some((to, _)) = going.filter(|(_, when)| *when == time) {
                at = to;
                going = None;
            }
            at.0 = (at.0 + by).clamp(0, 999);
            sum += track.read(at).0;
            if let Some(to) = track.send(WINDOW, start + Duration::from_millis(40) * time) {
                going = late(sent).map(|late| (to, time + 1 + late));
                sent += 1;
            }
        }
        sum
    }

    #[test]
    fn a_pointer_put_back_goes_on_without_end() {
        assert_eq!(gone(20, 500, |_| Some(0)), 10_000);
        assert_eq!(gone(-20, 500, |_| Some(0)), -10_000);
        // The place it goes to takes a while to come back from afar.
        assert_eq!(gone(20, 500, |_| Some(5)), 10_000);
    }

    #[test]
    fn a_pointer_that_did_not_go_is_soon_sent_again() {
        let every_other = |sent| (sent % 2 == 1).then_some(0);
        assert_eq!(gone(20, 500, every_other), 10_000);
    }

    #[test]
    fn a_pointer_that_does_not_go_stops_at_the_edge_and_nothing_jumps() {
        assert_eq!(gone(20, 500, |_| None), 999 - MIDDLE.0);
    }

    #[test]
    fn a_small_movement_sends_it_nowhere() {
        let mut track = Track::new(MIDDLE);
        assert_eq!(track.read((520, 390)), (20, -10));
        assert_eq!(track.send(WINDOW, Instant::now()), None);
    }

    #[test]
    fn a_place_is_a_pixel_of_the_screen() {
        for at in [0, 1, 719, 1919] {
            let place = (at * 65536 + 1919) / 1920;
            assert_eq!(pixel(place, -100, 1920), at - 100);
        }
    }
}
