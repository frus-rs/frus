// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`GestureDetector`]: taps, double taps, long presses, secondary clicks, drags and
//! two-finger gestures on anything.

use frus_core::Point;

use crate::listener::{PointerButton, PointerButtons};
use crate::widget::Widget;

/// **Answers gestures on its child** with the application's messages: a tap, a double tap,
/// a long press, a secondary click (the right mouse button), a drag, and two fingers that pinch,
/// turn and carry it.
///
/// It is a transparent wrapper: it **is** its child, laid out and painted exactly as the child
/// would be without it, and it hears the gestures that land inside the child. A detector that
/// wants a tap gives the child none of its own look — no ink, no hover — which is what
/// [`InkWell`](crate::InkWell) and the buttons are for.
///
/// ```
/// use frus_widgets::{GestureDetector, Text};
///
/// #[derive(Clone)]
/// enum Msg { Open, Like, Menu }
///
/// let _photo: GestureDetector<Msg> = GestureDetector::new(Text::new("photo"))
///     .on_tap(Msg::Open)
///     .on_double_tap(Msg::Like)
///     .on_secondary_tap(Msg::Menu);
/// ```
///
/// **A tap waits when a double tap is possible.** With both set, a first tap is not a tap
/// until 300 ms have gone by without a second one, as on every platform: the second tap of a
/// double tap is not also two taps. With only a tap set, it answers at once.
///
/// **What the child answers itself, it keeps.** A detector around a button does not take the
/// button's tap: the innermost answer wins, as in the reference, and the detector answers
/// only the gestures the child has no answer to.
pub struct GestureDetector<Msg = crate::callback::Callback> {
    inner: Box<dyn Widget<Msg>>,
    tap: Option<Message<Msg>>,
    double_tap: Option<Message<Msg>>,
    long_press: Option<Message<Msg>>,
    secondary_tap: Option<Message<Msg>>,
    pan_axis: PanAxis,
    pan_start: Option<Box<dyn Fn(Point) -> Msg>>,
    pan_update: Option<Box<dyn Fn(Point, Point) -> Msg>>,
    pan_end: Option<Box<dyn Fn(Point) -> Msg>>,
    scale_start: Option<Box<dyn Fn(ScaleStart) -> Msg>>,
    scale_update: Option<Box<dyn Fn(ScaleUpdate) -> Msg>>,
    scale_end: Option<Box<dyn Fn(ScaleEnd) -> Msg>>,
    button_taps: Vec<(PointerButton, Message<Msg>)>,
    button_pans: Vec<(PointerButton, ButtonPan<Msg>)>,
}

/// What a drag with one button sends.
type ButtonPan<Msg> = Box<dyn Fn(PanEvent) -> Msg>;

/// A message the detector sends, made afresh each time it is asked for.
type Message<Msg> = Box<dyn Fn() -> Msg>;

/// Which way a [`GestureDetector`]'s drag may go (milestone 582).
///
/// The reference has three families of callbacks for this — pan, horizontal drag, vertical
/// drag — and forbids mixing them; here it is one family and a direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanAxis {
    /// Any direction: a pan.
    #[default]
    Free,
    /// Left and right only: the vertical part of the movement is not reported, and a vertical
    /// movement inside a scroll is the scroll's.
    Horizontal,
    /// Up and down only.
    Vertical,
}

/// One moment of a drag on a [`GestureDetector`], as the shell reports it through
/// [`Widget::on_pan`](crate::Widget::on_pan).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanEvent {
    /// The drag began: the pointer went down at `local` (in the detector's own coordinates)
    /// and has since moved far enough to be a drag rather than a tap.
    Start {
        /// Where the pointer went down.
        local: Point,
    },
    /// The pointer moved by `delta` and is now at `local`. Along a [`PanAxis`] that is not
    /// free, the other component of `delta` is zero.
    Update {
        /// Where the pointer is now, in the detector's own coordinates.
        local: Point,
        /// How far it moved since the last update, in logical pixels.
        delta: Point,
    },
    /// The pointer lifted, moving at `velocity` (logical pixels per second).
    End {
        /// The release velocity, masked to the axis like the updates.
        velocity: Point,
    },
}

/// Two fingers have taken hold of a [`GestureDetector`] (milestone 1066).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleStart {
    /// The point between the fingers, in the detector's own coordinates.
    pub focal: Point,
    /// How many fingers there are.
    pub pointers: usize,
}

/// The fingers on a [`GestureDetector`] moved (milestone 1066). `scale` and `rotation` are counted
/// from the start of the gesture, whatever fingers have come and gone since; `delta` is from the
/// last update.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleUpdate {
    /// The point between the fingers, in the detector's own coordinates: what to zoom and turn
    /// about.
    pub focal: Point,
    /// How far that point was carried since the last update, in logical pixels.
    pub delta: Point,
    /// How far apart the fingers are, against how far they were: 2 is twice as far.
    pub scale: f32,
    /// The same, across only. It stays as it was while the fingers began in line down the screen,
    /// which says nothing of it.
    pub horizontal_scale: f32,
    /// The same, down only, and as it was while they began in line across.
    pub vertical_scale: f32,
    /// How far the fingers have turned, in radians, clockwise. A full turn goes on counting.
    pub rotation: f32,
    /// How many fingers there are: one, once the other has lifted, which carries and no longer
    /// zooms.
    pub pointers: usize,
}

/// The last finger left a [`GestureDetector`] (milestone 1066).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleEnd {
    /// How fast the fingers were carrying it, in logical pixels per second.
    pub velocity: Point,
    /// How fast the scale was changing, per second.
    pub scale_velocity: f32,
}

/// Which buttons of the mouse, other than the main one, a widget answers (milestone 1068): see
/// [`Widget::button_gestures`](crate::Widget::button_gestures).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ButtonGestures {
    /// Those whose click it takes. The click of the secondary button is not one of them: it is
    /// [`on_secondary_tap`](crate::Widget::on_secondary_tap).
    pub taps: PointerButtons,
    /// Those it is dragged with.
    pub pans: PointerButtons,
}

/// One moment of a two-finger gesture on a [`GestureDetector`], as the shell reports it through
/// [`Widget::on_scale`](crate::Widget::on_scale).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScaleEvent {
    /// It began.
    Start(ScaleStart),
    /// The fingers moved.
    Update(ScaleUpdate),
    /// The last finger lifted.
    End(ScaleEnd),
}

impl<Msg> GestureDetector<Msg> {
    /// Listens for gestures on `child`. Nothing is answered until a gesture is given a message.
    pub fn new(child: impl Widget<Msg> + 'static) -> Self {
        Self {
            inner: Box::new(child),
            tap: None,
            double_tap: None,
            long_press: None,
            secondary_tap: None,
            pan_axis: PanAxis::Free,
            pan_start: None,
            pan_update: None,
            pan_end: None,
            scale_start: None,
            scale_update: None,
            scale_end: None,
            button_taps: Vec::new(),
            button_pans: Vec::new(),
        }
    }

    /// A detector is not a box: its child's own, unchanged.
    fn restyle(&self, base: frus_layout::Style) -> frus_layout::Style {
        base
    }
}

/// The message `message` will send, each time it is asked for.
fn keep<Msg: Clone + 'static>(message: impl Into<Msg>) -> Option<Message<Msg>> {
    let message = message.into();
    Some(Box::new(move || message.clone()))
}

impl<Msg: Clone + 'static> GestureDetector<Msg> {
    /// A **tap**: a press and a release in the same place, with a finger or the main mouse
    /// button.
    pub fn on_tap(mut self, message: impl Into<Msg>) -> Self {
        self.tap = keep(message);
        self
    }

    /// A **double tap**: two taps in quick succession, close together.
    pub fn on_double_tap(mut self, message: impl Into<Msg>) -> Self {
        self.double_tap = keep(message);
        self
    }

    /// A **long press**: a press held still for half a second. The release that follows is
    /// not also a tap.
    pub fn on_long_press(mut self, message: impl Into<Msg>) -> Self {
        self.long_press = keep(message);
        self
    }

    /// A **secondary tap**: a click of the secondary mouse button, usually the right one,
    /// which on a desktop opens a context menu.
    pub fn on_secondary_tap(mut self, message: impl Into<Msg>) -> Self {
        self.secondary_tap = keep(message);
        self
    }

    /// A **click of one button** of the mouse (milestone 1068): the wheel pressed down on a tab to
    /// close it, the buttons on the side that go back and forward. For the main button and the
    /// secondary one it is [`on_tap`](Self::on_tap) and
    /// [`on_secondary_tap`](Self::on_secondary_tap).
    pub fn on_button_tap(mut self, button: PointerButton, message: impl Into<Msg>) -> Self {
        let message = keep(message);
        match button {
            PointerButton::Primary => self.tap = message,
            PointerButton::Secondary => self.secondary_tap = message,
            _ => {
                self.button_taps.retain(|(other, _)| *other != button);
                self.button_taps
                    .extend(message.map(|message| (button, message)));
            }
        }
        self
    }

    /// A **drag with one button** of the mouse (milestone 1068): `build` is given each of its
    /// moments, from the start to the end. A map is carried with the main button and turned with
    /// the right one.
    ///
    /// A click of the right button still opens the menu it opened, here or in the child: with a
    /// drag asked of that button, the menu waits for the button to lift without having moved. A
    /// drag goes any way, whatever [`pan_axis`](Self::pan_axis) says, and two buttons may drag at
    /// once. For the main button this takes the place of `on_pan_start`, `on_pan_update` and
    /// `on_pan_end`.
    ///
    /// ```
    /// use frus_widgets::{Container, GestureDetector, PanEvent, PointerButton};
    ///
    /// #[derive(Clone)]
    /// enum Msg { Carry(PanEvent), Turn(PanEvent), Menu }
    ///
    /// let _map: GestureDetector<Msg> =
    ///     GestureDetector::new(Container::new().width(300.0).height(300.0))
    ///         .on_button_pan(PointerButton::Primary, Msg::Carry)
    ///         .on_button_pan(PointerButton::Secondary, Msg::Turn)
    ///         .on_secondary_tap(Msg::Menu);
    /// ```
    pub fn on_button_pan<R1: crate::callback::IntoMsg<Msg>>(
        mut self,
        button: PointerButton,
        build: impl Fn(PanEvent) -> R1 + 'static,
    ) -> Self {
        let build = crate::callback::handler1(build);
        if button == PointerButton::Primary {
            let start = std::rc::Rc::new(build);
            let (update, end) = (start.clone(), start.clone());
            self.pan_start = Some(Box::new(move |local| start(PanEvent::Start { local })));
            self.pan_update = Some(Box::new(move |local, delta| {
                update(PanEvent::Update { local, delta })
            }));
            self.pan_end = Some(Box::new(move |velocity| end(PanEvent::End { velocity })));
            return self;
        }
        self.button_pans.retain(|(other, _)| *other != button);
        self.button_pans.push((button, Box::new(build)));
        self
    }

    /// A **drag** has begun: `build` is given where the pointer went down, in the detector's
    /// own coordinates. A drag begins once the pointer has moved far enough to not be a tap.
    pub fn on_pan_start<R1: crate::callback::IntoMsg<Msg>>(
        mut self,
        build: impl Fn(Point) -> R1 + 'static,
    ) -> Self {
        let build = crate::callback::handler1(build);
        self.pan_start = Some(Box::new(build));
        self
    }

    /// The pointer moved during a drag: `build` is given where it is now, in the detector's
    /// own coordinates, and how far it moved since the last update.
    pub fn on_pan_update<R1: crate::callback::IntoMsg<Msg>>(
        mut self,
        build: impl Fn(Point, Point) -> R1 + 'static,
    ) -> Self {
        let build = crate::callback::handler2(build);
        self.pan_update = Some(Box::new(build));
        self
    }

    /// The drag ended: `build` is given the velocity the pointer lifted at, in logical pixels
    /// per second.
    pub fn on_pan_end<R1: crate::callback::IntoMsg<Msg>>(
        mut self,
        build: impl Fn(Point) -> R1 + 'static,
    ) -> Self {
        let build = crate::callback::handler1(build);
        self.pan_end = Some(Box::new(build));
        self
    }

    /// **Two fingers** have come down: a pinch, a turn or a two-finger drag begins, and the tap or
    /// the drag the first finger had begun is given up. `build` is given the point between them.
    ///
    /// One finger still drags ([`on_pan_update`](Self::on_pan_update)). On a computer the same
    /// gesture comes from the touchpad, at the pointer — two fingers that pinch, and on macOS turn
    /// — and from the wheel with Ctrl held.
    ///
    /// ```
    /// use frus_widgets::{Container, GestureDetector};
    ///
    /// #[derive(Clone)]
    /// enum Msg { Grab, Shape { scale: f32, turn: f32 }, Drop }
    ///
    /// let _photo: GestureDetector<Msg> =
    ///     GestureDetector::new(Container::new().width(300.0).height(300.0))
    ///         .on_scale_start(|_| Msg::Grab)
    ///         .on_scale_update(|now| Msg::Shape { scale: now.scale, turn: now.rotation })
    ///         .on_scale_end(|_| Msg::Drop);
    /// ```
    pub fn on_scale_start<R1: crate::callback::IntoMsg<Msg>>(
        mut self,
        build: impl Fn(ScaleStart) -> R1 + 'static,
    ) -> Self {
        let build = crate::callback::handler1(build);
        self.scale_start = Some(Box::new(build));
        self
    }

    /// The fingers of a two-finger gesture moved: `build` is given how far they have spread,
    /// turned and carried the detector.
    pub fn on_scale_update<R1: crate::callback::IntoMsg<Msg>>(
        mut self,
        build: impl Fn(ScaleUpdate) -> R1 + 'static,
    ) -> Self {
        let build = crate::callback::handler1(build);
        self.scale_update = Some(Box::new(build));
        self
    }

    /// The last finger of a two-finger gesture lifted: `build` is given how fast they were
    /// moving, for what goes on by itself.
    pub fn on_scale_end<R1: crate::callback::IntoMsg<Msg>>(
        mut self,
        build: impl Fn(ScaleEnd) -> R1 + 'static,
    ) -> Self {
        let build = crate::callback::handler1(build);
        self.scale_end = Some(Box::new(build));
        self
    }

    /// Keeps the drag to one direction — the reference's horizontal and vertical drags. The
    /// other component of each movement is not reported, and inside a scroll that runs the
    /// other way the drag no longer competes with it. Free, a pan, by default.
    pub fn pan_axis(mut self, axis: PanAxis) -> Self {
        self.pan_axis = axis;
        self
    }
}

crate::transparent::forward_transparent!(gestures GestureDetector {
    /// The child's tap, or the detector's.
    fn on_click(&self) -> Option<Msg> {
        self.inner
            .on_click()
            .or_else(|| self.tap.as_ref().map(|message| message()))
    }

    fn on_long_press(&self) -> Option<Msg> {
        self.inner
            .on_long_press()
            .or_else(|| self.long_press.as_ref().map(|message| message()))
    }

    /// The child's, told where the press landed (a context menu inside opens there), then
    /// the detector's own (milestone 860).
    fn on_long_press_at(&self, at: frus_core::Point) -> Option<Msg> {
        self.inner
            .on_long_press_at(at)
            .or_else(|| self.long_press.as_ref().map(|message| message()))
    }

    fn on_secondary_tap_at(&self, at: frus_core::Point) -> Option<Msg> {
        self.inner
            .on_secondary_tap_at(at)
            .or_else(|| self.secondary_tap.as_ref().map(|message| message()))
    }

    fn on_long_press_point(&self) -> Option<std::rc::Rc<dyn Fn(frus_core::Point) -> Option<Msg>>> {
        self.inner.on_long_press_point()
    }

    fn on_secondary_tap_point(
        &self,
    ) -> Option<std::rc::Rc<dyn Fn(frus_core::Point) -> Option<Msg>>> {
        self.inner.on_secondary_tap_point()
    }

    fn on_double_tap(&self) -> Option<Msg> {
        self.inner
            .on_double_tap()
            .or_else(|| self.double_tap.as_ref().map(|message| message()))
    }

    fn on_secondary_tap(&self) -> Option<Msg> {
        self.inner
            .on_secondary_tap()
            .or_else(|| self.secondary_tap.as_ref().map(|message| message()))
    }

    /// The child's drag, if it has one; the detector's otherwise.
    fn pan_axis(&self) -> Option<PanAxis> {
        self.inner.pan_axis().or_else(|| {
            (self.pan_start.is_some() || self.pan_update.is_some() || self.pan_end.is_some())
                .then_some(self.pan_axis)
        })
    }

    fn on_pan(&self, event: PanEvent) -> Option<Msg> {
        if self.inner.pan_axis().is_some() {
            return self.inner.on_pan(event);
        }
        match event {
            PanEvent::Start { local } => self.pan_start.as_ref().map(|build| build(local)),
            PanEvent::Update { local, delta } => {
                self.pan_update.as_ref().map(|build| build(local, delta))
            }
            PanEvent::End { velocity } => self.pan_end.as_ref().map(|build| build(velocity)),
        }
    }

    /// The child's, and the detector's.
    fn button_gestures(&self) -> ButtonGestures {
        let all = |buttons: &mut dyn Iterator<Item = PointerButton>| {
            buttons.fold(PointerButtons::NONE, |all, button| all | button.into())
        };
        let inner = self.inner.button_gestures();
        ButtonGestures {
            taps: inner.taps | all(&mut self.button_taps.iter().map(|(button, _)| *button)),
            pans: inner.pans | all(&mut self.button_pans.iter().map(|(button, _)| *button)),
        }
    }

    fn on_button_tap(&self, button: PointerButton) -> Option<Msg> {
        self.inner.on_button_tap(button).or_else(|| {
            let mut own = self.button_taps.iter();
            own.find(|(of, _)| *of == button).map(|(_, message)| message())
        })
    }

    /// The child's drag with that button, if it has one; the detector's otherwise.
    fn on_button_pan(&self, button: PointerButton, event: PanEvent) -> Option<Msg> {
        if self.inner.button_gestures().pans.contains(button) {
            return self.inner.on_button_pan(button, event);
        }
        let mut own = self.button_pans.iter();
        own.find(|(of, _)| *of == button).map(|(_, build)| build(event))
    }

    /// The child's two-finger gesture, if it has one; the detector's otherwise.
    fn scales(&self) -> bool {
        self.inner.scales()
            || self.scale_start.is_some()
            || self.scale_update.is_some()
            || self.scale_end.is_some()
    }

    fn on_scale(&self, event: ScaleEvent) -> Option<Msg> {
        if self.inner.scales() {
            return self.inner.on_scale(event);
        }
        match event {
            ScaleEvent::Start(start) => self.scale_start.as_ref().map(|build| build(start)),
            ScaleEvent::Update(now) => self.scale_update.as_ref().map(|build| build(now)),
            ScaleEvent::End(end) => self.scale_end.as_ref().map(|build| build(end)),
        }
    }

    /// Forwarded, as for every transparent wrapper: a detector is not an identity, a place, a
    /// theme, a surface, a form, nor a selection area.
    fn key(&self) -> Option<u64> {
        self.inner.key()
    }
    fn positioned(&self) -> Option<crate::positioned::Positioning> {
        self.inner.positioned()
    }
    fn theme_override(
        &self,
        inherited: &crate::theme::Theme,
    ) -> Option<Box<crate::theme::Theme>> {
        self.inner.theme_override(inherited)
    }
    fn media_override(&self, inherited: crate::MediaQuery) -> Option<crate::MediaQuery> {
        self.inner.media_override(inherited)
    }
    fn scaffold_override(&self) -> Option<crate::ScaffoldInfo> {
        self.inner.scaffold_override()
    }
    fn scroll_behavior_override(&self) -> Option<crate::ScrollBehavior> {
        self.inner.scroll_behavior_override()
    }
    fn autofill_group(&self) -> bool {
        self.inner.autofill_group()
    }
    fn area_toolbar(
        &self,
        context: crate::ToolbarContext,
    ) -> Option<Option<&dyn crate::widget::Widget<Msg>>> {
        self.inner.area_toolbar(context)
    }
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_ui, Container, Flex, Keyed, Runtime, Theme};
    use frus_core::{Point, Size};

    /// **Every gesture is the detector's to answer**, through any wrapper around it.
    #[test]
    fn a_wrapped_detector_still_answers() {
        let detector = GestureDetector::<u8>::new(Container::new())
            .on_tap(1)
            .on_double_tap(2)
            .on_long_press(3)
            .on_secondary_tap(4);
        let wrapped = Keyed::new(9u64, detector);
        assert_eq!(wrapped.on_click(), Some(1));
        assert_eq!(wrapped.on_double_tap(), Some(2));
        assert_eq!(wrapped.on_long_press(), Some(3));
        assert_eq!(wrapped.on_secondary_tap(), Some(4));
    }

    /// **A detector with no tap of its own is still hit** by a press, so that the shell can
    /// ask it for the double or secondary tap; and one with nothing at all is not.
    #[test]
    fn a_detector_without_a_tap_is_still_a_target() {
        let size = Size::new(100.0, 100.0);
        let rt = Runtime::default();
        let theme = Theme::default();
        let block = || Container::<u8>::new().width(100.0).height(100.0);
        let double = GestureDetector::new(block()).on_double_tap(2);
        let ui = build_ui(&double, size, &rt, &theme);
        assert!(ui.hit(Point::new(50.0, 50.0)).is_some());
        let secondary = GestureDetector::new(block()).on_secondary_tap(4);
        let ui = build_ui(&secondary, size, &rt, &theme);
        assert!(ui.hit(Point::new(50.0, 50.0)).is_some());
        let nothing = GestureDetector::new(block());
        let ui = build_ui(&nothing, size, &rt, &theme);
        assert!(ui.hit(Point::new(50.0, 50.0)).is_none());
    }

    /// **A detector drags only once told what a drag sends**, in the way it was told, and
    /// every moment of the drag reaches its builder — through any wrapper (milestone 582).
    #[test]
    fn a_drag_is_answered_through_a_wrapper() {
        let plain = GestureDetector::<u8>::new(Container::new()).on_tap(1);
        assert_eq!(Widget::pan_axis(&plain), None, "a tap is not a drag");
        let detector = GestureDetector::<f32>::new(Container::new())
            .on_pan_start(|at| at.x)
            .on_pan_update(|_, delta| delta.y)
            .on_pan_end(|velocity| velocity.x + 1000.0)
            .pan_axis(PanAxis::Vertical);
        let wrapped = Keyed::new(3u64, detector);
        assert_eq!(wrapped.pan_axis(), Some(PanAxis::Vertical));
        let at = Point::new(7.0, 9.0);
        assert_eq!(wrapped.on_pan(PanEvent::Start { local: at }), Some(7.0));
        let moved = PanEvent::Update {
            local: at,
            delta: Point::new(0.0, -4.0),
        };
        assert_eq!(wrapped.on_pan(moved), Some(-4.0));
        let end = PanEvent::End {
            velocity: Point::new(5.0, 0.0),
        };
        assert_eq!(wrapped.on_pan(end), Some(1005.0));
        // Only an update told: the other moments send nothing.
        let updates = GestureDetector::<f32>::new(Container::new()).on_pan_update(|_, d| d.x);
        assert_eq!(Widget::pan_axis(&updates), Some(PanAxis::Free));
        assert_eq!(
            Widget::on_pan(&updates, PanEvent::Start { local: at }),
            None
        );
    }

    /// **Two fingers are answered through a wrapper**, by the innermost detector told what they
    /// send, and one told of drags only takes none (milestone 1066).
    #[test]
    fn two_fingers_are_answered_through_a_wrapper() {
        let plain = GestureDetector::<f32>::new(Container::new()).on_pan_update(|_, d| d.x);
        assert!(!Widget::scales(&plain));
        let start = ScaleStart {
            focal: Point::new(7.0, 9.0),
            pointers: 2,
        };
        let now = ScaleUpdate {
            focal: Point::new(7.0, 9.0),
            delta: Point::new(1.0, 0.0),
            scale: 2.0,
            horizontal_scale: 2.0,
            vertical_scale: 1.0,
            rotation: 0.5,
            pointers: 2,
        };
        let end = ScaleEnd {
            velocity: Point::new(0.0, 0.0),
            scale_velocity: 3.0,
        };
        let inner = plain
            .on_scale_start(|start| start.focal.y)
            .on_scale_update(|now| now.scale + now.rotation);
        let outer = GestureDetector::new(inner).on_scale_end(|end| end.scale_velocity);
        let wrapped = Keyed::new(3u64, outer);
        assert!(wrapped.scales());
        assert_eq!(wrapped.on_scale(ScaleEvent::Start(start)), Some(9.0));
        assert_eq!(wrapped.on_scale(ScaleEvent::Update(now)), Some(2.5));
        assert_eq!(
            wrapped.on_scale(ScaleEvent::End(end)),
            None,
            "the inner one's"
        );
    }

    /// **Two fingers go to the innermost that holds both**, a detector or an interactive
    /// viewport, in a frame replayed from the paint cache too (milestone 1066).
    #[test]
    fn two_fingers_go_to_the_innermost_that_holds_both() {
        let size = Size::new(200.0, 200.0);
        let rt = Runtime::default();
        let theme = Theme::default();
        let zooms = |child: Container<u8>| GestureDetector::new(child).on_scale_update(|_| 1);
        let small = || zooms(Container::new().width(50.0).height(50.0));
        let page = || {
            Container::new()
                .repaint_boundary()
                .width(200.0)
                .height(200.0)
        };
        let tree = zooms(page().child(small()));
        let (a, b) = (Point::new(10.0, 10.0), Point::new(40.0, 40.0));
        let far = Point::new(150.0, 150.0);
        let first = build_ui(&tree, size, &rt, &theme);
        let second = build_ui(&tree, size, &rt, &theme);
        assert_eq!(rt.paint_cache.borrow().last_frame_stats().0, 1, "replayed");
        for ui in [&first, &second] {
            let inner = ui.scale_at(&[a, b]).expect("the inner one");
            let outer = ui.scale_at(&[a, far]).expect("the outer one");
            assert_eq!((inner.rect.width, outer.rect.width), (50.0, 200.0));
            assert!(
                ui.pointer_listeners_at(a).is_empty(),
                "it hears nothing raw"
            );
        }
        let viewer = |child: GestureDetector<u8>| {
            crate::InteractiveViewer::new()
                .width(200.0)
                .height(200.0)
                .child(Container::new().width(200.0).height(200.0).child(child))
        };
        let inside = build_ui(&viewer(small()), size, &rt, &theme);
        assert!(!inside.scale_at(&[a, b]).expect("the detector").viewer);
        assert!(inside.scale_at(&[a, far]).expect("the viewport").viewer);
        let around = zooms(Container::new().child(viewer(GestureDetector::new(Container::new()))));
        let around = build_ui(&around, size, &rt, &theme);
        assert!(around.scale_at(&[a, b]).expect("the viewport").viewer);
        assert!(around.scale_at(&[a, Point::new(500.0, 10.0)]).is_none());
    }

    /// **A detector that drags is found under the pointer**, the innermost first, and still
    /// found when its frame is replayed from the paint cache.
    #[test]
    fn a_dragging_detector_is_found_even_from_the_cache() {
        let size = Size::new(200.0, 200.0);
        let rt = Runtime::default();
        let theme = Theme::default();
        let inner = GestureDetector::new(Container::<u8>::new().width(50.0).height(50.0))
            .on_pan_update(|_, _| 2);
        let tree = GestureDetector::new(
            Container::<u8>::new()
                .repaint_boundary()
                .width(200.0)
                .height(200.0)
                .child(inner),
        )
        .on_pan_update(|_, _| 1);
        let first = build_ui(&tree, size, &rt, &theme);
        let second = build_ui(&tree, size, &rt, &theme);
        assert_eq!(rt.paint_cache.borrow().last_frame_stats().0, 1, "replayed");
        for ui in [&first, &second] {
            let (outer, _) = ui.pan_at(Point::new(150.0, 150.0)).expect("the outer one");
            let (inner, rect) = ui.pan_at(Point::new(20.0, 20.0)).expect("the inner one");
            assert_ne!(outer, inner, "the innermost wins");
            assert_eq!(rect.width, 50.0);
        }
        let plain = GestureDetector::new(Container::<u8>::new().width(50.0).height(50.0)).on_tap(1);
        assert!(build_ui(&plain, size, &rt, &theme)
            .pan_at(Point::new(5.0, 5.0))
            .is_none());
    }

    /// **A detector changes nothing about the layout**: its child comes out exactly as it
    /// would without it — a box with no width of its own stretched across a column, as a bare
    /// one is. (A detector that was a box of its own gave such a child no width at all, and
    /// the pad in the demo's About page drew nothing: milestone 582, seen on the phone.)
    #[test]
    fn a_detector_leaves_the_layout_alone() {
        let red = frus_core::Color::rgb(1.0, 0.0, 0.0);
        let pad = || Container::<u8>::new().height(40.0).color(red);
        let size = Size::new(300.0, 200.0);
        let rt = Runtime::default();
        let theme = Theme::default();
        let bare = Flex::<u8>::column().width(300.0).child(pad());
        let detected = Flex::<u8>::column()
            .width(300.0)
            .child(GestureDetector::new(pad()).on_tap(1));
        let reds = |ui: &crate::Ui<u8>| -> Vec<frus_core::Rect> {
            ui.scene()
                .primitives()
                .iter()
                .filter_map(|p| match p {
                    frus_core::Primitive::Rect { rect, color, .. } if *color == red => Some(*rect),
                    _ => None,
                })
                .collect()
        };
        let without = reds(&build_ui(&bare, size, &rt, &theme));
        let with = reds(&build_ui(&detected, size, &rt, &theme));
        assert_eq!(without.first().map(|r| r.width), Some(300.0), "{without:?}");
        assert_eq!(with, without);
    }

    /// **What the child answers itself, it keeps**: a detector around something that takes a
    /// tap answers only what the child does not.
    #[test]
    fn the_child_answers_first() {
        let child = Container::<u8>::new().on_click(7u8);
        let detector = GestureDetector::new(child).on_tap(1).on_double_tap(2);
        assert_eq!(detector.on_click(), Some(7), "the child's tap");
        assert_eq!(
            Widget::on_double_tap(&detector),
            Some(2),
            "the detector's double tap"
        );
    }

    /// **Each button is answered by itself**, through any wrapper, the child's own first.
    #[test]
    fn the_other_buttons_are_answered() {
        let inner = GestureDetector::<u8>::new(Container::new())
            .on_button_tap(PointerButton::Middle, 1)
            .on_button_pan(PointerButton::Secondary, |_| 2);
        let outer = GestureDetector::new(inner)
            .on_button_tap(PointerButton::Middle, 3)
            .on_button_tap(PointerButton::Back, 4)
            .on_button_tap(PointerButton::Secondary, 5)
            .on_button_pan(PointerButton::Secondary, |_| 6)
            .on_button_pan(PointerButton::Middle, |_| 7)
            .on_button_pan(PointerButton::Primary, |event| match event {
                PanEvent::Start { .. } => 8,
                PanEvent::Update { .. } => 9,
                PanEvent::End { .. } => 10,
            });
        let wrapped = Keyed::new(5u64, outer);
        let gestures = wrapped.button_gestures();
        let back = PointerButtons::of(PointerButton::Back);
        assert_eq!(gestures.taps, PointerButtons::MIDDLE | back);
        assert_eq!(
            gestures.pans,
            PointerButtons::MIDDLE | PointerButtons::SECONDARY
        );
        assert_eq!(wrapped.on_button_tap(PointerButton::Middle), Some(1));
        assert_eq!(wrapped.on_button_tap(PointerButton::Back), Some(4));
        assert_eq!(wrapped.on_button_tap(PointerButton::Forward), None);
        assert_eq!(wrapped.on_secondary_tap(), Some(5));
        let at = Point::new(0.0, 0.0);
        let end = PanEvent::End { velocity: at };
        assert_eq!(
            wrapped.on_button_pan(PointerButton::Secondary, end),
            Some(2)
        );
        assert_eq!(wrapped.on_button_pan(PointerButton::Middle, end), Some(7));
        assert_eq!(wrapped.pan_axis(), Some(PanAxis::Free));
        assert_eq!(wrapped.on_pan(PanEvent::Start { local: at }), Some(8));
        assert_eq!(
            wrapped.on_pan(PanEvent::Update {
                local: at,
                delta: at
            }),
            Some(9)
        );
        assert_eq!(wrapped.on_pan(end), Some(10));
    }
}
