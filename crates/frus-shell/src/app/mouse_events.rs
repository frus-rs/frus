// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! A mouse as Android tells of it, made into the events of a desktop's (milestone 1069).
//!
//! Android has one stream for everything that points. A mouse hovers, goes **down** with its first
//! button and **up** with its last, and each event says which buttons are held. What changed is
//! read by comparing them: that holds whatever version of Android wrote the events, and with an
//! event missed.
//!
//! Nothing here calls Android, so that it is tested on any machine.

use frus_widgets::PointerButton;

/// What one event of the stream is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum MouseAction {
    /// The first button went down, or the fingers of a touchpad's gesture.
    Down,
    /// The last one came up.
    Up,
    /// Over the window, with a button held or none; or a button changed.
    Move,
    /// A hover ended: the mouse left the window, or a press begins.
    HoverExit,
    /// The wheel: lines to the right, and lines away from the user.
    Wheel(f32, f32),
    /// The system took the stream away.
    Cancel,
}

/// One event: what it is, where in physical pixels, and the buttons held, as `MotionEvent` has them.
#[derive(Clone, Copy, Debug)]
pub(super) struct MouseEvent {
    pub action: MouseAction,
    pub at: (f32, f32),
    pub buttons: u32,
}

/// Whose an event is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum For {
    Frus,
    /// The native view it happens over, and no one else.
    View,
    /// A finger's, to be routed as a touch.
    Finger,
}

/// What the shell does of it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum MouseStep {
    Move(f32, f32),
    Button(PointerButton, bool),
    /// Lines, both positive where the content goes right and down, as winit counts them.
    Wheel(f32, f32),
    Left,
    Cancel,
    /// How far the captured mouse went (milestone 1071).
    Captured(f32, f32),
}

/// `MotionEvent`'s bits, and the order the buttons are told of in.
const BUTTONS: [(u32, PointerButton); 5] = [
    (1, PointerButton::Primary),
    (2, PointerButton::Secondary),
    (4, PointerButton::Middle),
    (8, PointerButton::Back),
    (16, PointerButton::Forward),
];

/// The buttons that make a press: with none of them held, the stream goes up.
const PRESSING: u32 = 1 | 2 | 4;

/// The mouse so far.
#[derive(Default)]
pub(super) struct Mouse {
    buttons: u32,
    at: Option<(f32, f32)>,
    /// A hover ended, and nothing has said yet whether a press follows.
    leaving: bool,
    /// Those held when the stream was last taken away. A capture begins so, and says nothing of one
    /// let go of meanwhile.
    cut: u32,
    /// Whose the press is, from the first button down to the last one up.
    press: Option<For>,
}

impl Mouse {
    /// Reads `event` into `steps`. `over`: it is over a native view, which nothing covers there.
    ///
    /// A press that begins on a view is the view's until the last button is up, wherever the mouse
    /// goes, and one that begins on frus is frus's.
    ///
    /// A touchpad scrolls and zooms by pressing fingers Android makes up, at the pointer, with no
    /// button held: they move the content as fingers do.
    pub fn read(&mut self, event: MouseEvent, over: bool, steps: &mut Vec<MouseStep>) -> For {
        self.cut = 0;
        if event.action == MouseAction::Down {
            self.press = Some(match event.buttons & PRESSING == 0 {
                true => For::Finger,
                false if over => For::View,
                false => For::Frus,
            });
        }
        let press = self.press;
        if matches!(event.action, MouseAction::Up | MouseAction::Cancel) {
            self.press = None;
        }
        match press {
            Some(For::Finger) => {
                self.leaving = false;
                return For::Finger;
            }
            Some(For::View) => return For::View,
            _ => {}
        }
        match event.action {
            MouseAction::HoverExit => {
                self.leaving = true;
                return For::Frus;
            }
            MouseAction::Cancel => {
                self.cut = std::mem::take(&mut self.buttons);
                self.at = None;
                self.leaving = false;
                steps.push(MouseStep::Cancel);
                return For::Frus;
            }
            _ => self.leaving = false,
        }
        if self.at != Some(event.at) {
            self.at = Some(event.at);
            steps.push(MouseStep::Move(event.at.0, event.at.1));
        }
        let over = over && press.is_none();
        let held = match event.action {
            MouseAction::Up => event.buttons & !PRESSING,
            // A side button pressed on a view presses nothing: it is the view's all the same.
            _ if over => event.buttons & self.buttons,
            _ => event.buttons,
        };
        self.changed(held, steps);
        if let MouseAction::Wheel(right, away) = event.action {
            if right != 0.0 || away != 0.0 {
                steps.push(MouseStep::Wheel(0.0 - right, away));
            }
            return For::Frus;
        }
        match over {
            true => For::View,
            false => For::Frus,
        }
    }

    /// Reads an event of the captured mouse: how far it went, and the buttons held.
    pub fn captured(&mut self, moved: (f32, f32), buttons: u32, steps: &mut Vec<MouseStep>) {
        let cut = std::mem::take(&mut self.cut);
        if cut != 0 {
            // One let go of as the capture began, before its first movement.
            self.buttons = cut;
            self.changed(cut & buttons, steps);
        }
        if moved != (0.0, 0.0) {
            steps.push(MouseStep::Captured(moved.0, moved.1));
        }
        self.changed(buttons, steps);
        self.leaving = false;
        // A press that began before it ends here.
        if buttons & PRESSING == 0 {
            self.press = None;
        }
    }

    /// Tells the buttons that are not as they were.
    fn changed(&mut self, held: u32, steps: &mut Vec<MouseStep>) {
        for (bit, button) in BUTTONS {
            if (held ^ self.buttons) & bit != 0 {
                steps.push(MouseStep::Button(button, held & bit != 0));
            }
        }
        self.buttons = held;
    }

    /// Whether a press is under way.
    pub fn pressed(&self) -> bool {
        self.press.is_some()
    }

    /// Everything that waited has been read: a hover that ended with no press after it is the
    /// mouse gone.
    pub fn settle(&mut self, steps: &mut Vec<MouseStep>) {
        if std::mem::take(&mut self.leaving) {
            self.at = None;
            steps.push(MouseStep::Left);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(mouse: &mut Mouse, events: &[(MouseAction, f32, u32)]) -> Vec<MouseStep> {
        let mut steps = Vec::new();
        for &(action, x, buttons) in events {
            let event = MouseEvent {
                action,
                at: (x, 5.0),
                buttons,
            };
            assert_eq!(mouse.read(event, false, &mut steps), For::Frus);
        }
        mouse.settle(&mut steps);
        steps
    }

    #[test]
    fn a_click_is_a_button_down_and_up_and_the_pointer_never_leaves() {
        let steps = read(
            &mut Mouse::default(),
            &[
                (MouseAction::Move, 10.0, 0),
                (MouseAction::HoverExit, 10.0, 0),
                (MouseAction::Down, 10.0, 1),
                // What `ACTION_BUTTON_PRESS` adds, which says nothing new.
                (MouseAction::Move, 10.0, 1),
                (MouseAction::Move, 10.0, 0),
                (MouseAction::Up, 10.0, 0),
                (MouseAction::Move, 10.0, 0),
            ],
        );
        assert_eq!(
            steps,
            [
                MouseStep::Move(10.0, 5.0),
                MouseStep::Button(PointerButton::Primary, true),
                MouseStep::Button(PointerButton::Primary, false),
            ]
        );
    }

    #[test]
    fn a_second_button_is_told_while_the_first_is_held() {
        let steps = read(
            &mut Mouse::default(),
            &[
                (MouseAction::Down, 0.0, 2),
                (MouseAction::Move, 3.0, 2 | 4),
                (MouseAction::Move, 3.0, 4),
                // An `UP` that still says a button is held, as an injected one does.
                (MouseAction::Up, 3.0, 4),
            ],
        );
        assert_eq!(
            steps,
            [
                MouseStep::Move(0.0, 5.0),
                MouseStep::Button(PointerButton::Secondary, true),
                MouseStep::Move(3.0, 5.0),
                MouseStep::Button(PointerButton::Middle, true),
                MouseStep::Button(PointerButton::Secondary, false),
                MouseStep::Button(PointerButton::Middle, false),
            ]
        );
    }

    #[test]
    fn the_side_buttons_do_not_press_and_are_told_all_the_same() {
        let steps = read(
            &mut Mouse::default(),
            &[
                (MouseAction::Move, 0.0, 8),
                (MouseAction::Move, 0.0, 0),
                (MouseAction::Move, 0.0, 16),
            ],
        );
        assert_eq!(
            steps[1..],
            [
                MouseStep::Button(PointerButton::Back, true),
                MouseStep::Button(PointerButton::Back, false),
                MouseStep::Button(PointerButton::Forward, true),
            ]
        );
    }

    #[test]
    fn a_hover_that_ends_with_no_press_is_the_mouse_gone() {
        let mut mouse = Mouse::default();
        let steps = read(
            &mut mouse,
            &[
                (MouseAction::Move, 1.0, 0),
                (MouseAction::HoverExit, 0.0, 0),
            ],
        );
        assert_eq!(steps, [MouseStep::Move(1.0, 5.0), MouseStep::Left]);
        // Back where it was is a move again.
        let steps = read(&mut mouse, &[(MouseAction::Move, 1.0, 0)]);
        assert_eq!(steps, [MouseStep::Move(1.0, 5.0)]);
    }

    #[test]
    fn the_wheel_turns_at_the_pointer_and_sideways_the_other_way_round() {
        let steps = read(
            &mut Mouse::default(),
            &[(MouseAction::Wheel(1.0, -2.0), 7.0, 0)],
        );
        assert_eq!(
            steps,
            [MouseStep::Move(7.0, 5.0), MouseStep::Wheel(-1.0, -2.0)]
        );
    }

    #[test]
    fn a_touchpads_gesture_is_fingers_until_it_ends() {
        let mut mouse = Mouse::default();
        let mut steps = Vec::new();
        for action in [MouseAction::Down, MouseAction::Move, MouseAction::Up] {
            let event = MouseEvent {
                action,
                at: (0.0, 0.0),
                buttons: 0,
            };
            assert_eq!(mouse.read(event, true, &mut steps), For::Finger);
        }
        assert!(steps.is_empty());
        assert_eq!(
            read(&mut mouse, &[(MouseAction::Move, 0.0, 0)]),
            [MouseStep::Move(0.0, 5.0)],
            "and the pointer is the mouse's again"
        );
    }

    #[test]
    fn the_captured_mouse_says_how_far_and_keeps_its_buttons() {
        let mut mouse = Mouse::default();
        read(&mut mouse, &[(MouseAction::Down, 7.0, 2)]);
        // The system ends the press as the capture begins: the button is held all the same.
        read(&mut mouse, &[(MouseAction::Cancel, 7.0, 0)]);
        let mut steps = Vec::new();
        mouse.captured((3.0, -4.0), 2, &mut steps);
        mouse.captured((0.0, 0.0), 3, &mut steps);
        mouse.captured((0.0, 0.0), 0, &mut steps);
        assert_eq!(
            steps,
            [
                MouseStep::Captured(3.0, -4.0),
                MouseStep::Button(PointerButton::Primary, true),
                MouseStep::Button(PointerButton::Primary, false),
                MouseStep::Button(PointerButton::Secondary, false),
            ]
        );
        assert!(!mouse.pressed());
        // Let go of as it began.
        read(&mut mouse, &[(MouseAction::Down, 7.0, 1)]);
        read(&mut mouse, &[(MouseAction::Cancel, 7.0, 0)]);
        steps.clear();
        mouse.captured((1.0, 0.0), 0, &mut steps);
        let told = [
            MouseStep::Button(PointerButton::Primary, false),
            MouseStep::Captured(1.0, 0.0),
        ];
        assert_eq!(steps, told);
    }

    /// Reads one event, and says whose it is and what frus hears of it.
    fn one(
        mouse: &mut Mouse,
        action: MouseAction,
        buttons: u32,
        over: bool,
    ) -> (For, Vec<MouseStep>) {
        let mut steps = Vec::new();
        let event = MouseEvent {
            action,
            at: (buttons as f32, 5.0),
            buttons,
        };
        let whose = mouse.read(event, over, &mut steps);
        steps.retain(|step| !matches!(step, MouseStep::Move(..)));
        (whose, steps)
    }

    #[test]
    fn a_press_on_a_view_is_the_views_to_the_end() {
        let mouse = &mut Mouse::default();
        let view = (For::View, Vec::new());
        assert_eq!(one(mouse, MouseAction::Move, 0, true), view, "a hover");
        assert_eq!(one(mouse, MouseAction::Down, 2, true), view);
        assert_eq!(one(mouse, MouseAction::Move, 2, true), view);
        assert_eq!(
            one(mouse, MouseAction::Move, 3, false),
            view,
            "gone out of it"
        );
        assert!(mouse.pressed());
        assert_eq!(one(mouse, MouseAction::Up, 0, false), view);
        assert!(!mouse.pressed());
        let frus = (For::Frus, Vec::new());
        assert_eq!(
            one(mouse, MouseAction::Move, 0, false),
            frus,
            "and then over"
        );
    }

    #[test]
    fn a_press_on_frus_stays_its_own_over_a_view() {
        let mouse = &mut Mouse::default();
        let primary = |down| vec![MouseStep::Button(PointerButton::Primary, down)];
        let (frus, none) = (For::Frus, Vec::new());
        assert_eq!(
            one(mouse, MouseAction::Down, 1, false),
            (frus, primary(true))
        );
        assert_eq!(one(mouse, MouseAction::Move, 1, true), (frus, none));
        assert_eq!(one(mouse, MouseAction::Up, 0, true), (frus, primary(false)));
    }

    #[test]
    fn a_side_button_over_a_view_is_not_heard_by_frus() {
        let mouse = &mut Mouse::default();
        let view = (For::View, Vec::new());
        assert_eq!(one(mouse, MouseAction::Move, 8, true), view);
        assert_eq!(one(mouse, MouseAction::Move, 0, true), view);
        // The wheel is frus's to give, as nothing in the view may scroll with it.
        let (whose, steps) = one(mouse, MouseAction::Wheel(0.0, 1.0), 0, true);
        assert_eq!(
            (whose, steps),
            (For::Frus, vec![MouseStep::Wheel(0.0, 1.0)])
        );
    }

    #[test]
    fn a_cancelled_press_holds_nothing_after() {
        let mut mouse = Mouse::default();
        let steps = read(
            &mut mouse,
            &[(MouseAction::Down, 0.0, 1), (MouseAction::Cancel, 0.0, 0)],
        );
        assert_eq!(steps.last(), Some(&MouseStep::Cancel));
        assert_eq!(
            read(&mut mouse, &[(MouseAction::Move, 0.0, 0)]),
            [MouseStep::Move(0.0, 5.0)]
        );
    }
}
