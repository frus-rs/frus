// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Several fingers on one window (milestone 1066).
//!
//! Everything the shell does with a press — a tap, a scroll, a drag — is the work of **one**
//! pointer, and one finger has it at a time: the first. A second finger on something that
//! zooms takes the gesture from it, and the two make a scale gesture; anywhere else it waits its
//! turn, so that the first is not thrown across the screen to where the second came down.
//!
//! A touchpad's own pinch and turn (macOS), and Ctrl with the wheel — which is how a touchpad's
//! pinch arrives on Windows and in a browser — make the same gesture at the pointer.

use frus_widgets::{ScaleEnd, ScaleEvent, ScaleStart, ScaleTarget, ScaleUpdate};

use super::*;
use crate::pinch::Spread;

/// How far a step of the wheel with Ctrl held may zoom, up or down.
const MOST_WHEEL_ZOOM: f32 = 1.25;

/// The fingers on the window.
#[derive(Default)]
pub(super) struct Fingers {
    down: Vec<Finger>,
    /// The one whose press is the window's press.
    first: Option<u64>,
    /// The first finger took over from another that had done something else than tap: it goes on
    /// with a scroll, and never taps.
    late: bool,
    /// The taps of fingers that came and went while the first was still held, in order.
    taps: Vec<Point>,
    pinch: Option<Pinch>,
    pad: Option<Pad>,
}

struct Finger {
    id: u64,
    /// The number a listener knows it by: the least that no other finger down has, from 1.
    pointer: u32,
    from: Point,
    at: Point,
    moved: bool,
    /// Its end may have gone unsaid: see [`Fingers::doubt`].
    doubted: bool,
}

impl Fingers {
    /// The window was left. The end of a finger that was on it may never come, and one that is
    /// not there any more would keep the window's press from every other: those that say nothing
    /// before the next one comes down are taken to be gone.
    pub(super) fn doubt(&mut self) {
        for finger in &mut self.down {
            finger.doubted = true;
        }
    }
}

/// A scale gesture under way.
struct Pinch {
    target: ScaleTarget,
    spread: Spread,
    /// How far the point between the fingers has been carried, which a finger that comes or
    /// goes does not change: what the release velocity is read from.
    travel: Point,
    zooming: VelocityTracker,
}

/// A touchpad's gesture under way.
struct Pad {
    target: ScaleTarget,
    at: Point,
    scale: f32,
    rotation: f32,
    pinching: bool,
    turning: bool,
}

/// What a touchpad says it is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum PadGesture {
    /// Growing by this part of its size.
    Pinch(f32),
    /// Turning by these radians, clockwise.
    Turn(f32),
}

/// Whether two fingers on `target` may take over from what the first was doing: a press that
/// may still be a tap, or a drag of the target itself. A list already scrolling, a slider, a
/// lifted card keep their finger.
fn gives_way(drag: Option<&Drag>, target: WidgetId) -> bool {
    match drag {
        None => true,
        Some(Drag::Pan { id, .. }) => *id == target,
        Some(Drag::Gesture { id, moved, .. }) => !moved || *id == target,
        other => gesture_was_a_tap(other),
    }
}

impl<A: Application> App<A> {
    /// What happened to one finger. Every finger is heard by the listeners it went down in; what
    /// else comes of it is above.
    pub(super) fn finger_event(&mut self, id: u64, kind: PointerKind, at: Point) {
        if kind == PointerKind::Down {
            // A number that comes back is a finger whose end never came, too.
            let gone = |finger: &&Finger| finger.doubted || finger.id == id;
            let gone = self.win.fingers.down.iter().filter(gone);
            let gone: Vec<(u64, Point)> = gone.map(|finger| (finger.id, finger.at)).collect();
            for (id, at) in gone {
                self.finger_event(id, PointerKind::Cancel, at);
            }
        }
        let fingers = &mut self.win.fingers;
        let pointer = match kind {
            PointerKind::Down => {
                let taken = |number: u32| fingers.down.iter().any(|f| f.pointer == number);
                let pointer = (1..).find(|number| !taken(*number)).unwrap_or(1);
                fingers.down.push(Finger {
                    id,
                    pointer,
                    from: at,
                    at,
                    moved: false,
                    doubted: false,
                });
                pointer
            }
            _ => {
                let several = fingers.down.len() > 1;
                let Some(finger) = fingers.down.iter_mut().find(|finger| finger.id == id) else {
                    return;
                };
                finger.doubted = false;
                // The system says where every finger is when one of them moves.
                if kind == PointerKind::Move && several && finger.at == at {
                    return;
                }
                finger.at = at;
                finger.moved |= (at.x - finger.from.x).hypot(at.y - finger.from.y) > TOUCH_SLOP;
                finger.pointer
            }
        };
        self.route_listeners(
            kind,
            Some(pointer),
            frus_widgets::PointerButton::Primary,
            at,
        );
        match kind {
            PointerKind::Down => self.finger_down(id, at),
            PointerKind::Move => self.finger_moved(id, at),
            PointerKind::Up | PointerKind::Cancel => self.finger_gone(id, kind, at),
        }
    }

    fn finger_down(&mut self, id: u64, at: Point) {
        if let Some(pinch) = self.win.fingers.pinch.as_mut() {
            if pinch.target.rect.contains(at) {
                pinch.spread.add(id, at);
            }
            return;
        }
        let Some(first) = self.win.fingers.first else {
            self.finger_leads(id, at, false);
            return;
        };
        let Some(held) = self.win.fingers.down.iter().find(|f| f.id == first) else {
            return;
        };
        let held = held.at;
        let target = self
            .win
            .ui
            .as_ref()
            .and_then(|ui| ui.scale_at(&[held, at]))
            .filter(|target| gives_way(self.win.drag.as_ref(), target.id));
        if let Some(target) = target {
            self.begin_pinch(target, vec![(first, held), (id, at)]);
        }
    }

    /// The window's press is this finger's from now on.
    fn finger_leads(&mut self, id: u64, at: Point, late: bool) {
        self.win.fingers.first = Some(id);
        self.win.fingers.late = late;
        self.finger_leading(PointerKind::Down, at);
    }

    fn finger_leading(&mut self, kind: PointerKind, position: Point) {
        self.follow_pointer(PointerEvent {
            kind,
            position,
            touch: true,
        });
    }

    fn finger_moved(&mut self, id: u64, at: Point) {
        if self.win.fingers.first == Some(id) {
            self.finger_leading(PointerKind::Move, at);
            return;
        }
        let Some(pinch) = self.win.fingers.pinch.as_mut() else {
            return;
        };
        let before = pinch.spread.scale()[0];
        let Some(delta) = pinch.spread.moved(id, at) else {
            return;
        };
        pinch.travel = Point::new(pinch.travel.x + delta.x, pinch.travel.y + delta.y);
        let (target, travel) = (pinch.target, pinch.travel);
        let (focal, scale) = (pinch.spread.focal(), pinch.spread.scale());
        let (rotation, pointers) = (pinch.spread.rotation(), pinch.spread.count());
        let now = self.gesture_now();
        self.win.gesture_velocity.add_position(now, travel);
        if pointers > 1 {
            if let Some(pinch) = self.win.fingers.pinch.as_mut() {
                pinch.zooming.add_position(now, Point::new(scale[0], 0.0));
            }
        }
        if target.viewer {
            self.move_viewer(target, focal, delta, scale[0] / before);
        } else {
            self.send_scale(
                target.id,
                ScaleEvent::Update(ScaleUpdate {
                    focal: target.local(focal),
                    delta,
                    scale: scale[0],
                    horizontal_scale: scale[1],
                    vertical_scale: scale[2],
                    rotation,
                    pointers,
                }),
            );
        }
    }

    fn finger_gone(&mut self, id: u64, kind: PointerKind, at: Point) {
        let Some(place) = self.win.fingers.down.iter().position(|f| f.id == id) else {
            return;
        };
        let finger = self.win.fingers.down.remove(place);
        if self.win.fingers.first == Some(id) {
            self.first_finger_gone(kind, at);
            return;
        }
        if let Some(pinch) = self.win.fingers.pinch.as_mut() {
            if pinch.spread.remove(id) && pinch.spread.count() == 0 {
                self.end_pinch(kind == PointerKind::Cancel);
            }
            return;
        }
        // A tap beside a press that is still held: it has its turn when that one is over.
        if kind == PointerKind::Up && !finger.moved && self.win.fingers.first.is_some() {
            self.win.fingers.taps.push(at);
        }
    }

    /// The first finger lifted, and the next has its turn. After a tap, the others were taps or
    /// presses of their own, in the order they came: two thumbs on a keyboard. After a drag, the
    /// one that is left goes on with it, and what it came down on is not pressed.
    fn first_finger_gone(&mut self, kind: PointerKind, at: Point) {
        let tapped = self.win.drag.is_none() || gesture_was_a_tap(self.win.drag.as_ref());
        let late = std::mem::take(&mut self.win.fingers.late);
        self.win.fingers.first = None;
        let taps = std::mem::take(&mut self.win.fingers.taps);
        if late && tapped {
            self.finger_leading(PointerKind::Cancel, at);
        } else {
            self.finger_leading(kind, at);
        }
        if kind == PointerKind::Cancel {
            return;
        }
        if tapped {
            for at in taps {
                self.finger_leading(PointerKind::Down, at);
                self.finger_leading(PointerKind::Up, at);
            }
        }
        if let Some(next) = self.win.fingers.down.first() {
            let (id, at, late) = (next.id, next.at, !tapped || late || next.moved);
            self.finger_leads(id, at, late);
        }
    }

    /// The fingers take `target`, from whatever the first was doing.
    fn begin_pinch(&mut self, target: ScaleTarget, fingers: Vec<(u64, Point)>) {
        // A drag of the detector's own that had begun ends here, as it would have by lifting.
        if let Some(Drag::Gesture {
            id, moved: true, ..
        }) = self.win.drag
        {
            let velocity = Point::new(0.0, 0.0);
            self.send_pan(id, frus_widgets::PanEvent::End { velocity });
        }
        self.win.fingers.first = None;
        self.win.fingers.late = false;
        self.win.fingers.taps.clear();
        self.finger_leading(PointerKind::Cancel, fingers[0].1);
        // The clock and the tracker of a drag, fed how far the fingers carry the thing.
        self.begin_gesture();
        self.win.gesture_velocity.clear();
        let now = self.gesture_now();
        let travel = Point::new(0.0, 0.0);
        self.win.gesture_velocity.add_position(now, travel);
        let spread = Spread::new(fingers);
        let start = ScaleStart {
            focal: target.local(spread.focal()),
            pointers: spread.count(),
        };
        self.win.fingers.pinch = Some(Pinch {
            target,
            spread,
            travel,
            zooming: VelocityTracker::default(),
        });
        self.begin_scale(target, start);
    }

    fn end_pinch(&mut self, cancelled: bool) {
        let Some(pinch) = self.win.fingers.pinch.take() else {
            return;
        };
        let mut end = ScaleEnd {
            velocity: Point::new(0.0, 0.0),
            scale_velocity: 0.0,
        };
        if !cancelled {
            let (x, y) = self.fling_velocity(self.gesture_estimate());
            // No faster than a finger can throw, as for a drag.
            let hold = (MAX_PAN_VELOCITY / x.hypot(y).max(1.0)).min(1.0);
            end.velocity = Point::new(x * hold, y * hold);
            end.scale_velocity = pinch.zooming.velocity(self.gesture_now()).x;
        }
        if !pinch.target.viewer {
            self.send_scale(pinch.target.id, ScaleEvent::End(end));
        } else if end.velocity.x.hypot(end.velocity.y) > PAN_FLING_MIN {
            let velocity = (end.velocity.x, end.velocity.y);
            let flings = &mut self.win.runtime.interactive_velocity;
            flings.insert(pinch.target.id, velocity);
            self.request_redraw();
        }
    }

    fn begin_scale(&mut self, target: ScaleTarget, start: ScaleStart) {
        if target.viewer {
            // It is held: a fling under way stops.
            self.win.runtime.interactive_velocity.remove(&target.id);
        } else {
            self.send_scale(target.id, ScaleEvent::Start(start));
        }
    }

    /// Carries what an interactive viewport shows by `delta`, and zooms it about `focal`.
    fn move_viewer(&mut self, target: ScaleTarget, focal: Point, delta: Point, factor: f32) {
        let (min, max) = frame_widget(&self.win.tree, &self.win.ui, target.id)
            .and_then(|widget| widget.interactive())
            .unwrap_or((0.5, 4.0));
        let views = &mut self.win.runtime.interactive;
        let view = views.entry(target.id).or_default();
        *view = view
            .pan(delta.x, delta.y)
            .zoom_at(factor, focal, min, max)
            .clamped(target.rect);
        self.request_redraw();
    }

    /// Hands one moment of a scale gesture to the detector `id`, and its message to the
    /// application.
    fn send_scale(&mut self, id: WidgetId, event: ScaleEvent) {
        let message = frame_widget(&self.win.tree, &self.win.ui, id)
            .and_then(|widget| widget.on_scale(event));
        if let Some(message) = message {
            self.dispatch(message);
        }
        self.request_redraw();
    }

    /// A touchpad's own gesture, at the pointer. A pinch and a turn come side by side, each with
    /// its own beginning and end: together they are one gesture, from the first to begin to the
    /// last to end.
    pub(super) fn pad_gesture(&mut self, gesture: PadGesture, phase: TouchPhase) {
        let over = matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled);
        if self.win.fingers.pad.is_none() {
            let at = self.win.cursor;
            let target = self.win.ui.as_ref().and_then(|ui| ui.scale_at(&[at]));
            let Some(target) = target.filter(|_| !over) else {
                return;
            };
            self.win.fingers.pad = Some(Pad {
                target,
                at,
                scale: 1.0,
                rotation: 0.0,
                pinching: false,
                turning: false,
            });
            let start = ScaleStart {
                focal: target.local(at),
                pointers: 2,
            };
            self.begin_scale(target, start);
        }
        let Some(pad) = self.win.fingers.pad.as_mut() else {
            return;
        };
        let before = pad.scale;
        match gesture {
            PadGesture::Pinch(by) => {
                pad.pinching = !over;
                pad.scale *= (1.0 + by).max(0.1);
            }
            PadGesture::Turn(by) => {
                pad.turning = !over;
                pad.rotation += by;
            }
        }
        let (target, at, scale, rotation) = (pad.target, pad.at, pad.scale, pad.rotation);
        let done = !pad.pinching && !pad.turning;
        let still = matches!(gesture, PadGesture::Pinch(by) | PadGesture::Turn(by) if by == 0.0);
        if !still {
            self.scale_at_pointer(target, at, scale, scale / before, rotation);
        }
        if done {
            self.win.fingers.pad = None;
            self.end_scale_at_pointer(target);
        }
    }

    /// Ctrl and the wheel over something that zooms: a step of a scale gesture, whole. Whether
    /// there was something to zoom.
    pub(super) fn wheel_zoom(&mut self, dy: f32, precise: bool) -> bool {
        if !self.ctrl || dy == 0.0 {
            return false;
        }
        let at = self.win.cursor;
        let Some(target) = self.win.ui.as_ref().and_then(|ui| ui.scale_at(&[at])) else {
            return false;
        };
        // A notch zooms by a tenth; a touchpad's pinch says pixels, a few at a time.
        let step = if precise {
            dy / 200.0
        } else {
            dy / SCROLL_SPEED * 1.1f32.ln()
        };
        let factor = step.exp().clamp(1.0 / MOST_WHEEL_ZOOM, MOST_WHEEL_ZOOM);
        let start = ScaleStart {
            focal: target.local(at),
            pointers: 2,
        };
        self.begin_scale(target, start);
        self.scale_at_pointer(target, at, factor, factor, 0.0);
        self.end_scale_at_pointer(target);
        true
    }

    fn scale_at_pointer(
        &mut self,
        target: ScaleTarget,
        at: Point,
        scale: f32,
        factor: f32,
        rotation: f32,
    ) {
        let delta = Point::new(0.0, 0.0);
        if target.viewer {
            self.move_viewer(target, at, delta, factor);
            return;
        }
        self.send_scale(
            target.id,
            ScaleEvent::Update(ScaleUpdate {
                focal: target.local(at),
                delta,
                scale,
                horizontal_scale: scale,
                vertical_scale: scale,
                rotation,
                pointers: 2,
            }),
        );
    }

    fn end_scale_at_pointer(&mut self, target: ScaleTarget) {
        if !target.viewer {
            let end = ScaleEnd {
                velocity: Point::new(0.0, 0.0),
                scale_velocity: 0.0,
            };
            self.send_scale(target.id, ScaleEvent::End(end));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::Driver;
    use super::PadGesture;
    use crate::gesture::PointerKind::{Cancel, Down, Move, Up};
    use crate::{Application, Command};
    use frus_widgets::{
        Button, Container, Flex, GestureDetector, InteractiveViewer, Listener, ListenerEvent,
        ListenerEventKind as Raw, PanAxis, Point, ScaleEnd, ScaleStart, ScaleUpdate,
        SingleChildScrollView, Slider, Theme, Widget,
    };
    use std::cell::RefCell;
    use std::rc::Rc;
    use winit::event::TouchPhase;

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Start(ScaleStart),
        Update(ScaleUpdate),
        End(ScaleEnd),
        Tap(&'static str),
        Pan(f32),
        PanEnd,
        Slid(f32),
        Raw(u32, Raw, Point),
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

    /// 400×400, the page as `build` makes it.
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

        fn down(&mut self, id: u64, x: f32, y: f32) {
            self.driver.finger(id, Down, Point::new(x, y));
        }
        fn to(&mut self, id: u64, x: f32, y: f32) {
            self.driver.finger(id, Move, Point::new(x, y));
        }
        fn up(&mut self, id: u64, x: f32, y: f32) {
            self.driver.finger(id, Up, Point::new(x, y));
        }
        fn heard(&mut self) -> Vec<Msg> {
            std::mem::take(&mut self.heard.borrow_mut())
        }
    }

    fn pad(side: f32) -> Container<Msg> {
        Container::new().width(side).height(side)
    }

    fn zooming(child: impl Widget<Msg> + 'static) -> GestureDetector<Msg> {
        GestureDetector::new(child)
            .on_scale_start(Msg::Start)
            .on_scale_update(Msg::Update)
            .on_scale_end(Msg::End)
    }

    /// 40 px down: a detector that zooms, drags and taps, 300×300.
    fn detector() -> Box<dyn Widget<Msg>> {
        Box::new(
            Flex::column().child(pad(40.0)).child(
                zooming(pad(300.0))
                    .on_tap(Msg::Tap("pad"))
                    .on_pan_update(|_, delta| Msg::Pan(delta.x))
                    .on_pan_end(|_| Msg::PanEnd),
            ),
        )
    }

    fn update(message: &Msg) -> ScaleUpdate {
        match message {
            Msg::Update(update) => *update,
            other => panic!("not an update: {other:?}"),
        }
    }

    #[test]
    fn two_fingers_pinch_turn_and_carry_a_detector() {
        let mut t = Trial::new(detector);
        t.down(5, 100.0, 140.0);
        assert!(t.heard().is_empty());
        t.down(9, 200.0, 140.0);
        let start = ScaleStart {
            focal: Point::new(150.0, 100.0),
            pointers: 2,
        };
        assert_eq!(t.heard(), [Msg::Start(start)]);
        t.to(9, 300.0, 140.0);
        // The system says where the other is too: nothing new.
        t.to(5, 100.0, 140.0);
        let heard = t.heard();
        assert_eq!(heard.len(), 1);
        let now = update(&heard[0]);
        assert_eq!((now.scale, now.rotation, now.pointers), (2.0, 0.0, 2));
        assert_eq!(now.focal, Point::new(200.0, 100.0));
        assert_eq!(now.delta, Point::new(50.0, 0.0));
        // A quarter turn, clockwise, about the first finger.
        t.to(9, 100.0, 340.0);
        let turned = update(&t.heard()[0]);
        assert!((turned.rotation - std::f32::consts::FRAC_PI_2).abs() < 1e-3);
        assert!((turned.scale - 2.0).abs() < 1e-3);
        // One lifts: the other carries it, and it is one gesture still, with one end.
        t.up(5, 100.0, 140.0);
        assert!(t.heard().is_empty());
        t.to(9, 110.0, 340.0);
        let alone = update(&t.heard()[0]);
        assert_eq!((alone.pointers, alone.delta), (1, Point::new(10.0, 0.0)));
        assert!((alone.scale - 2.0).abs() < 1e-3);
        t.driver.run(0.3);
        t.up(9, 110.0, 340.0);
        let still = ScaleEnd {
            velocity: Point::new(0.0, 0.0),
            scale_velocity: 0.0,
        };
        assert_eq!(t.heard(), [Msg::End(still)], "neither a tap nor a drag");
        // And one finger taps again.
        t.down(1, 100.0, 140.0);
        t.up(1, 100.0, 140.0);
        assert_eq!(t.heard(), [Msg::Tap("pad")]);
    }

    #[test]
    fn fingers_thrown_apart_say_how_fast() {
        let mut t = Trial::new(detector);
        t.down(1, 50.0, 140.0);
        t.down(2, 150.0, 140.0);
        t.heard();
        for step in 1..=10 {
            t.driver.frame(1.0 / 60.0);
            t.to(2, 150.0 + 10.0 * step as f32, 140.0);
        }
        t.up(1, 50.0, 140.0);
        t.up(2, 250.0, 140.0);
        let Some(Msg::End(end)) = t.heard().pop() else {
            panic!("no end");
        };
        // The middle goes half as fast as the finger: 300 px/s. From 1 to 2 in a sixth of a
        // second.
        assert!((end.velocity.x - 300.0).abs() < 30.0, "{end:?}");
        assert!((end.scale_velocity - 6.0).abs() < 0.6, "{end:?}");
    }

    #[test]
    fn a_drag_of_the_detector_ends_as_the_second_finger_comes() {
        let mut t = Trial::new(detector);
        t.down(1, 100.0, 140.0);
        t.to(1, 130.0, 140.0);
        assert_eq!(t.heard(), [Msg::Pan(30.0)]);
        t.down(2, 230.0, 140.0);
        let heard = t.heard();
        assert!(
            matches!(heard[..], [Msg::PanEnd, Msg::Start(_)]),
            "{heard:?}"
        );
        t.to(1, 80.0, 140.0);
        assert_eq!(update(&t.heard()[0]).scale, 1.5);
        t.driver.finger(1, Cancel, Point::new(80.0, 140.0));
        t.driver.finger(2, Cancel, Point::new(230.0, 140.0));
        let heard = t.heard();
        assert!(matches!(heard[..], [Msg::End(_)]), "{heard:?}");
    }

    #[test]
    fn a_pinch_zooms_a_viewport_about_the_fingers() {
        let mut t = Trial::new(|| {
            let shown = GestureDetector::new(pad(400.0)).on_tap(Msg::Tap("picture"));
            Box::new(
                InteractiveViewer::new()
                    .width(400.0)
                    .height(400.0)
                    .child(shown),
            )
        });
        t.down(1, 100.0, 200.0);
        t.down(2, 200.0, 200.0);
        t.to(1, 50.0, 200.0);
        t.to(2, 250.0, 200.0);
        let view = t.driver.views()[0];
        assert!((view.scale - 2.0).abs() < 1e-3, "{view:?}");
        // What was under each finger still is.
        assert!(
            (view.scale * 100.0 + view.tx - 50.0).abs() < 0.1,
            "{view:?}"
        );
        assert!(
            (view.scale * 200.0 + view.ty - 200.0).abs() < 0.1,
            "{view:?}"
        );
        t.up(1, 50.0, 200.0);
        t.up(2, 250.0, 200.0);
        assert!(t.heard().is_empty(), "no tap");
        // It is bounded, as by the wheel.
        t.down(1, 199.0, 200.0);
        t.down(2, 220.0, 200.0);
        t.to(2, 399.0, 200.0);
        assert_eq!(t.driver.views()[0].scale, 4.0);
    }

    /// Two buttons side by side in a list.
    fn list() -> Box<dyn Widget<Msg>> {
        let key = |name| {
            Container::new()
                .width(100.0)
                .height(60.0)
                .child(GestureDetector::new(pad(60.0)).on_tap(Msg::Tap(name)))
        };
        let keys = Flex::row().child(key("a")).child(key("b"));
        let page = Flex::column()
            .child(keys)
            .child(pad(300.0))
            .child(pad(300.0));
        let page = page.child(pad(300.0)).child(pad(300.0));
        Box::new(
            SingleChildScrollView::new()
                .width(400.0)
                .height(400.0)
                .child(page),
        )
    }

    #[test]
    fn two_thumbs_type_each_its_key() {
        let mut t = Trial::new(list);
        // The second comes down before the first has lifted.
        t.down(1, 30.0, 30.0);
        t.down(2, 130.0, 30.0);
        assert!(t.heard().is_empty());
        t.up(1, 30.0, 30.0);
        assert_eq!(t.heard(), [Msg::Tap("a")]);
        t.up(2, 130.0, 30.0);
        assert_eq!(t.heard(), [Msg::Tap("b")]);
        // Or comes and goes while the first is held.
        t.down(1, 30.0, 30.0);
        t.down(2, 130.0, 30.0);
        t.up(2, 130.0, 30.0);
        t.up(1, 30.0, 30.0);
        assert_eq!(t.heard(), [Msg::Tap("a"), Msg::Tap("b")]);
    }

    #[test]
    fn a_second_finger_does_not_throw_a_list() {
        let mut t = Trial::new(list);
        t.down(1, 30.0, 300.0);
        t.to(1, 30.0, 270.0);
        t.to(1, 30.0, 260.0);
        let offset = |t: &Trial| t.driver.offsets().first().map_or(0.0, |(_, at)| at.1);
        let scrolled = offset(&t);
        assert!(scrolled > 0.0);
        t.down(2, 130.0, 30.0);
        t.to(2, 130.0, 35.0);
        t.to(1, 30.0, 250.0);
        assert_eq!(offset(&t), scrolled + 10.0, "ten more, the first finger's");
        // The one that is left takes over, and presses nothing.
        t.up(1, 30.0, 250.0);
        t.up(2, 130.0, 35.0);
        assert!(t.heard().is_empty());
    }

    #[test]
    fn a_slider_keeps_its_finger() {
        let mut t = Trial::new(|| {
            let slider = Slider::new(0.5).on_change(Msg::Slid);
            Box::new(zooming(pad(400.0).child(slider)))
        });
        t.down(1, 200.0, 24.0);
        t.to(1, 240.0, 24.0);
        assert!(t.heard().iter().all(|m| matches!(m, Msg::Slid(_))));
        t.down(2, 100.0, 300.0);
        t.to(1, 280.0, 24.0);
        let heard = t.heard();
        assert!(matches!(heard[..], [Msg::Slid(_)]), "{heard:?}");
    }

    #[test]
    fn a_listener_hears_each_finger_by_its_number() {
        fn page() -> Box<dyn Widget<Msg>> {
            Box::new(Listener::new(pad(300.0), |event: ListenerEvent| {
                Some(Msg::Raw(event.pointer, event.kind, event.local))
            }))
        }
        let mut t = Trial::new(page);
        let at = Point::new;
        t.down(70, 10.0, 10.0);
        t.down(80, 50.0, 10.0);
        t.to(80, 60.0, 20.0);
        t.up(70, 10.0, 10.0);
        // The number is free again, and the other keeps its own.
        t.down(90, 20.0, 20.0);
        t.to(80, 350.0, 20.0);
        t.up(80, 350.0, 20.0);
        t.driver.finger(90, Cancel, at(20.0, 20.0));
        let expected = [
            Msg::Raw(1, Raw::Down, at(10.0, 10.0)),
            Msg::Raw(2, Raw::Down, at(50.0, 10.0)),
            Msg::Raw(2, Raw::Move, at(60.0, 20.0)),
            Msg::Raw(1, Raw::Up, at(10.0, 10.0)),
            Msg::Raw(1, Raw::Down, at(20.0, 20.0)),
            Msg::Raw(2, Raw::Move, at(350.0, 20.0)),
            Msg::Raw(2, Raw::Up, at(350.0, 20.0)),
            Msg::Raw(1, Raw::Cancel, at(20.0, 20.0)),
        ];
        assert_eq!(t.heard(), expected);
        t.driver.press_mouse(at(5.0, 5.0));
        assert_eq!(t.heard(), [Msg::Raw(0, Raw::Down, at(5.0, 5.0))]);
    }

    #[test]
    fn a_touchpad_makes_the_same_gesture_at_the_pointer() {
        let mut t = Trial::new(detector);
        t.driver.move_mouse(Point::new(150.0, 140.0));
        t.driver.pad(PadGesture::Pinch(0.0), TouchPhase::Started);
        t.driver.pad(PadGesture::Turn(0.0), TouchPhase::Started);
        t.driver.pad(PadGesture::Pinch(0.5), TouchPhase::Moved);
        t.driver.pad(PadGesture::Turn(0.25), TouchPhase::Moved);
        t.driver.pad(PadGesture::Pinch(0.0), TouchPhase::Ended);
        t.driver.pad(PadGesture::Turn(0.0), TouchPhase::Ended);
        let heard = t.heard();
        assert_eq!(heard.len(), 4, "{heard:?}");
        assert!(matches!(heard[0], Msg::Start(_)) && matches!(heard[3], Msg::End(_)));
        let now = update(&heard[2]);
        assert_eq!((now.scale, now.rotation), (1.5, 0.25));
        assert_eq!(now.focal, Point::new(150.0, 100.0));
        // Elsewhere, nothing.
        t.driver.move_mouse(Point::new(390.0, 390.0));
        t.driver.pad(PadGesture::Pinch(0.5), TouchPhase::Moved);
        assert!(t.heard().is_empty());
    }

    #[test]
    fn the_wheel_with_ctrl_zooms_a_detector() {
        let mut t = Trial::new(detector);
        let at = Point::new(150.0, 140.0);
        t.driver.wheel(at, 40.0);
        assert!(t.heard().is_empty());
        t.driver.hold_modifiers(true, false, false, false);
        t.driver.wheel(at, 40.0);
        let heard = t.heard();
        assert!(
            matches!(heard[..], [Msg::Start(_), _, Msg::End(_)]),
            "{heard:?}"
        );
        assert!((update(&heard[1]).scale - 1.1).abs() < 1e-3);
        t.driver.wheel(at, -4000.0);
        assert!((update(&t.heard()[1]).scale - 0.8).abs() < 1e-3);
    }

    #[test]
    fn a_finger_whose_end_never_came_keeps_nothing() {
        let mut t = Trial::new(detector);
        // The same number again.
        t.down(1, 100.0, 140.0);
        t.down(1, 110.0, 140.0);
        t.up(1, 110.0, 140.0);
        assert_eq!(t.heard(), [Msg::Tap("pad")]);
        // Another, after the window was left: no pinch with the one that is gone.
        t.down(2, 100.0, 140.0);
        t.driver.leave();
        t.down(3, 200.0, 140.0);
        t.up(3, 200.0, 140.0);
        assert_eq!(t.heard(), [Msg::Tap("pad")]);
        // One that is still there says so by moving.
        t.down(4, 100.0, 140.0);
        t.driver.leave();
        t.to(4, 101.0, 140.0);
        t.down(5, 200.0, 140.0);
        assert!(matches!(t.heard()[..], [Msg::Start(_)]));
    }

    #[test]
    fn a_detector_that_only_drags_keeps_to_one_finger() {
        let mut t = Trial::new(|| {
            let drags = GestureDetector::new(pad(300.0))
                .on_pan_update(|_, delta| Msg::Pan(delta.x))
                .pan_axis(PanAxis::Horizontal);
            Box::new(Flex::column().child(drags).child(Button::new("b")))
        });
        t.down(1, 100.0, 100.0);
        t.to(1, 130.0, 100.0);
        t.down(2, 250.0, 100.0);
        t.to(2, 280.0, 100.0);
        t.to(1, 140.0, 100.0);
        assert_eq!(t.heard(), [Msg::Pan(30.0), Msg::Pan(10.0)]);
    }
}
