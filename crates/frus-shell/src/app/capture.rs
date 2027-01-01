// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The mouse taken whole by a [`PointerCapture`](frus_widgets::PointerCapture) (milestone 1071):
//! the pointer hidden and held where it is, and the movements read from the mouse itself.
//!
//! winit holds the pointer on a desktop and in a browser. Android has a capture of its own, which
//! frus asks for and reads ([`crate::pointer_lock`]). The last two answer later, and may take it back
//! on their own.
//!
//! Everything a mouse does goes through here first: while it is captured, nothing else hears it.

use frus_widgets::{CaptureEvent, CapturedButton, CapturedMotion, PointerButton, PointerButtons};

use super::*;

/// How far a button goes before it is a drag, in logical pixels: as for the drag of a button.
const SLOP: f32 = 4.0;

/// What the system says to a capture.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Lock {
    Now,
    /// It will say so, or that it refuses.
    #[cfg_attr(not(any(web, android, test)), allow(dead_code))]
    Later,
    Refused,
}

/// The capture of one window.
#[derive(Default)]
pub(super) struct Capture {
    held: Option<Held>,
    /// The widget that lost it, or was refused, while it still asks: not asked again until it has
    /// stopped asking, or is pressed.
    lost: Option<WidgetId>,
    /// The buttons whose press went to a capture: so does their release.
    ours: PointerButtons,
    /// Those of them whose press was not told, as it took the mouse: nor is their release.
    quiet: PointerButtons,
    /// A button that went down on a widget that captures the mouse once it moves, and where.
    press: Option<(PointerButton, WidgetId, Point)>,
    /// Each movement comes twice, and this is the one whose double has not come yet.
    doubled: bool,
    single: Option<Point>,
    /// Where a mouse that says so is (milestone 1072).
    #[cfg(windows)]
    places: crate::absolute_mouse::Track,
    /// How far the mouse went, not told yet.
    moved: Point,
    /// The system was asked to give the pointer back, and will say that it has.
    #[cfg_attr(not(any(web, android, test)), allow(dead_code))]
    leaving: bool,
    /// What the system answers, with no window.
    #[cfg(test)]
    pub answer: Option<Lock>,
}

struct Held {
    id: WidgetId,
    /// The button it lasts as long as, or as long as the widget asks.
    by: Option<PointerButton>,
    /// The system holds the pointer. Without that, a drag reads the movements of the pointer.
    locked: bool,
    /// The pointer is not shown.
    hidden: bool,
    /// Where the pointer was, and where it goes back.
    at: Point,
    /// Where the pointer is now, when the system does not hold it.
    last: Point,
}

impl Capture {
    /// Whether the mouse is a widget's alone.
    fn takes(&self) -> bool {
        self.held
            .as_ref()
            .is_some_and(|held| held.locked || held.by.is_some())
    }

    /// Whether the button that has just gone down may take the mouse.
    pub fn may_begin(&self) -> bool {
        self.press.is_some()
    }

    /// Whether the system holds the pointer, which is then hidden.
    pub fn locked(&self) -> bool {
        self.held.as_ref().is_some_and(|held| held.locked)
    }

    /// `button` took the mouse: its release goes nowhere else, and neither is told.
    fn keep_quiet(&mut self, button: PointerButton) {
        self.ours = self.ours | button.into();
        self.quiet = self.quiet | button.into();
    }

    /// No button is held, as far as this window will be told.
    pub fn forget_buttons(&mut self) {
        (self.ours, self.quiet) = (PointerButtons::NONE, PointerButtons::NONE);
    }

    /// The mouse itself moved, whatever became of the pointer.
    pub fn moved(&mut self, x: f32, y: f32) {
        if !self.locked() {
            return;
        }
        let gone = Point::new(x, y);
        if self.doubled {
            if self.single.take() == Some(gone) {
                return;
            }
            self.single = Some(gone);
        }
        self.moved = Point::new(self.moved.x + x, self.moved.y + y);
    }
}

impl<A: Application> App<A> {
    /// After each frame: takes the mouse for the widget that asks for it, and gives it back when
    /// none does.
    pub(super) fn sync_capture(&mut self) {
        self.hear_capture();
        let wanted = self.win.ui.as_ref().and_then(|ui| ui.active_capture());
        if self.win.capture.lost != wanted.map(|(id, _)| id) {
            self.win.capture.lost = None;
        }
        match (&self.win.capture.held, wanted) {
            (Some(held), _) if held.by.is_some() => {
                let (id, by) = (held.id, held.by);
                let there = frame_widget(&self.win.tree, &self.win.ui, id).is_some_and(|widget| {
                    by.is_some_and(|button| widget.pointer_capture().held.contains(button))
                });
                if !there {
                    self.end_capture(false);
                }
            }
            (Some(held), Some((id, _))) if held.id == id => {}
            // Another one, or the same one elsewhere in the tree: the pointer stays held.
            (Some(held), Some((id, _))) => {
                let (before, locked) = (held.id, held.locked);
                if let Some(held) = self.win.capture.held.as_mut() {
                    held.id = id;
                }
                if locked {
                    self.tell_capture(before, CaptureEvent::Changed(false));
                    self.tell_capture(id, CaptureEvent::Changed(true));
                }
            }
            (Some(_), None) => self.end_capture(false),
            (None, Some((id, whole))) if self.win.capture.lost.is_none() && self.in_front() => {
                self.begin_capture(id, None, whole);
            }
            (None, _) => {}
        }
    }

    /// What the system has said of the pointer since the last time.
    fn hear_capture(&mut self) {
        #[cfg(any(web, android))]
        for on in crate::pointer_lock::news() {
            self.capture_answered(on);
        }
    }

    /// The mouse itself moved: for whichever window holds the pointer.
    pub(super) fn captured_mouse_moved(&mut self, x: f32, y: f32) {
        // The system may have just said that it holds it, before any frame.
        if !self.win.capture.locked() {
            self.hear_capture();
        }
        self.win.capture.moved(x, y);
        for (_, other) in &mut self.parked {
            other.capture.moved(x, y);
        }
    }

    /// Whether the window has the focus, without which no system holds the pointer for it. In a
    /// browser the canvas may not have it, and the browser judges.
    fn in_front(&self) -> bool {
        cfg!(web) || self.win.window.as_ref().is_none_or(|w| w.has_focus())
    }

    fn begin_capture(&mut self, id: WidgetId, by: Option<PointerButton>, whole: Rect) {
        let at = self.win.cursor;
        let inside = self.win.hover.at().is_some_and(|at| whole.contains(at));
        // The pointer is held where it is, which must be on the window.
        let from = match inside || by.is_some() {
            true => at,
            false => Point::new(whole.x + whole.width / 2.0, whole.y + whole.height / 2.0),
        };
        let answer = self.lock_pointer((from != at).then_some(from));
        if answer == Lock::Refused && by.is_none() {
            self.win.capture.lost = Some(id);
            self.tell_capture(id, CaptureEvent::Changed(false));
            return;
        }
        self.win.capture.held = Some(Held {
            id,
            by,
            locked: answer == Lock::Now,
            hidden: false,
            at: if self.win.hover.at().is_some() {
                at
            } else {
                from
            },
            last: at,
        });
        self.win.capture.lost = None;
        if answer == Lock::Now {
            self.pointer_hidden();
        }
        if answer == Lock::Now || by.is_some() {
            self.tell_capture(id, CaptureEvent::Changed(true));
        }
    }

    /// Gives the pointer back. `lost`: the person or the system took it, and the widget may still
    /// be asking for it.
    pub(super) fn end_capture(&mut self, lost: bool) {
        self.win.capture.press = None;
        self.flush_capture();
        let Some(held) = self.win.capture.held.take() else {
            return;
        };
        self.unlock_pointer(&held);
        if lost && held.by.is_none() {
            self.win.capture.lost = Some(held.id);
        }
        if held.hidden {
            // What is under the pointer is so again.
            self.win.cursor = held.at;
            self.win.hover.event(PointerKind::Move, held.at, false);
            let hovered = self.sync_hover();
            self.sync_regions(false);
            self.update_cursor_icon(hovered);
        }
        if held.hidden || held.by.is_some() || lost {
            self.tell_capture(held.id, CaptureEvent::Changed(false));
        }
    }

    /// Nothing is under a pointer that is not shown.
    fn pointer_hidden(&mut self) {
        if let Some(held) = self.win.capture.held.as_mut() {
            held.hidden = true;
        }
        self.win.hover.left();
        self.follow_hover_cards(false);
        self.sync_hover();
        self.sync_regions(false);
        self.update_cursor_icon(None);
    }

    /// The system says whether it holds the pointer: an answer, or a change of its own.
    #[cfg_attr(not(any(web, android, test)), allow(dead_code))]
    pub(super) fn capture_answered(&mut self, on: bool) {
        let capture = &mut self.win.capture;
        if !on && std::mem::take(&mut capture.leaving) {
            return;
        }
        match (capture.held.as_mut(), on) {
            (Some(held), true) if !held.locked => {
                held.locked = true;
                let (id, waited) = (held.id, held.by.is_none());
                self.pointer_hidden();
                if waited {
                    self.tell_capture(id, CaptureEvent::Changed(true));
                }
            }
            // A drag goes on with the movements of the pointer.
            (Some(held), false) if !held.locked && held.by.is_some() => {}
            (Some(held), false) => {
                held.locked = false;
                self.end_capture(true);
            }
            // It came once nothing wanted it any more.
            (None, true) => {
                capture.leaving = true;
                self.ask_unlock();
            }
            _ => {}
        }
    }

    fn tell_capture(&mut self, id: WidgetId, event: CaptureEvent) {
        let message = frame_widget(&self.win.tree, &self.win.ui, id)
            .and_then(|widget| widget.on_capture_event(event));
        if let Some(message) = message {
            self.dispatch(message);
            self.request_redraw();
        }
    }

    /// Tells how far the mouse went since the last time: once a turn of the loop, as a mouse says
    /// so up to eight thousand times a second.
    pub(super) fn flush_capture(&mut self) {
        #[cfg(windows)]
        self.read_places();
        let delta = std::mem::take(&mut self.win.capture.moved);
        let Some(id) = self.win.capture.held.as_ref().map(|held| held.id) else {
            return;
        };
        if delta != Point::default() {
            let motion = CapturedMotion {
                delta,
                buttons: self.win.capture.ours,
                modifiers: self.key_modifiers(),
            };
            self.tell_capture(id, CaptureEvent::Move(motion));
        }
    }

    /// The places of a mouse that says where it is, made into movements (milestone 1072).
    #[cfg(windows)]
    fn read_places(&mut self) {
        use crate::absolute_mouse;
        if !self.win.capture.locked() {
            return;
        }
        let places = absolute_mouse::places();
        if places.is_empty() {
            return;
        }
        let scale = self.total_scale();
        let capture = &mut self.win.capture;
        for at in places {
            let (x, y) = capture.places.read(at);
            capture.moved(x as f32 / scale, y as f32 / scale);
        }
        let window = self.win.window.as_ref();
        if let Some(area) = window.and_then(|window| absolute_mouse::window_area(window)) {
            // winit holds it on one pixel, where it could not be sent.
            absolute_mouse::keep_in(area);
            if let Some(to) = capture.places.send(area, std::time::Instant::now()) {
                absolute_mouse::put(to);
            }
        }
    }

    /// The mouse, before anything else hears it: whether a capture has this event.
    pub(super) fn capture_hears(&mut self, event: &PointerEvent) -> bool {
        if event.touch {
            return false;
        }
        match event.kind {
            PointerKind::Down => self.capture_button(PointerButton::Primary, true),
            PointerKind::Up => self.capture_button(PointerButton::Primary, false),
            PointerKind::Move => self.capture_move(event.position),
            // The stream of the pointer ends as the one of the mouse begins.
            PointerKind::Cancel => {
                self.win.capture.press = None;
                self.win.capture.takes()
            }
        }
    }

    /// A button went down or came up: whether a capture has it.
    pub(super) fn capture_button(&mut self, button: PointerButton, down: bool) -> bool {
        match down {
            true => self.capture_down(button),
            false => self.capture_up(button),
        }
    }

    fn capture_down(&mut self, button: PointerButton) -> bool {
        self.win.capture.press = None;
        if self.win.capture.takes() {
            // Told again by a system that begins a new stream, or for the first time.
            if !self.win.capture.ours.contains(button) {
                self.win.capture.ours = self.win.capture.ours | button.into();
                self.tell_captured_button(button, true);
            }
            return true;
        }
        let at = self.win.cursor;
        let Some(ui) = self.win.ui.as_ref() else {
            return false;
        };
        // A click on the widget that lost it takes it again, and does nothing else.
        let lost = ui
            .active_capture()
            .filter(|(id, whole)| self.win.capture.lost == Some(*id) && whole.contains(at))
            .filter(|(id, _)| ui.hit(at).is_none_or(|hit| hit == *id));
        if let Some((id, whole)) = lost {
            self.win.capture.keep_quiet(button);
            self.begin_capture(id, None, whole);
            return true;
        }
        self.win.capture.press = ui.capture_at(at, button).map(|id| (button, id, at));
        false
    }

    fn capture_up(&mut self, button: PointerButton) -> bool {
        let capture = &mut self.win.capture;
        if capture
            .press
            .is_some_and(|(pressed, _, _)| pressed == button)
        {
            capture.press = None;
        }
        if !capture.ours.contains(button) {
            return false;
        }
        self.flush_capture();
        let capture = &mut self.win.capture;
        capture.ours = capture.ours.without(button.into());
        let quiet = capture.quiet.contains(button);
        capture.quiet = capture.quiet.without(button.into());
        match capture.held.as_ref().map(|held| held.by) {
            Some(by) if by == Some(button) => self.end_capture(false),
            Some(_) if !quiet => self.tell_captured_button(button, false),
            _ => {}
        }
        true
    }

    fn tell_captured_button(&mut self, button: PointerButton, down: bool) {
        self.flush_capture();
        let event = CapturedButton {
            button,
            down,
            buttons: self.win.capture.ours,
            modifiers: self.key_modifiers(),
        };
        if let Some(held) = &self.win.capture.held {
            self.tell_capture(held.id, CaptureEvent::Button(event));
        }
    }

    fn capture_move(&mut self, at: Point) -> bool {
        if let Some((button, id, from)) = self.win.capture.press {
            if (at.x - from.x).hypot(at.y - from.y) <= SLOP || !self.free_to_capture(id, button) {
                return false;
            }
            self.win.capture.press = None;
            // What the press was doing ends here, without having been a click.
            match button {
                PointerButton::Primary => self.pointer_event(PointerEvent {
                    kind: PointerKind::Cancel,
                    position: from,
                    touch: false,
                }),
                _ => self.drop_button(button),
            }
            self.win.capture.keep_quiet(button);
            self.win.cursor = at;
            self.begin_capture(id, Some(button), Rect::new(at.x, at.y, 0.0, 0.0));
            self.win.capture.moved = Point::new(at.x - from.x, at.y - from.y);
            return true;
        }
        let capture = &mut self.win.capture;
        let takes = capture.takes();
        if let Some(held) = capture.held.as_mut().filter(|held| takes && !held.locked) {
            let gone = Point::new(at.x - held.last.x, at.y - held.last.y);
            held.last = at;
            capture.moved = Point::new(capture.moved.x + gone.x, capture.moved.y + gone.y);
            self.win.cursor = at;
        }
        takes
    }

    /// Whether the press under way is nobody's inside the widget `id`: not a button's, a slider's,
    /// a field's.
    fn free_to_capture(&self, id: WidgetId, button: PointerButton) -> bool {
        let pressed = self.win.runtime.input.pressed;
        button != PointerButton::Primary
            || (self.win.drag.is_none() && pressed.is_none_or(|pressed| pressed == id))
    }

    /// The wheel turned by `dx`, `dy`, as winit counts them: whether a capture has it.
    pub(super) fn capture_wheel(&mut self, dx: f32, dy: f32, precise: bool) -> bool {
        if !self.win.capture.takes() {
            return false;
        }
        self.flush_capture();
        if let Some(held) = &self.win.capture.held {
            let (id, at) = (held.id, self.win.cursor);
            let whole = self.win.ui.as_ref().and_then(|ui| ui.widget_rect(id));
            let corner = whole.map_or(Point::default(), |rect| Point::new(rect.x, rect.y));
            let event = frus_widgets::WheelEvent {
                local: Point::new(at.x - corner.x, at.y - corner.y),
                delta: Point::new(0.0 - dx, 0.0 - dy),
                precise,
                modifiers: self.key_modifiers(),
            };
            self.tell_capture(id, CaptureEvent::Wheel(event));
        }
        true
    }

    /// Asks the system to hold the pointer, hidden: where it is, or `to`.
    fn lock_pointer(&mut self, to: Option<Point>) -> Lock {
        #[cfg(test)]
        if let Some(answer) = self.win.capture.answer {
            return answer;
        }
        #[cfg(android)]
        {
            let _ = to;
            match crate::pointer_lock::ask(true) {
                true => Lock::Later,
                false => Lock::Refused,
            }
        }
        #[cfg(not(android))]
        {
            use winit::window::CursorGrabMode;
            let Some(window) = self.win.window.as_ref() else {
                return Lock::Now;
            };
            if let Some(to) = to {
                let scale = self.total_scale();
                let to = winit::dpi::PhysicalPosition::new(to.x * scale, to.y * scale);
                let _ = window.set_cursor_position(to);
            }
            let mut held = window.set_cursor_grab(CursorGrabMode::Locked);
            // X11 only keeps the pointer on the window. That is enough: the movements are the
            // mouse's own, and go on at the edge. It gives each one twice to the client that holds
            // the pointer: as the holder, and as one that listens to the screen.
            let confined = held.is_err();
            if confined {
                held = window.set_cursor_grab(CursorGrabMode::Confined);
            }
            (self.win.capture.doubled, self.win.capture.single) = (confined, None);
            #[cfg(windows)]
            if held.is_ok() {
                let at = crate::absolute_mouse::capture();
                self.win.capture.places = crate::absolute_mouse::Track::new(at);
            }
            match held {
                Ok(()) if cfg!(web) => Lock::Later,
                Ok(()) => Lock::Now,
                Err(err) => {
                    log::warn!("the mouse is not captured: {err}");
                    Lock::Refused
                }
            }
        }
    }

    fn unlock_pointer(&mut self, held: &Held) {
        self.win.capture.leaving = held.locked && cfg!(any(web, android, test));
        // Wayland only takes a place for a pointer it holds, and Windows for one it does not.
        self.put_pointer(held);
        self.ask_unlock();
        #[cfg(windows)]
        if held.locked {
            crate::absolute_mouse::release();
        }
        self.put_pointer(held);
    }

    fn put_pointer(&self, held: &Held) {
        if let Some(window) = self.win.window.as_ref().filter(|_| held.locked) {
            let scale = self.total_scale();
            let at = winit::dpi::PhysicalPosition::new(held.at.x * scale, held.at.y * scale);
            let _ = window.set_cursor_position(at);
        }
    }

    fn ask_unlock(&self) {
        #[cfg(android)]
        crate::pointer_lock::ask(false);
        #[cfg(not(android))]
        if let Some(window) = self.win.window.as_ref() {
            let _ = window.set_cursor_grab(winit::window::CursorGrabMode::None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::Driver;
    use super::Lock;
    use crate::{Application, Command};
    use frus_widgets::{
        Button, CapturedButton, CapturedMotion, Container, Cursor, Dialog, Flex, GestureDetector,
        Listener, ListenerEventKind as Raw, MouseRegion, Point, PointerButton, PointerCapture,
        Stack, Theme, WheelEvent, Widget,
    };
    use PointerButton::{Middle, Primary, Secondary};

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Went(f32, f32),
        Pressed(PointerButton, bool),
        Wheel(f32),
        Held(bool),
        Raw(Raw),
        Menu,
        Tap,
        Over(bool),
    }

    /// A scene under 40 px of something else, with a button in its corner.
    #[derive(Default)]
    struct Page {
        playing: bool,
        paused: bool,
        gone: bool,
        heard: Vec<Msg>,
    }

    impl Application for Page {
        type Message = Msg;

        fn update(&mut self, message: Msg) -> Command<Msg> {
            self.heard.push(message);
            Command::none()
        }

        fn view(&self, _theme: &Theme) -> Box<dyn Widget<Msg>> {
            let ground = Listener::new(Container::new().width(300.0).height(300.0), |event| {
                (event.kind != Raw::Hover).then_some(Msg::Raw(event.kind))
            });
            let inside = Stack::new()
                .layer(ground)
                .layer(Button::new("Shop").on_press(Msg::Tap));
            let scene = MouseRegion::new(
                GestureDetector::new(
                    PointerCapture::new(inside)
                        .active(self.playing)
                        .while_held(frus_widgets::PointerButtons::PRIMARY | Secondary.into())
                        .on_move(|motion: CapturedMotion| Msg::Went(motion.delta.x, motion.delta.y))
                        .on_button(|button: CapturedButton| {
                            Msg::Pressed(button.button, button.down)
                        })
                        .on_wheel(|wheel: WheelEvent| Msg::Wheel(wheel.delta.y))
                        .on_change(Msg::Held),
                )
                .on_secondary_tap(Msg::Menu),
            )
            .on_enter(|_| Msg::Over(true))
            .on_exit(|_| Msg::Over(false));
            let mut page = Flex::column().child(Container::new().width(300.0).height(40.0));
            if !self.gone {
                page = page.child(scene);
            }
            let dialog = Container::new().width(100.0).height(100.0);
            Box::new(Dialog::new(self.paused).child(dialog).body(page))
        }
    }

    struct Trial(Driver<Page>);

    impl Trial {
        fn new(answer: Lock) -> Self {
            let mut driver = Driver::new(Page::default(), 400.0, 400.0);
            driver.run(0.2);
            driver.shell_mut().win.capture.answer = Some(answer);
            Self(driver)
        }

        fn set(&mut self, change: impl FnOnce(&mut Page)) {
            change(&mut self.0.shell_mut().app);
            self.0.shell_mut().win.build_dirty = true;
            self.0.run(0.3);
        }

        /// What was said, less what the press itself and the hover say.
        fn heard(&mut self) -> Vec<Msg> {
            self.0.shell_mut().flush_capture();
            let mut heard = std::mem::take(&mut self.0.shell_mut().app.heard);
            heard.retain(|msg| !matches!(msg, Msg::Over(_) | Msg::Raw(Raw::Down | Raw::Move)));
            heard
        }

        fn answered(&mut self, on: bool) {
            self.0.shell_mut().capture_answered(on);
            self.0.run(0.1);
        }
    }

    fn at(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn a_drag_takes_the_mouse_and_a_click_does_not() {
        let mut page = Trial::new(Lock::Now);
        page.0.press_button(Secondary, at(200.0, 240.0));
        page.0.move_mouse(at(203.0, 240.0));
        assert_eq!(page.heard(), [], "the menu waits");
        page.0.release_button(Secondary, at(203.0, 240.0));
        assert_eq!(page.heard(), [Msg::Menu]);

        for button in [Primary, Secondary] {
            page.0.press_button(button, at(200.0, 240.0));
            page.0.move_mouse(at(210.0, 240.0));
            assert_eq!(page.0.cursor_shown(), Cursor::None);
            page.0.move_captured(-5000.0, 30.0);
            page.0.run(0.1);
            // The pointer itself says nothing.
            page.0.move_mouse(at(20.0, 20.0));
            page.0.press_button(Middle, at(20.0, 20.0));
            page.0.release_button(Middle, at(20.0, 20.0));
            page.0.wheel(at(20.0, 20.0), -40.0);
            page.0.release_button(button, at(20.0, 20.0));
            page.0.move_captured(7.0, 7.0);
            let heard = page.heard();
            let mut wanted = vec![
                Msg::Held(true),
                Msg::Went(-4990.0, 30.0),
                Msg::Pressed(Middle, true),
                Msg::Pressed(Middle, false),
                Msg::Wheel(40.0),
                Msg::Held(false),
            ];
            if button == Primary {
                wanted.insert(0, Msg::Raw(Raw::Cancel));
            }
            assert_eq!(heard, wanted, "{button:?}");
            assert_ne!(page.0.cursor_shown(), Cursor::None);
        }
    }

    #[test]
    fn movements_that_come_twice_count_once() {
        let mut page = Trial::new(Lock::Now);
        page.set(|page| page.playing = true);
        page.0.shell_mut().win.capture.doubled = true;
        for x in [3.0, 3.0, 3.0, 3.0, 5.0, 5.0, -1.0, -1.0] {
            page.0.shell_mut().captured_mouse_moved(x, 0.0);
        }
        assert_eq!(page.heard(), [Msg::Held(true), Msg::Went(10.0, 0.0)]);
    }

    #[test]
    fn a_press_on_a_button_inside_is_the_buttons() {
        let mut page = Trial::new(Lock::Now);
        page.0.press_button(Primary, at(20.0, 55.0));
        page.0.move_mouse(at(30.0, 55.0));
        page.0.release_button(Primary, at(30.0, 55.0));
        assert!(page.heard().contains(&Msg::Tap));
    }

    #[test]
    fn the_application_takes_it_and_gives_it_back() {
        let mut page = Trial::new(Lock::Now);
        page.0.move_mouse(at(100.0, 200.0));
        page.set(|page| page.playing = true);
        assert_eq!(page.heard(), [Msg::Held(true)]);
        // A click presses nothing of what is under the pointer that is not shown.
        page.0.press_button(Primary, at(100.0, 200.0));
        page.0.release_button(Primary, at(100.0, 200.0));
        let click = [Msg::Pressed(Primary, true), Msg::Pressed(Primary, false)];
        assert_eq!(page.heard(), click);
        // A dialog over it gives the pointer back for as long as it is open.
        page.set(|page| page.paused = true);
        assert_eq!(page.heard(), [Msg::Held(false)]);
        page.set(|page| page.paused = false);
        assert_eq!(page.heard(), [Msg::Held(true)]);
        page.set(|page| page.gone = true);
        assert_eq!(page.heard(), [], "nobody is left to hear it");
        assert_ne!(page.0.cursor_shown(), Cursor::None);
        page.set(|page| page.gone = false);
        page.set(|page| page.playing = false);
        assert_eq!(page.heard(), [Msg::Held(true), Msg::Held(false)]);
    }

    #[test]
    fn once_lost_it_waits_for_a_click() {
        let mut page = Trial::new(Lock::Now);
        page.set(|page| page.playing = true);
        page.0.leave();
        page.0.run(0.3);
        assert_eq!(page.heard(), [Msg::Held(true), Msg::Held(false)]);
        // Beside it, no.
        page.0.press_button(Primary, at(100.0, 20.0));
        page.0.release_button(Primary, at(100.0, 20.0));
        assert_eq!(page.heard(), []);
        page.0.press_button(Primary, at(200.0, 240.0));
        page.0.release_button(Primary, at(200.0, 240.0));
        assert_eq!(page.heard(), [Msg::Held(true)]);
    }

    #[test]
    fn a_system_that_answers_later() {
        let mut page = Trial::new(Lock::Later);
        page.set(|page| page.playing = true);
        assert_eq!(page.heard(), []);
        page.answered(true);
        page.0.move_captured(3.0, 0.0);
        assert_eq!(page.heard(), [Msg::Held(true), Msg::Went(3.0, 0.0)]);
        // Given back by the application: the system says so, which is no news.
        page.set(|page| page.playing = false);
        page.set(|page| page.playing = true);
        page.answered(false);
        page.answered(true);
        assert_eq!(page.heard(), [Msg::Held(false), Msg::Held(true)]);
        // Taken by the person.
        page.answered(false);
        assert_eq!(page.heard(), [Msg::Held(false)]);
        assert_ne!(page.0.cursor_shown(), Cursor::None);
        // Refused: a browser with no click.
        page.set(|page| page.playing = false);
        page.set(|page| page.playing = true);
        page.answered(false);
        assert_eq!(page.heard(), [Msg::Held(false)]);
    }

    #[test]
    fn a_drag_goes_on_where_the_system_refuses() {
        for answer in [Lock::Refused, Lock::Later] {
            let mut page = Trial::new(answer);
            page.0.press_button(Secondary, at(200.0, 240.0));
            page.0.move_mouse(at(210.0, 240.0));
            if answer == Lock::Later {
                page.answered(false);
            }
            page.heard();
            assert_ne!(page.0.cursor_shown(), Cursor::None);
            page.0.move_mouse(at(225.0, 230.0));
            page.0.release_button(Secondary, at(225.0, 230.0));
            assert_eq!(page.heard(), [Msg::Went(15.0, -10.0), Msg::Held(false)]);
        }
        let mut page = Trial::new(Lock::Refused);
        page.set(|page| page.playing = true);
        assert_eq!(page.heard(), [Msg::Held(false)], "told once");
    }
}
