// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **More windows than one** (milestone 827, #218): the windows the application lists, opened
//! and closed to follow its state, and each window's events and frames run against that
//! window's own state.
//!
//! Every input and frame method of the shell reads `self.win`, the window in front of it. The
//! others wait in `parked`; an event for one of them swaps its state in (two pointers move),
//! and the work every window has at each turn of the loop — its timers, its accessibility
//! actions, the wait it asks for — is done for each in turn by [`App::each_window`]. An
//! application with one window never swaps anything.

use super::*;

/// The sooner of two waits: the loop wakes for whichever window needs it first.
pub(super) fn sooner(current: Option<ControlFlow>, wanted: ControlFlow) -> ControlFlow {
    match (current, wanted) {
        (None, wanted) => wanted,
        (Some(ControlFlow::Poll), _) | (_, ControlFlow::Poll) => ControlFlow::Poll,
        (Some(ControlFlow::WaitUntil(a)), ControlFlow::WaitUntil(b)) => {
            ControlFlow::WaitUntil(a.min(b))
        }
        (Some(ControlFlow::WaitUntil(at)), ControlFlow::Wait)
        | (Some(ControlFlow::Wait), ControlFlow::WaitUntil(at)) => ControlFlow::WaitUntil(at),
        (Some(ControlFlow::Wait), ControlFlow::Wait) => ControlFlow::Wait,
    }
}

impl<A: Application> App<A> {
    /// Brings the window `id` in front of the shell's code: whether it is one of this
    /// application's. An event still on its way from a window just closed is not.
    pub(super) fn activate(&mut self, id: WindowId) -> bool {
        // No window yet (a test's shell), or the one in front.
        if self.win.window.as_ref().is_none_or(|w| w.id() == id) {
            return true;
        }
        let Some(at) = self.parked.iter().position(|(parked, _)| *parked == id) else {
            return false;
        };
        self.swap_in(at);
        true
    }

    /// Brings the main window in front: what belongs to it alone — where it is kept, the
    /// title bar it shares — is read from there.
    pub(super) fn activate_main(&mut self) {
        if self.win.id.is_none() {
            return;
        }
        if let Some(at) = self.parked.iter().position(|(_, w)| w.id.is_none()) {
            self.swap_in(at);
        }
    }

    /// Exchanges the window in front with the one parked at `at`.
    fn swap_in(&mut self, at: usize) {
        std::mem::swap(&mut self.win, &mut self.parked[at].1);
        self.parked[at].0 = window_id_of(&self.parked[at].1);
    }

    /// Runs `f` once for each window, that window in front each time, and puts back the one
    /// that was in front. `f` must not open or close windows.
    pub(super) fn each_window(&mut self, mut f: impl FnMut(&mut Self)) {
        f(self);
        for at in 0..self.parked.len() {
            std::mem::swap(&mut self.win, &mut self.parked[at].1);
            f(self);
            std::mem::swap(&mut self.win, &mut self.parked[at].1);
        }
    }

    /// The main window, wherever its state is: the tray, the taskbar button and the global
    /// shortcuts belong to it.
    #[cfg_attr(not(desktop), allow(dead_code))]
    pub(super) fn main_window(&self) -> Option<Arc<Window>> {
        if self.win.id.is_none() {
            return self.win.window.clone();
        }
        self.parked
            .iter()
            .find(|(_, w)| w.id.is_none())
            .and_then(|(_, w)| w.window.clone())
    }

    /// Every other window is to be built again and drawn: the application's state changed
    /// (`tree`), or something its components keep did (`components`).
    pub(super) fn mark_other_windows(&mut self, tree: bool, components: bool) {
        for (_, other) in &mut self.parked {
            other.build_dirty |= tree;
            other.components_dirty |= components;
            if let Some(window) = &other.window {
                window.request_redraw();
            }
        }
    }

    /// After a window was built: the timers its components asked for are its own, and every
    /// window's are what the application's subscription reads (milestone 827). A build keeps
    /// only its own window's.
    pub(super) fn share_intervals(&mut self) {
        if self.parked.is_empty() {
            return;
        }
        self.win.intervals = frus_widgets::intervals();
        self.publish_intervals();
    }

    /// Hands every window's timers to the subscription.
    fn publish_intervals(&self) {
        let all = self
            .win
            .intervals
            .iter()
            .chain(self.parked.iter().flat_map(|(_, w)| w.intervals.iter()))
            .cloned()
            .collect();
        frus_widgets::__set_intervals(all);
    }

    /// What one window has to do as the loop runs out of events, and the wait it asks for, if
    /// it asks for one.
    pub(super) fn window_about_to_wait(&mut self) -> Option<ControlFlow> {
        // Where the window is now that its events are all in (milestone 783).
        #[cfg(desktop)]
        self.note_window();
        self.flush_capture();
        let mut wants = self.decide_hold();
        // A frame of decoration is owed: its deadline is set by the frame just drawn, after
        // the turn's start chose how long to wait, so the wait is chosen again (milestone 783).
        wants |= self.win.decoration_due.is_some();
        if self.win.file_drag.is_some() {
            self.deliver_dropped_files();
            if self.win.file_drag.is_some() {
                let at = self.system_cursor();
                self.files_moved(at);
            }
            wants = true;
        }
        wants.then(|| self.idle_control_flow())
    }

    /// What one window has to do as the loop wakes: `timer`, when it woke because a wait
    /// asked for was over.
    pub(super) fn window_new_events(&mut self, timer: bool) {
        if timer {
            self.poll_pending_tap(Instant::now());
        }
        // A resting finger that has earned a tooltip (touch tooltips): shows it once the
        // dwell clock set on the press has passed.
        self.poll_tooltip_dwell(Instant::now());
        // The caret's turn is due: a frame to show it, or to hide it, in (milestone 513).
        if timer
            && self.lifecycle == Lifecycle::Resumed
            && self.win.caret.next_toggle(Instant::now()).is_some()
        {
            self.request_redraw();
        }
        // Decoration's next frame is due (milestone 783).
        if self
            .win
            .decoration_due
            .is_some_and(|due| Instant::now() + DECORATION_SLACK >= due)
        {
            self.win.decoration_due = None;
            self.request_redraw();
        }
        // Actions an assistive technology asked for, through AccessKit.
        #[cfg(desktop)]
        self.drain_a11y_actions();
        // Actions a screen reader asked for, through the DOM bridge (#18).
        #[cfg(web)]
        self.drain_a11y_actions();
        // And what the views hosted over the surface sent (milestone 802).
        #[cfg(any(windows, web))]
        self.drain_hosted_views();
        // And what the browser did to the field it edits for the application (milestone 711).
        #[cfg(web)]
        self.drain_web_editing();
        // The regions the browser scrolled to show what a find found (milestone 830).
        #[cfg(web)]
        self.drain_web_text_scrolls();
    }

    /// Brings the windows open to what the application lists (milestone 827): opens, closes
    /// and retitles. Desktops only; once the main window has its renderer, which the others
    /// share.
    #[cfg(desktop)]
    pub(super) fn sync_windows(&mut self, event_loop: &ActiveEventLoop) {
        let wanted = self.app.windows();
        if wanted.is_empty() && self.parked.is_empty() {
            return;
        }
        if self.renderer.is_none() {
            return;
        }
        let fallback = self.app.title();
        let open: Vec<(String, String)> = std::iter::once(&self.win)
            .chain(self.parked.iter().map(|(_, w)| w))
            .filter_map(|w| Some((w.id.clone()?, w.title.clone())))
            .collect();
        let shown: Vec<(&str, &str)> = open
            .iter()
            .map(|(id, title)| (id.as_str(), title.as_str()))
            .collect();
        let changes = crate::window::window_changes(&shown, &wanted, &fallback);
        for id in &changes.close {
            self.close_window(id);
        }
        for (id, title) in changes.retitle {
            if let Some(state) = self.window_state(&id) {
                if let Some(window) = &state.window {
                    window.set_title(&title);
                }
                state.title = title;
            }
        }
        for at in changes.open {
            self.open_window(event_loop, &wanted[at]);
        }
        // What the close button sends follows the state too, and so does being modal.
        for listed in &wanted {
            if let Some(state) = self.window_state(listed.id()) {
                state.on_close = Some(listed.close_message().clone());
                state.modal = listed.is_modal();
            }
        }
    }

    /// The state of the window the application calls `id`, in front or parked.
    #[cfg(desktop)]
    fn window_state(&mut self, id: &str) -> Option<&mut WindowState<A>> {
        if self.win.id.as_deref() == Some(id) {
            return Some(&mut self.win);
        }
        self.parked
            .iter_mut()
            .map(|(_, w)| &mut **w)
            .find(|w| w.id.as_deref() == Some(id))
    }

    /// Opens the window `listed` asks for: hidden until its accessibility adapter is there, as
    /// the main window, then shown and asked for its first frame.
    #[cfg(desktop)]
    fn open_window(&mut self, event_loop: &ActiveEventLoop, listed: &crate::Window<A::Message>) {
        let kind = listed.window_kind();
        let owner = if kind.is_owned() {
            listed
                .owner_id()
                .and_then(|id| self.window_state(id).and_then(|w| w.window.clone()))
                .or_else(|| self.main_window())
        } else {
            None
        };
        let Some(renderer) = self.renderer.as_ref() else {
            return;
        };
        let title = listed
            .title_text()
            .map(str::to_string)
            .unwrap_or_else(|| self.app.title());
        let mut attributes = Window::default_attributes()
            .with_title(&title)
            .with_visible(false);
        // An owned window is as small as it asks: a menu or a tooltip is smaller than any
        // window of its own.
        let smallest = match kind.is_owned() {
            true => listed.smallest_size(),
            false => Some(listed.smallest_size().unwrap_or(MIN_WINDOW)),
        };
        if let Some((min_w, min_h)) = smallest {
            attributes = attributes.with_min_inner_size(winit::dpi::LogicalSize::new(min_w, min_h));
        }
        if let Some((w, h)) = listed.opening_size() {
            attributes = attributes.with_inner_size(winit::dpi::LogicalSize::new(w, h));
        }
        let icon = crate::icon::window_icon(&self.app.icon());
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowAttributesExtWindows;
            attributes = attributes.with_taskbar_icon(icon.clone());
        }
        attributes = attributes.with_window_icon(icon);
        if kind.is_owned() {
            attributes = owned_attributes(attributes, listed, owner.as_deref());
        }
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(err) => {
                log::error!("the window \"{}\" could not be made: {err}", listed.id());
                return;
            }
        };
        // Placed now that its frame is known, and told its owner, before it is shown.
        if kind.is_owned() {
            if let Some(owner) = owner.as_deref() {
                place_owned(&window, owner, listed.opening_position());
                #[cfg(target_os = "linux")]
                x11_transient_for(&window, owner);
            }
        }
        let size = window.inner_size();
        let surface =
            match renderer.add_surface(window.clone(), size.width.max(1), size.height.max(1)) {
                Ok(surface) => surface,
                Err(err) => {
                    log::error!(
                        "the window \"{}\" could not be drawn in: {err:#}",
                        listed.id()
                    );
                    return;
                }
            };
        let mut state = Box::new(WindowState::new(Some(listed.id().to_string())));
        state.title = title;
        state.on_close = Some(listed.close_message().clone());
        state.kind = kind;
        state.owner = owner.as_ref().map(|w| w.id());
        state.modal = listed.is_modal();
        state.scale = window.scale_factor() as f32;
        state.surface = Some(surface);
        state.a11y = Some(crate::a11y::A11y::new(event_loop, &window));
        window.set_visible(true);
        window.request_redraw();
        state.window = Some(window.clone());
        crate::frame_wake::add(&window);
        // The timers the only window asked for were the subscription's whole; from now on
        // each window's are kept apart.
        if self.parked.is_empty() {
            self.win.intervals = frus_widgets::intervals();
        }
        self.parked.push((window.id(), state));
        log::info!("window \"{}\" opened", listed.id());
    }

    /// What an event means to an owned window's world (milestone 1021), the window it is for
    /// in front: whether it is spent here. Input for an owner under a modal dialog is
    /// dropped, and a press brings the dialog forward; a popup that loses the focus it had,
    /// or hears Escape, sends its close message.
    #[cfg(desktop)]
    pub(super) fn owned_window_event(&mut self, id: WindowId, event: &WindowEvent) -> bool {
        if let Some(dialog) = self.modal_over(id) {
            match event {
                WindowEvent::MouseInput { state, .. } => {
                    if *state == ElementState::Pressed {
                        dialog.focus_window();
                    }
                    return true;
                }
                WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
                | WindowEvent::Ime(_)
                | WindowEvent::Touch(_)
                | WindowEvent::PinchGesture { .. }
                | WindowEvent::PanGesture { .. }
                | WindowEvent::RotationGesture { .. }
                | WindowEvent::DoubleTapGesture { .. }
                | WindowEvent::DroppedFile(_)
                | WindowEvent::HoveredFile(_) => return true,
                // The owner's own focus: the dialog keeps it.
                WindowEvent::Focused(true) => dialog.focus_window(),
                _ => {}
            }
        }
        if !self.win.kind.closes_lightly() {
            return false;
        }
        let close = match event {
            WindowEvent::Focused(true) => {
                self.win.had_focus = true;
                false
            }
            WindowEvent::Focused(false) => self.win.had_focus,
            WindowEvent::KeyboardInput { event, .. } => {
                event.state == ElementState::Pressed
                    && event.logical_key
                        == winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape)
            }
            _ => false,
        };
        if !close {
            return false;
        }
        // Once: the state takes the popup out, and a later event finds it gone.
        self.win.had_focus = false;
        if let Some(message) = self.win.on_close.clone() {
            self.dispatch(message);
            self.request_redraw();
        }
        true
    }

    /// The modal dialog open over the window `owner`, if there is one.
    #[cfg(desktop)]
    pub(super) fn modal_over(&self, owner: WindowId) -> Option<Arc<Window>> {
        std::iter::once(&*self.win)
            .chain(self.parked.iter().map(|(_, w)| &**w))
            .find(|w| w.modal && w.owner == Some(owner))
            .and_then(|w| w.window.clone())
    }

    /// Closes the window the application calls `id`: its surface, its interface and what its
    /// components kept go with it, and so do the timers they asked for.
    #[cfg(desktop)]
    pub(super) fn close_window(&mut self, id: &str) {
        if self.win.id.as_deref() == Some(id) {
            self.activate_main();
        }
        let Some(at) = self
            .parked
            .iter()
            .position(|(_, w)| w.id.as_deref() == Some(id))
        else {
            return;
        };
        let (_, state) = self.parked.remove(at);
        // The surface goes before its window: the fields are dropped in that order.
        drop(state);
        self.publish_intervals();
        self.sync_subscriptions();
        log::info!("window \"{id}\" closed");
    }

    /// Makes each other window's surface again on a new renderer, after the GPU device was
    /// lost: the old ones belonged to the old device.
    #[cfg_attr(web, allow(dead_code))]
    pub(super) fn remake_surfaces(&mut self) {
        let Some(renderer) = self.renderer.as_ref() else {
            return;
        };
        for state in std::iter::once(&mut self.win).chain(self.parked.iter_mut().map(|(_, w)| w)) {
            if state.surface.is_none() {
                continue;
            }
            state.surface = None;
            let Some(window) = state.window.clone() else {
                continue;
            };
            let size = window.inner_size();
            match renderer.add_surface(window.clone(), size.width.max(1), size.height.max(1)) {
                Ok(surface) => state.surface = Some(surface),
                Err(err) => log::error!("a window could not be drawn in again: {err:#}"),
            }
            state.build_dirty = true;
            window.request_redraw();
        }
    }

    /// Fits the surface of the window in front to its size now.
    pub(super) fn resize_surface(&mut self, width: u32, height: u32) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        match self.win.surface.as_mut() {
            Some(surface) => renderer.resize_surface(surface, width, height),
            None => renderer.resize(width, height),
        }
    }
}

/// The winit id of the window a state belongs to; a stand-in when it has none yet.
fn window_id_of<A: Application>(state: &WindowState<A>) -> WindowId {
    state
        .window
        .as_ref()
        .map_or(WindowId::dummy(), |window| window.id())
}

/// The size an owned window opens at when it asks for none, in logical pixels.
#[cfg(desktop)]
const OWNED_SIZE: (f32, f32) = (480.0, 320.0);

/// What an owned window (milestone 1021) is made with besides a window of its own: its size,
/// its frame or none, whether it takes the focus, and its owner and its kind as the platform
/// says them. Where it goes is decided once it is made ([`place_owned`]).
#[cfg(desktop)]
#[cfg_attr(not(windows), allow(unused_variables))]
fn owned_attributes<M>(
    attributes: winit::window::WindowAttributes,
    listed: &crate::Window<M>,
    owner: Option<&Window>,
) -> winit::window::WindowAttributes {
    let kind = listed.window_kind();
    let (w, h) = listed.opening_size().unwrap_or(OWNED_SIZE);
    let mut attributes = attributes
        .with_inner_size(winit::dpi::LogicalSize::new(w, h))
        .with_decorations(kind.is_framed())
        .with_active(kind.takes_focus());
    if !kind.is_framed() {
        attributes = attributes.with_resizable(false);
    }
    // A dialog closes, as the system's own do: it is neither minimised nor maximised.
    if kind == crate::WindowKind::Dialog {
        attributes = attributes.with_enabled_buttons(winit::window::WindowButtons::CLOSE);
    }
    #[cfg(windows)]
    {
        use winit::platform::windows::WindowAttributesExtWindows;
        attributes = attributes.with_skip_taskbar(true);
        if let Some(hwnd) = owner.and_then(win32_handle) {
            attributes = attributes.with_owner_window(hwnd);
        }
    }
    #[cfg(target_os = "linux")]
    {
        use winit::platform::x11::{WindowAttributesExtX11, WindowType};
        let kind_type = match kind {
            crate::WindowKind::Dialog => WindowType::Dialog,
            crate::WindowKind::Popup => WindowType::PopupMenu,
            _ => WindowType::Tooltip,
        };
        // Read by an X11 window manager only; Wayland ignores both.
        attributes = attributes
            .with_x11_window_type(vec![kind_type])
            .with_override_redirect(kind == crate::WindowKind::Tooltip);
    }
    attributes
}

/// Moves an owned window where it goes (milestone 1021): from its owner's content corner when
/// it asked for a position, centred over the owner's content otherwise, and on the owner's
/// screen. Its outer size counts, frame included. Nothing on Wayland, which places windows
/// itself.
#[cfg(desktop)]
fn place_owned(window: &Window, owner: &Window, position: Option<(f32, f32)>) {
    let Ok(corner) = owner.inner_position() else {
        return;
    };
    let content = owner.inner_size();
    let size = window.outer_size();
    // Where windows may go: the screen less its taskbar where the system says so.
    #[cfg(windows)]
    let work = work_area(owner);
    #[cfg(not(windows))]
    let work = None;
    let screen = work.or_else(|| {
        owner.current_monitor().map(|monitor| {
            let (at, size) = (monitor.position(), monitor.size());
            (at.x, at.y, size.width, size.height)
        })
    });
    let (x, y) = crate::window::owned_placement(
        (corner.x, corner.y, content.width, content.height),
        owner.scale_factor(),
        position,
        (size.width, size.height),
        screen,
    );
    window.set_outer_position(winit::dpi::PhysicalPosition::new(x, y));
}

/// The work area of the screen `window` is on, in physical pixels: the screen less its
/// taskbar and the bars docked to it.
#[cfg(windows)]
fn work_area(window: &Window) -> Option<crate::window::PixelRect> {
    use ::windows::Win32::Foundation::HWND;
    use ::windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    let hwnd = HWND(win32_handle(window)? as *mut std::ffi::c_void);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: a live window's handle, and a MONITORINFO whose size is set.
    let ok = unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(monitor, &mut info).as_bool()
    };
    let r = info.rcWork;
    (ok && r.right > r.left && r.bottom > r.top).then(|| {
        (
            r.left,
            r.top,
            (r.right - r.left) as u32,
            (r.bottom - r.top) as u32,
        )
    })
}

/// Tells an X11 window manager that `window` belongs to `owner` (`WM_TRANSIENT_FOR`): it
/// keeps it above its owner and places a popup by it. Set before the window is shown, as the
/// window manager reads it then; nothing on Wayland.
#[cfg(target_os = "linux")]
fn x11_transient_for(window: &Window, owner: &Window) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::protocol::xproto::{AtomEnum, PropMode};
    use x11rb::wrapper::ConnectionExt;
    let x11_id = |w: &Window| match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok(),
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    };
    let (Some(child), Some(parent)) = (x11_id(window), x11_id(owner)) else {
        return;
    };
    // A connection of its own: a property may be set on any client's window.
    let Ok((connection, _)) = x11rb::connect(None) else {
        log::warn!("no X11 connection to say who owns a window");
        return;
    };
    let set = connection.change_property32(
        PropMode::REPLACE,
        child,
        AtomEnum::WM_TRANSIENT_FOR,
        AtomEnum::WINDOW,
        &[parent],
    );
    // A round trip: the property is on the window before winit, on its own connection, shows
    // it, which is when the window manager reads it.
    let synced = set
        .map_err(|_| ())
        .and_then(|cookie| cookie.check().map_err(|_| ()));
    if synced.is_err() {
        log::warn!("an owned window's owner could not be told to the X11 window manager");
    }
}

/// A window's Win32 handle, which an owned window names as its owner.
#[cfg(windows)]
fn win32_handle(window: &Window) -> Option<winit::platform::windows::HWND> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loop_wakes_for_the_window_that_needs_it_first() {
        let now = Instant::now();
        let later = now + std::time::Duration::from_millis(500);
        assert_eq!(sooner(None, ControlFlow::Wait), ControlFlow::Wait);
        assert_eq!(
            sooner(Some(ControlFlow::Wait), ControlFlow::WaitUntil(later)),
            ControlFlow::WaitUntil(later)
        );
        assert_eq!(
            sooner(
                Some(ControlFlow::WaitUntil(later)),
                ControlFlow::WaitUntil(now)
            ),
            ControlFlow::WaitUntil(now)
        );
        assert_eq!(
            sooner(Some(ControlFlow::WaitUntil(now)), ControlFlow::Wait),
            ControlFlow::WaitUntil(now)
        );
        assert_eq!(
            sooner(Some(ControlFlow::Poll), ControlFlow::Wait),
            ControlFlow::Poll
        );
    }
}
