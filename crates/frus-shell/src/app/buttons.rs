// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The buttons of the mouse other than the main one (milestone 1068).
//!
//! The main button is a pointer like a finger, with taps, scrolls and long presses, in `app.rs`.
//! Each of the others is a press of its own beside it: a click, or a drag of the widget that asks
//! for one.

use frus_widgets::{PanEvent, PointerButton, PointerButtons};

use super::*;

/// How far a button goes before it drags, in logical pixels: what Windows takes for a drag. More than
/// for the main button, whose click is not lost with it: a menu would not open for a hand that
/// shook.
const BUTTON_SLOP: f32 = 4.0;

/// What the other buttons are doing on the window.
#[derive(Default)]
pub(super) struct Buttons {
    held: PointerButtons,
    presses: Vec<Press>,
}

/// One button held.
struct Press {
    button: PointerButton,
    /// The widget that is dragged with it, if one is.
    target: Option<WidgetId>,
    /// A drag may begin with it, of that widget or of the whole mouse (milestone 1071): its click
    /// waits for it to lift.
    waits: bool,
    from: Point,
    last: Point,
    /// It has gone too far to be a click.
    moved: bool,
    velocity: VelocityTracker,
    /// When it went down: on the wall's clock, and on a test driver's.
    since: (Instant, f32),
}

/// The button winit names, if frus has it.
pub(super) fn button_of(button: MouseButton) -> Option<PointerButton> {
    Some(match button {
        MouseButton::Left => PointerButton::Primary,
        MouseButton::Right => PointerButton::Secondary,
        MouseButton::Middle => PointerButton::Middle,
        MouseButton::Back => PointerButton::Back,
        MouseButton::Forward => PointerButton::Forward,
        MouseButton::Other(_) => return None,
    })
}

impl<A: Application> App<A> {
    /// The buttons of the mouse held, `primary` being whether the main one is.
    pub(super) fn buttons_held(&self, primary: bool) -> PointerButtons {
        match primary {
            true => self.win.buttons.held | PointerButtons::PRIMARY,
            false => self.win.buttons.held,
        }
    }

    /// A button other than the main one went down or came up, where the pointer is.
    pub(super) fn other_button(&mut self, button: PointerButton, down: bool) {
        if self.capture_button(button, down) {
            return;
        }
        match down {
            true => self.other_button_down(button),
            false => self.other_button_up(button),
        }
    }

    fn other_button_down(&mut self, button: PointerButton) {
        // It never came up, as far as this window was told.
        if self.win.buttons.held.contains(button) {
            self.drop_button(button);
        }
        let at = self.win.cursor;
        self.win.buttons.held = self.win.buttons.held | button.into();
        self.route_listeners(PointerKind::Down, None, button, at);
        let target = self
            .win
            .ui
            .as_ref()
            .and_then(|ui| ui.button_pan_at(at, button));
        // The click of the secondary button answers as it goes down, unless it may be the
        // beginning of a drag.
        let waits = target.is_some() || self.win.capture.may_begin();
        if button == PointerButton::Secondary && !waits {
            self.context_click();
        }
        let velocity = self
            .app
            .scroll_behavior()
            .velocity_tracker(&self.win.themes.displayed(&self.app));
        let mut press = Press {
            button,
            target,
            waits,
            from: at,
            last: at,
            moved: false,
            velocity,
            since: (self.input_now(), self.driver_now()),
        };
        press.velocity.add_position(0.0, at);
        self.win.buttons.presses.push(press);
    }

    /// The driver's clock, which stands still without one.
    fn driver_now(&self) -> f32 {
        self.win.gesture_clock.map_or(0.0, |(now, _)| now)
    }

    /// Seconds since `press` went down.
    fn button_age(&self, press: &Press) -> f32 {
        match self.win.gesture_clock {
            Some((now, _)) => now - press.since.1,
            None => self
                .input_now()
                .saturating_duration_since(press.since.0)
                .as_secs_f32(),
        }
    }

    /// The mouse moved to `at`, with these buttons held or none.
    pub(super) fn drag_buttons(&mut self, at: Point) {
        let mut presses = std::mem::take(&mut self.win.buttons.presses);
        for press in &mut presses {
            let began =
                !press.moved && (at.x - press.from.x).hypot(at.y - press.from.y) > BUTTON_SLOP;
            press.moved |= began;
            let Some(id) = press.target.filter(|_| press.moved) else {
                continue;
            };
            let age = self.button_age(press);
            press.velocity.add_position(age, at);
            if began {
                let local = self.pan_local(id, press.from);
                self.send_button_pan(id, press.button, PanEvent::Start { local });
            }
            let delta = Point::new(at.x - press.last.x, at.y - press.last.y);
            press.last = at;
            if delta.x != 0.0 || delta.y != 0.0 {
                let local = self.pan_local(id, at);
                self.send_button_pan(id, press.button, PanEvent::Update { local, delta });
            }
        }
        // What was sent does not press a button.
        self.win.buttons.presses = presses;
    }

    fn other_button_up(&mut self, button: PointerButton) {
        // One that went down in another window, or before this one lost the pointer.
        if !self.win.buttons.held.contains(button) {
            return;
        }
        let at = self.win.cursor;
        self.win.buttons.held = self.win.buttons.held.without(button.into());
        self.route_listeners(PointerKind::Up, None, button, at);
        let Some(press) = self.take_press(button) else {
            return;
        };
        match (press.target, press.moved) {
            (Some(id), true) => {
                let estimate = press.velocity.estimate(self.button_age(&press));
                let estimate = estimate.unwrap_or(VelocityEstimate::STILL);
                let (x, y) = fling_velocity(estimate, PRECISE_SLOP);
                let velocity = thrown(Point::new(x, y));
                self.send_button_pan(id, button, PanEvent::End { velocity });
            }
            (_, false) if press.waits && button == PointerButton::Secondary => self.context_click(),
            (_, false) => {
                let message = self
                    .win
                    .ui
                    .as_ref()
                    .and_then(|ui| ui.button_tap_at(at, button))
                    .and_then(|id| frame_widget(&self.win.tree, &self.win.ui, id))
                    .and_then(|widget| widget.on_button_tap(button));
                if let Some(message) = message {
                    self.dispatch(message);
                    self.request_redraw();
                }
            }
            (None, true) => {}
        }
    }

    fn take_press(&mut self, button: PointerButton) -> Option<Press> {
        let presses = &mut self.win.buttons.presses;
        let at = presses.iter().position(|press| press.button == button)?;
        Some(presses.remove(at))
    }

    /// Gives up what `button` was doing: its end will not be heard.
    pub(super) fn drop_button(&mut self, button: PointerButton) {
        self.win.buttons.held = self.win.buttons.held.without(button.into());
        self.route_listeners(PointerKind::Cancel, None, button, self.win.cursor);
        if let Some(press) = self.take_press(button) {
            if let Some(id) = press.target.filter(|_| press.moved) {
                let velocity = Point::new(0.0, 0.0);
                self.send_button_pan(id, button, PanEvent::End { velocity });
            }
        }
    }

    /// The window lost the pointer: gives up every button but the main one.
    pub(super) fn drop_buttons(&mut self) {
        while let Some(press) = self.win.buttons.presses.last() {
            self.drop_button(press.button);
        }
    }

    fn send_button_pan(&mut self, id: WidgetId, button: PointerButton, event: PanEvent) {
        let message = frame_widget(&self.win.tree, &self.win.ui, id)
            .and_then(|widget| widget.on_button_pan(button, event));
        if let Some(message) = message {
            self.dispatch(message);
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::Driver;
    use crate::{Application, Command};
    use frus_widgets::{
        Container, Flex, GestureDetector, Listener, ListenerEvent, ListenerEventKind as Raw,
        PanEvent, Point, PointerButton, PointerButtons, Theme, Widget,
    };
    use std::cell::RefCell;
    use std::rc::Rc;
    use PointerButton::{Back, Middle, Primary, Secondary};

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Tap(&'static str),
        Carry(PanEvent),
        Turn(PanEvent),
        Raw(Raw, Option<PointerButton>, PointerButtons, Point),
    }

    type Build = fn() -> Box<dyn Widget<Msg>>;

    struct Page {
        build: Build,
        heard: Rc<RefCell<Vec<Msg>>>,
    }

    impl Application for Page {
        type Message = Msg;

        fn update(&mut self, message: Msg) -> Command<Msg> {
            self.heard.borrow_mut().push(message);
            Command::none()
        }

        fn view(&self, _theme: &Theme) -> Box<dyn Widget<Msg>> {
            (self.build)()
        }
    }

    struct Trial {
        driver: Driver<Page>,
        heard: Rc<RefCell<Vec<Msg>>>,
    }

    impl Trial {
        fn new(build: Build) -> Self {
            let heard = Rc::new(RefCell::new(Vec::new()));
            let page = Page {
                build,
                heard: heard.clone(),
            };
            let mut driver = Driver::new(page, 400.0, 400.0);
            driver.run(0.2);
            Self { driver, heard }
        }

        fn down(&mut self, button: PointerButton, x: f32, y: f32) {
            self.driver.press_button(button, Point::new(x, y));
        }
        fn to(&mut self, x: f32, y: f32) {
            self.driver.move_mouse(Point::new(x, y));
        }
        fn up(&mut self, button: PointerButton, x: f32, y: f32) {
            self.driver.release_button(button, Point::new(x, y));
        }
        fn heard(&mut self) -> Vec<Msg> {
            std::mem::take(&mut self.heard.borrow_mut())
        }
    }

    fn pad(side: f32) -> Container<Msg> {
        Container::new().width(side).height(side)
    }

    fn at(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    /// 40 px down: a map 300×300, carried with the main button and turned with the right one, with
    /// a marker of its own menu in its corner.
    fn map() -> Box<dyn Widget<Msg>> {
        let marker = GestureDetector::new(pad(50.0)).on_secondary_tap(Msg::Tap("marker"));
        Box::new(
            Flex::column().child(pad(40.0)).child(
                GestureDetector::new(pad(300.0).child(marker))
                    .on_button_pan(Primary, Msg::Carry)
                    .on_button_pan(Secondary, Msg::Turn)
                    .on_secondary_tap(Msg::Tap("menu"))
                    .on_button_tap(Middle, Msg::Tap("middle")),
            ),
        )
    }

    #[test]
    fn the_right_button_drags_and_the_menu_waits() {
        let mut page = Trial::new(map);
        // A click: nothing as it goes down, and the menu as it lifts where it was.
        page.down(Secondary, 200.0, 240.0);
        assert_eq!(page.heard(), []);
        page.to(202.0, 240.0);
        page.up(Secondary, 202.0, 240.0);
        assert_eq!(page.heard(), [Msg::Tap("menu")]);
        // What is inside has its own, as without the drag.
        page.down(Secondary, 20.0, 60.0);
        page.up(Secondary, 20.0, 60.0);
        assert_eq!(page.heard(), [Msg::Tap("marker")]);
        // A drag: no menu, and it goes on out of the map.
        page.down(Secondary, 200.0, 240.0);
        page.to(210.0, 240.0);
        page.driver.run(0.1);
        page.to(210.0, 20.0);
        page.driver.run(0.5);
        page.up(Secondary, 210.0, 20.0);
        let still = PanEvent::End {
            velocity: at(0.0, 0.0),
        };
        assert_eq!(
            page.heard(),
            [
                Msg::Turn(PanEvent::Start {
                    local: at(200.0, 200.0)
                }),
                Msg::Turn(PanEvent::Update {
                    local: at(210.0, 200.0),
                    delta: at(10.0, 0.0)
                }),
                Msg::Turn(PanEvent::Update {
                    local: at(210.0, -20.0),
                    delta: at(0.0, -220.0)
                }),
                Msg::Turn(still),
            ]
        );
        // Outside the map the button is nobody's.
        page.down(Secondary, 390.0, 20.0);
        page.to(200.0, 200.0);
        page.up(Secondary, 200.0, 200.0);
        assert_eq!(page.heard(), []);
    }

    #[test]
    fn a_throw_has_its_speed() {
        let mut page = Trial::new(map);
        page.down(Secondary, 100.0, 240.0);
        for step in 1..=10 {
            page.driver.frame(0.01);
            page.to(100.0 + step as f32 * 5.0, 240.0);
        }
        page.up(Secondary, 150.0, 240.0);
        let Some(Msg::Turn(PanEvent::End { velocity })) = page.heard().pop() else {
            panic!("no end");
        };
        assert!((velocity.x - 500.0).abs() < 30.0, "{velocity:?}");
        assert!(velocity.y.abs() < 1.0);
    }

    #[test]
    fn two_buttons_drag_at_once() {
        let mut page = Trial::new(map);
        page.down(Primary, 100.0, 240.0);
        page.down(Secondary, 100.0, 240.0);
        page.to(120.0, 240.0);
        page.up(Primary, 120.0, 240.0);
        page.to(130.0, 240.0);
        page.up(Secondary, 130.0, 240.0);
        let heard = page.heard();
        let moved = |wanted: fn(&Msg) -> Option<&PanEvent>| -> f32 {
            heard
                .iter()
                .filter_map(wanted)
                .map(|event| match event {
                    PanEvent::Update { delta, .. } => delta.x,
                    _ => 0.0,
                })
                .sum()
        };
        let carried = moved(|msg| match msg {
            Msg::Carry(event) => Some(event),
            _ => None,
        });
        let turned = moved(|msg| match msg {
            Msg::Turn(event) => Some(event),
            _ => None,
        });
        assert_eq!((carried, turned), (20.0, 30.0));
        assert!(!heard.iter().any(|msg| matches!(msg, Msg::Tap(_))));
    }

    #[test]
    fn a_middle_click_is_one_that_did_not_move() {
        let mut page = Trial::new(map);
        page.down(Middle, 200.0, 240.0);
        page.up(Middle, 200.0, 240.0);
        assert_eq!(page.heard(), [Msg::Tap("middle")]);
        page.down(Middle, 200.0, 240.0);
        page.to(230.0, 240.0);
        page.up(Middle, 200.0, 240.0);
        page.down(Back, 200.0, 240.0);
        page.up(Back, 200.0, 240.0);
        assert_eq!(page.heard(), []);
    }

    /// The window loses the mouse during a drag: it ends, without a throw, and its release
    /// afterwards is nobody's. So does a press that begins again without having ended.
    #[test]
    fn a_drag_whose_end_is_lost_ends() {
        let mut page = Trial::new(map);
        let still = Msg::Turn(PanEvent::End {
            velocity: at(0.0, 0.0),
        });
        page.down(Secondary, 100.0, 240.0);
        page.to(150.0, 240.0);
        page.driver.leave();
        assert_eq!(page.heard().last(), Some(&still));
        page.to(180.0, 240.0);
        page.up(Secondary, 180.0, 240.0);
        assert_eq!(page.heard(), []);
        page.down(Secondary, 100.0, 240.0);
        page.to(150.0, 240.0);
        page.down(Secondary, 150.0, 240.0);
        assert_eq!(page.heard().last(), Some(&still));
        page.up(Secondary, 150.0, 240.0);
        assert_eq!(page.heard(), [Msg::Tap("menu")]);
    }

    /// A menu that no drag waits for opens as the button goes down, as it always did.
    #[test]
    fn a_menu_alone_opens_at_once() {
        let mut page = Trial::new(|| {
            Box::new(GestureDetector::new(pad(300.0)).on_secondary_tap(Msg::Tap("menu")))
        });
        page.down(Secondary, 100.0, 100.0);
        assert_eq!(page.heard(), [Msg::Tap("menu")]);
        page.to(150.0, 100.0);
        page.up(Secondary, 150.0, 100.0);
        assert_eq!(page.heard(), []);
    }

    fn raw(event: ListenerEvent) -> Option<Msg> {
        Some(Msg::Raw(
            event.kind,
            event.button,
            event.buttons,
            event.local,
        ))
    }

    #[test]
    fn a_listener_follows_each_button_it_asks_for() {
        let mut page = Trial::new(|| {
            Box::new(
                Listener::new(pad(100.0), raw)
                    .buttons(PointerButtons::PRIMARY | PointerButtons::MIDDLE),
            )
        });
        let (none, left) = (PointerButtons::NONE, PointerButtons::PRIMARY);
        let middle = PointerButtons::MIDDLE;
        let spot = at(50.0, 50.0);
        page.to(50.0, 50.0);
        page.down(Middle, 50.0, 50.0);
        page.down(Primary, 50.0, 50.0);
        page.to(150.0, 50.0);
        let out = at(150.0, 50.0);
        page.up(Middle, 150.0, 50.0);
        page.to(160.0, 50.0);
        page.up(Primary, 160.0, 50.0);
        page.to(170.0, 50.0);
        assert_eq!(
            page.heard(),
            [
                Msg::Raw(Raw::Hover, None, none, spot),
                Msg::Raw(Raw::Down, Some(Middle), middle, spot),
                Msg::Raw(Raw::Down, Some(Primary), left | middle, spot),
                Msg::Raw(Raw::Move, None, left | middle, out),
                Msg::Raw(Raw::Up, Some(Middle), left, out),
                Msg::Raw(Raw::Move, None, left, at(160.0, 50.0)),
                Msg::Raw(Raw::Up, Some(Primary), none, at(160.0, 50.0)),
            ]
        );
        // The window loses the mouse: what was held is called off.
        page.down(Middle, 50.0, 50.0);
        page.heard();
        page.driver.leave();
        assert_eq!(
            page.heard(),
            [Msg::Raw(Raw::Cancel, Some(Middle), none, spot)]
        );
    }

    /// One that asks for nothing hears the main button as before: the right one held is no press
    /// of its, and the mouse goes on hovering.
    #[test]
    fn a_listener_hears_the_main_button_alone_by_default() {
        let mut page = Trial::new(|| Box::new(Listener::new(pad(100.0), raw)));
        page.to(50.0, 50.0);
        page.heard();
        page.down(Secondary, 50.0, 50.0);
        page.to(60.0, 50.0);
        page.up(Secondary, 60.0, 50.0);
        assert_eq!(
            page.heard(),
            [Msg::Raw(
                Raw::Hover,
                None,
                PointerButtons::SECONDARY,
                at(60.0, 50.0)
            )]
        );
    }
}
