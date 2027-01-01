// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`PointerCapture`]: the mouse taken whole, with no pointer on the screen and no edge to stop it.

use frus_core::Point;

use crate::listener::{KeyModifiers, PointerButton, PointerButtons, WheelEvent};
use crate::widget::Widget;

/// When a [`PointerCapture`] takes the mouse, as the shell asks it of the frame (milestone 1071).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaptureRule {
    /// For as long as this is true.
    pub active: bool,
    /// While one of these, pressed on the widget, is dragged.
    pub held: PointerButtons,
}

impl CaptureRule {
    /// Whether it never takes it.
    pub(crate) fn is_empty(self) -> bool {
        !self.active && self.held.is_empty()
    }
}

/// A movement of the captured mouse (milestone 1071).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CapturedMotion {
    /// How far the mouse went since the last one: `x` to the right, `y` down. About logical
    /// pixels, as the mouse itself counts them: on most systems the speed and the acceleration
    /// set for the pointer are not in it, so that a hand's movement always turns a view as much.
    pub delta: Point,
    /// The buttons held, pressed since the capture began, or the one it is for.
    pub buttons: PointerButtons,
    /// The modifier keys held.
    pub modifiers: KeyModifiers,
}

/// A button of the captured mouse that went down or came up (milestone 1071).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapturedButton {
    /// Which one.
    pub button: PointerButton,
    /// Whether it went down.
    pub down: bool,
    /// Those held, once this has happened.
    pub buttons: PointerButtons,
    /// The modifier keys held.
    pub modifiers: KeyModifiers,
}

/// What the shell tells a [`PointerCapture`], through
/// [`Widget::on_capture_event`](crate::Widget::on_capture_event) (milestone 1071).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CaptureEvent {
    /// The mouse is captured, or it is no longer, or the system refused.
    Changed(bool),
    /// It moved.
    Move(CapturedMotion),
    /// One of its buttons went down or came up.
    Button(CapturedButton),
    /// Its wheel turned.
    Wheel(WheelEvent),
}

/// **Takes the whole mouse**: the pointer goes away, and the mouse says how far it moves, for as
/// long as it moves, with no edge of the screen to stop it. It is how a 3D camera is turned, and how
/// a value is dragged further than the screen is wide.
///
/// It is captured in one of two ways, or both:
///
/// - [`active`](Self::active), for as long as the application says so: a first-person view;
/// - [`while_held`](Self::while_held), while a button pressed on the child is dragged: an orbiting
///   camera. A click that does not move is still a click, and the pointer comes back where it was.
///
/// ```
/// use frus_widgets::{Container, PointerButton, PointerCapture};
///
/// #[derive(Clone)]
/// enum Msg { Turn { x: f32, y: f32 }, Playing(bool) }
///
/// fn scene(playing: bool) -> PointerCapture<Msg> {
///     PointerCapture::new(Container::new().width(300.0).height(200.0))
///         .active(playing)
///         .while_held(PointerButton::Secondary)
///         .on_move(|motion| Msg::Turn { x: motion.delta.x, y: motion.delta.y })
///         .on_change(Msg::Playing)
/// }
/// # scene(true);
/// ```
///
/// While it is captured, nothing else hears the mouse: its buttons go to
/// [`on_button`](Self::on_button) and its wheel to [`on_wheel`](Self::on_wheel). The keys and the
/// fingers go on as before.
///
/// **The person always gets the pointer back.** It is let go of when the window loses the focus, when
/// the widget goes away, when a dialog opens over it, and in a browser with Escape.
/// [`on_change`](Self::on_change) says so. Once lost it is not taken again until `active` has been
/// false, or the widget is clicked.
///
/// **Where**: Windows, macOS, Linux, the web and Android 8 and later. A browser captures it only
/// after a click or a key in the page. Where the system refuses, as on iOS, `active` hears
/// `on_change(false)`, and a button held still sends its movements, up to the edge of the screen.
///
/// A transparent wrapper: it is its child, laid out and painted exactly as the child would be
/// without it.
pub struct PointerCapture<Msg = crate::callback::Callback> {
    inner: Box<dyn Widget<Msg>>,
    rule: CaptureRule,
    on_move: Option<Box<dyn Fn(CapturedMotion) -> Msg>>,
    on_button: Option<Box<dyn Fn(CapturedButton) -> Msg>>,
    on_wheel: Option<Box<dyn Fn(WheelEvent) -> Msg>>,
    on_change: Option<Box<dyn Fn(bool) -> Msg>>,
}

impl<Msg> PointerCapture<Msg> {
    /// May capture the mouse for `child`. It never does until [`active`](Self::active) or
    /// [`while_held`](Self::while_held) says when.
    pub fn new(child: impl Widget<Msg> + 'static) -> Self {
        Self {
            inner: Box::new(child),
            rule: CaptureRule::default(),
            on_move: None,
            on_button: None,
            on_wheel: None,
            on_change: None,
        }
    }

    /// Captures the mouse for as long as `active` is true, wherever the pointer is.
    ///
    /// The application says when it ends, so it should give a way out: a key, and
    /// [`on_change`](Self::on_change), which says when the system took the mouse back.
    pub fn active(mut self, active: bool) -> Self {
        self.rule.active = active;
        self
    }

    /// Captures the mouse while one of `buttons`, pressed on the child, is dragged, and until that
    /// button lifts.
    ///
    /// The capture begins once the mouse has moved a few pixels: until then the press is the
    /// child's, as without this, and then the child hears it cancelled. A press on a button, a
    /// slider or a field inside is theirs.
    pub fn while_held(mut self, buttons: impl Into<PointerButtons>) -> Self {
        self.rule.held = buttons.into();
        self
    }

    /// The captured mouse moved: `build` is given how far. What came in together is told once.
    pub fn on_move<R1: crate::callback::IntoMsg<Msg>>(
        mut self,
        build: impl Fn(CapturedMotion) -> R1 + 'static,
    ) -> Self {
        let build = crate::callback::handler1(build);
        self.on_move = Some(Box::new(build));
        self
    }

    /// A button of the captured mouse went down or came up. The one that
    /// [began it](Self::while_held) is not told: [`on_change`](Self::on_change) is.
    pub fn on_button<R1: crate::callback::IntoMsg<Msg>>(
        mut self,
        build: impl Fn(CapturedButton) -> R1 + 'static,
    ) -> Self {
        let build = crate::callback::handler1(build);
        self.on_button = Some(Box::new(build));
        self
    }

    /// The wheel of the captured mouse turned.
    pub fn on_wheel<R1: crate::callback::IntoMsg<Msg>>(
        mut self,
        build: impl Fn(WheelEvent) -> R1 + 'static,
    ) -> Self {
        let build = crate::callback::handler1(build);
        self.on_wheel = Some(Box::new(build));
        self
    }

    /// The mouse is captured (`true`), or the pointer is back (`false`): the application asked, the
    /// button lifted, the person took it back, or the system refused.
    pub fn on_change<R1: crate::callback::IntoMsg<Msg>>(
        mut self,
        build: impl Fn(bool) -> R1 + 'static,
    ) -> Self {
        let build = crate::callback::handler1(build);
        self.on_change = Some(Box::new(build));
        self
    }

    /// A capture is not a box: its child's own, unchanged.
    fn restyle(&self, base: frus_layout::Style) -> frus_layout::Style {
        base
    }
}

crate::transparent::forward_transparent!(capture PointerCapture {
    /// This one, unless the child is one itself: then the child is the one at this place.
    fn pointer_capture(&self) -> CaptureRule {
        let inner = self.inner.pointer_capture();
        if inner.is_empty() { self.rule } else { inner }
    }

    fn on_capture_event(&self, event: CaptureEvent) -> Option<Msg> {
        if !self.inner.pointer_capture().is_empty() {
            return self.inner.on_capture_event(event);
        }
        match event {
            CaptureEvent::Changed(held) => self.on_change.as_ref().map(|build| build(held)),
            CaptureEvent::Move(motion) => self.on_move.as_ref().map(|build| build(motion)),
            CaptureEvent::Button(button) => self.on_button.as_ref().map(|build| build(button)),
            CaptureEvent::Wheel(wheel) => self.on_wheel.as_ref().map(|build| build(wheel)),
        }
    }

    /// Forwarded, as for every transparent wrapper: a capture is not an identity, a place, a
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
    use crate::{build_ui, Container, Dialog, GestureDetector, Keyed, Runtime, Stack, Theme, Ui};
    use frus_core::Size;

    fn block() -> Container<u8> {
        Container::new().width(100.0).height(100.0)
    }

    fn ui_of(root: &dyn Widget<u8>, runtime: &Runtime) -> Ui<u8> {
        build_ui(root, Size::new(200.0, 200.0), runtime, &Theme::default())
    }

    #[test]
    fn a_wrapper_around_a_capture_is_it_too() {
        let wrapped = Keyed::new(
            4u64,
            GestureDetector::new(
                PointerCapture::new(block())
                    .active(true)
                    .on_change(u8::from),
            )
            .on_tap(7),
        );
        assert!(wrapped.pointer_capture().active);
        assert_eq!(
            wrapped.on_capture_event(CaptureEvent::Changed(true)),
            Some(1)
        );
        assert_eq!(Widget::on_click(&wrapped), Some(7));
        assert!(Widget::<u8>::pointer_capture(&block()).is_empty());
    }

    #[test]
    fn the_button_and_the_place_say_which_one_is_dragged() {
        let tree = Container::<u8>::new()
            .repaint_boundary()
            .width(200.0)
            .height(200.0)
            .child(PointerCapture::new(block()).while_held(PointerButton::Secondary));
        let runtime = Runtime::default();
        // Twice: the second is read from the paint cache.
        for _ in 0..2 {
            let ui = ui_of(&tree, &runtime);
            let inside = Point::new(20.0, 20.0);
            assert!(ui.capture_at(inside, PointerButton::Secondary).is_some());
            assert_eq!(ui.capture_at(inside, PointerButton::Primary), None);
            let outside = Point::new(150.0, 20.0);
            assert_eq!(ui.capture_at(outside, PointerButton::Secondary), None);
            assert_eq!(ui.active_capture(), None);
        }
    }

    #[test]
    fn a_dialog_over_it_gives_the_pointer_back() {
        let scene = || PointerCapture::new(block()).active(true);
        let runtime = Runtime::default();
        let alone = ui_of(&scene(), &runtime).active_capture();
        assert_eq!(alone.map(|(_, whole)| whole.width), Some(100.0));
        let under = Dialog::new(true).child(block()).body(scene());
        assert_eq!(ui_of(&under, &runtime).active_capture(), None);
        // What is merely drawn over it does not.
        let marked = Stack::new().layer(scene()).layer(block());
        assert!(ui_of(&marked, &runtime).active_capture().is_some());
    }
}
