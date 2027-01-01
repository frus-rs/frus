// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`Listener`]: the pointer's raw events on a part of the screen, and [`OrientationBuilder`].

use frus_core::{Orientation, Point, Size};

use crate::layoutbuilder::LayoutBuilder;
use crate::widget::Widget;

/// What happened to the pointer, as a [`Listener`] hears it (milestone 586).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenerEventKind {
    /// A finger touched, or a mouse button went down, inside the listener.
    Down,
    /// The pointer that went down inside moved — wherever it is now.
    Move,
    /// The pointer that went down inside lifted, or let go of a button — wherever it is now.
    Up,
    /// The gesture was interrupted: the application went to the background, the touch was
    /// taken back by the system.
    Cancel,
    /// A mouse moved inside the listener with no button held.
    Hover,
}

/// A button of the mouse (milestone 1068).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointerButton {
    /// The main one, usually the left. A finger is one too.
    Primary,
    /// The one that opens a menu, usually the right.
    Secondary,
    /// The middle one, or the wheel pressed down.
    Middle,
    /// The one on the side that goes back.
    Back,
    /// The one on the side that goes forward.
    Forward,
}

/// Several buttons of the mouse, or none (milestone 1068).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointerButtons(u8);

impl PointerButtons {
    /// No button.
    pub const NONE: Self = Self(0);
    /// The main one.
    pub const PRIMARY: Self = Self::of(PointerButton::Primary);
    /// The one that opens a menu.
    pub const SECONDARY: Self = Self::of(PointerButton::Secondary);
    /// The middle one.
    pub const MIDDLE: Self = Self::of(PointerButton::Middle);
    /// All of them.
    pub const ALL: Self = Self(0b1_1111);

    /// That one alone.
    pub const fn of(button: PointerButton) -> Self {
        Self(1 << button as u8)
    }

    /// Whether `button` is one of them.
    pub const fn contains(self, button: PointerButton) -> bool {
        self.meets(Self::of(button))
    }

    /// Whether some button is in both.
    pub const fn meets(self, others: Self) -> bool {
        self.0 & others.0 != 0
    }

    /// Whether there is none.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// These and `others`.
    pub const fn with(self, others: Self) -> Self {
        Self(self.0 | others.0)
    }

    /// These less `others`.
    pub const fn without(self, others: Self) -> Self {
        Self(self.0 & !others.0)
    }
}

impl From<PointerButton> for PointerButtons {
    fn from(button: PointerButton) -> Self {
        Self::of(button)
    }
}

impl std::ops::BitOr for PointerButtons {
    type Output = Self;
    fn bitor(self, others: Self) -> Self {
        self.with(others)
    }
}

/// One raw event of the pointer, in the listener's own coordinates (milestone 586).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListenerEvent {
    /// What happened.
    pub kind: ListenerEventKind,
    /// Where the pointer is, in the listener's coordinates — outside its box for a move or a
    /// release that left it.
    pub local: Point,
    /// Whether the pointer is a finger rather than a mouse.
    pub touch: bool,
    /// Which pointer it is (milestone 1066): 0 for the mouse, and for a finger the least number
    /// from 1 that no other finger on the window has. It is the same from the moment the finger
    /// touches until it lifts, and then free for the next.
    pub pointer: u32,
    /// The button this is about, for a press, a release and a cancel (milestone 1068): each button
    /// the listener [hears](Listener::buttons) has its own. `None` for a move and a hover.
    pub button: Option<PointerButton>,
    /// The buttons held, once this has happened. A finger that touches holds the main one.
    pub buttons: PointerButtons,
    /// The modifier keys held.
    pub modifiers: KeyModifiers,
}

/// The modifier keys held down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyModifiers {
    /// Control.
    pub ctrl: bool,
    /// Shift.
    pub shift: bool,
    /// Alt, or Option.
    pub alt: bool,
    /// Command, or the Windows key.
    pub meta: bool,
}

impl KeyModifiers {
    /// Whether the **platform's own modifier** is held: Command on an Apple keyboard, Control on
    /// any other.
    pub fn primary(&self) -> bool {
        if crate::keyboard_platform().is_apple() {
            self.meta
        } else {
            self.ctrl
        }
    }
}

/// One turn of the mouse wheel, or a scroll of a touchpad, over a [`Listener`] (milestone 1064).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelEvent {
    /// Where the pointer is, in the listener's coordinates.
    pub local: Point,
    /// How far, in logical pixels: `y` is positive when the wheel turns towards the person, which
    /// brings what is further down into view, and `x` is positive towards what is further right.
    pub delta: Point,
    /// A touchpad, or a wheel that says pixels rather than notches: many small steps. A notch of
    /// an ordinary wheel is 40 pixels.
    pub precise: bool,
    /// The keys held. Shift has not been acted on: a list scrolls sideways with it, and here
    /// `delta` is what the wheel said.
    pub modifiers: KeyModifiers,
}

/// What is done with an event that others may want too: the mouse wheel, for a [`Listener`]
/// (milestone 1064), and a key, for a [`KeyboardListener`](crate::KeyboardListener) (milestone
/// 1068).
///
/// An `Option` is one too: `Some` message keeps the event, `None` passes it on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventAnswer<Msg = crate::callback::Callback> {
    /// Not for this one: the next listener is asked, and then the wheel scrolls the page, the key
    /// does what it usually does.
    Pass,
    /// The same, and a message is sent.
    PassWith(Msg),
    /// Kept: nothing else hears it. For a view that moves with no message, such as a GPU pass
    /// whose version changed.
    Keep,
    /// Kept, and a message is sent.
    KeepWith(Msg),
}

impl<Msg> From<Option<Msg>> for EventAnswer<Msg> {
    fn from(message: Option<Msg>) -> Self {
        message.map_or(Self::Pass, Self::KeepWith)
    }
}

impl<Msg> EventAnswer<Msg> {
    /// Whether the event is kept, and the message.
    pub(crate) fn into_parts(self) -> (bool, Option<Msg>) {
        match self {
            Self::Pass => (false, None),
            Self::PassWith(message) => (false, Some(message)),
            Self::Keep => (true, None),
            Self::KeepWith(message) => (true, Some(message)),
        }
    }
}

/// **Hears the pointer's raw events** on its child: down, move, up, cancel, and a mouse's
/// hover — the reference's `Listener`.
///
/// Unlike a [`GestureDetector`](crate::GestureDetector), it does not recognise anything and
/// competes with nothing: a scroll under the finger still scrolls, a button still takes its
/// tap, and the listener hears every event all the same. A pointer that went down inside it
/// is followed **wherever it goes** until it lifts. That is what a drawing surface, a custom
/// slider or a gesture of the application's own is built on.
///
/// ```
/// use frus_widgets::{Container, Listener, ListenerEventKind};
///
/// #[derive(Clone)]
/// enum Msg { Ink(f32, f32), Lift }
///
/// let _pad: Listener<Msg> = Listener::new(Container::new().width(300.0).height(200.0), |event| {
///     match event.kind {
///         ListenerEventKind::Down | ListenerEventKind::Move => {
///             Some(Msg::Ink(event.local.x, event.local.y))
///         }
///         ListenerEventKind::Up | ListenerEventKind::Cancel => Some(Msg::Lift),
///         ListenerEventKind::Hover => None,
///     }
/// });
/// ```
///
/// It hears the main button of the mouse, and the others once [`buttons`](Self::buttons) asks for
/// them. The mouse wheel is heard with [`on_wheel`](Self::on_wheel), which may keep it.
///
/// A transparent wrapper: it is its child, laid out and painted exactly as the child would be
/// without it. Every listener under the pointer hears a press, the innermost first.
pub struct Listener<Msg = crate::callback::Callback> {
    inner: Box<dyn Widget<Msg>>,
    on_event: Box<dyn Fn(ListenerEvent) -> Option<Msg>>,
    on_wheel: Option<OnWheel<Msg>>,
    buttons: PointerButtons,
}

type OnWheel<Msg> = Box<dyn Fn(WheelEvent) -> EventAnswer<Msg>>;

impl<Msg> Listener<Msg> {
    /// Hears the pointer on `child`: `on_event` answers each event with a message, or with
    /// nothing.
    pub fn new(
        child: impl Widget<Msg> + 'static,
        on_event: impl Fn(ListenerEvent) -> Option<Msg> + 'static,
    ) -> Self {
        Self {
            inner: Box::new(child),
            on_event: Box::new(on_event),
            on_wheel: None,
            buttons: PointerButtons::PRIMARY,
        }
    }

    /// Hears **these buttons of the mouse** (milestone 1068), and no others: only the main one
    /// by default, so that a drawing surface does not draw with the right button.
    ///
    /// Each button is pressed and released by itself, and the event's `button` says which. The
    /// moves come once, as long as one of them is held, with `buttons` for those that are. A right
    /// click still opens the menu of what is under it: a drag that must not is a
    /// [`GestureDetector`](crate::GestureDetector::on_button_pan)'s.
    ///
    /// ```
    /// use frus_widgets::{Container, Listener, ListenerEventKind, PointerButton, PointerButtons};
    ///
    /// #[derive(Clone)]
    /// enum Msg { Look { x: f32, y: f32 }, Fly(bool) }
    ///
    /// let _scene: Listener<Msg> =
    ///     Listener::new(Container::new().width(300.0).height(200.0), |event| {
    ///         match (event.kind, event.button) {
    ///             (ListenerEventKind::Down, Some(PointerButton::Secondary)) => Some(Msg::Fly(true)),
    ///             (ListenerEventKind::Up | ListenerEventKind::Cancel, _) => Some(Msg::Fly(false)),
    ///             (ListenerEventKind::Move, _) => {
    ///                 Some(Msg::Look { x: event.local.x, y: event.local.y })
    ///             }
    ///             _ => None,
    ///         }
    ///     })
    ///     .buttons(PointerButtons::SECONDARY);
    /// ```
    pub fn buttons(mut self, buttons: impl Into<PointerButtons>) -> Self {
        self.buttons = buttons.into();
        self
    }

    /// Hears **the mouse wheel** and a touchpad's scroll (milestone 1064), and says whether to
    /// keep it: a map or a scene that zooms with the wheel must not have the page around it
    /// scroll too.
    ///
    /// The innermost is asked first, as for a finger. A list inside the child that has something
    /// to scroll takes the wheel before this listener; a list around it only gets what this one
    /// passes on.
    ///
    /// ```
    /// use frus_widgets::{Container, Listener, EventAnswer};
    ///
    /// #[derive(Clone)]
    /// enum Msg { Zoom { by: f32, x: f32, y: f32 } }
    ///
    /// let _map: Listener<Msg> = Listener::new(Container::new().width(300.0).height(200.0), |_| None)
    ///     .on_wheel(|wheel| {
    ///         // With Control, zoom about the pointer; without, let the page scroll.
    ///         if !wheel.modifiers.primary() {
    ///             return EventAnswer::Pass;
    ///         }
    ///         EventAnswer::KeepWith(Msg::Zoom {
    ///             by: (-wheel.delta.y / 400.0).exp(),
    ///             x: wheel.local.x,
    ///             y: wheel.local.y,
    ///         })
    ///     });
    /// ```
    pub fn on_wheel<A: Into<EventAnswer<Msg>>>(
        mut self,
        on_wheel: impl Fn(WheelEvent) -> A + 'static,
    ) -> Self {
        self.on_wheel = Some(Box::new(move |event| on_wheel(event).into()));
        self
    }

    /// A listener is not a box: its child's own, unchanged.
    fn restyle(&self, base: frus_layout::Style) -> frus_layout::Style {
        base
    }
}

crate::transparent::forward_transparent!(listener Listener {
    /// This one — and a child that is a listener too is the same place, heard by both.
    fn pointer_listener(&self) -> bool {
        true
    }

    /// Its own, and those of a child that is a listener too.
    fn pointer_buttons(&self) -> PointerButtons {
        match self.inner.pointer_listener() {
            true => self.buttons | self.inner.pointer_buttons(),
            false => self.buttons,
        }
    }

    fn on_pointer_event(&self, event: ListenerEvent) -> Vec<Msg> {
        let mut messages = self.inner.on_pointer_event(event);
        // The shell sends what any of the listeners at this place hears.
        let hears = match event.kind {
            ListenerEventKind::Hover => true,
            ListenerEventKind::Move => self.buttons.meets(event.buttons),
            _ => event.button.is_none_or(|button| self.buttons.contains(button)),
        };
        if hears {
            messages.extend((self.on_event)(event));
        }
        messages
    }

    fn on_pointer_wheel(&self, event: WheelEvent, messages: &mut Vec<Msg>) -> bool {
        if self.inner.on_pointer_wheel(event, messages) {
            return true;
        }
        let Some(on_wheel) = &self.on_wheel else {
            return false;
        };
        let (keeps, message) = on_wheel(event).into_parts();
        messages.extend(message);
        keeps
    }

    /// Forwarded, as for every transparent wrapper: a listener is not an identity, a place, a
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

/// Builds from **the orientation of the box it is given** — the reference's
/// `OrientationBuilder`: landscape when the box is wider than tall, portrait otherwise.
///
/// The box, not the window: a panel beside a list on a wide window is portrait if it is
/// taller than wide, whatever the window is. It takes all the room on offer, as an
/// [`Aligned`](crate::Aligned) does, so that the box it decides on is that room and not the
/// size of what it built; along a row's or a column's own direction, shared with other
/// children, the room is only its content's. It is a [`LayoutBuilder`], with what that says
/// about state: the content is built on the fly from the box, and keeps none.
///
/// ```
/// use frus_core::Orientation;
/// use frus_widgets::{column, row, text, OrientationBuilder};
///
/// let _gallery: frus_widgets::LayoutBuilder<()> = OrientationBuilder::new(|orientation| {
///     match orientation {
///         Orientation::Landscape => row![text("a"), text("b")],
///         Orientation::Portrait => column![text("a"), text("b")],
///     }
/// });
/// ```
pub struct OrientationBuilder;

impl OrientationBuilder {
    /// A builder from `build`, given the orientation of the box.
    #[allow(clippy::new_ret_no_self)]
    pub fn new<Msg: 'static, W: Widget<Msg> + 'static>(
        build: impl Fn(Orientation) -> W + 'static,
    ) -> LayoutBuilder<Msg> {
        LayoutBuilder::new(move |size: Size| build(Orientation::from_size(size.width, size.height)))
            .filling()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_ui, Container, Keyed, Runtime, Theme};
    use frus_core::{Color, Primitive};

    /// **The orientation is the box's, not the window's**: the same builder in a wide box and
    /// a tall one, in one window, builds each way.
    #[test]
    fn the_orientation_is_the_boxs() {
        let (red, blue) = (Color::rgb(1.0, 0.0, 0.0), Color::rgb(0.0, 0.0, 1.0));
        let pick = move || {
            OrientationBuilder::new(move |orientation| {
                let color = if orientation == Orientation::Landscape {
                    red
                } else {
                    blue
                };
                Container::<()>::new().width(10.0).height(10.0).color(color)
            })
        };
        let colour_in = |width: f32, height: f32| {
            let root = Container::<()>::new()
                .width(width)
                .height(height)
                .child(pick());
            let ui = build_ui(
                &root,
                Size::new(400.0, 400.0),
                &Runtime::default(),
                &Theme::default(),
            );
            ui.scene().primitives().iter().find_map(|p| match p {
                Primitive::Rect { color, .. } if *color == red || *color == blue => Some(*color),
                _ => None,
            })
        };
        assert_eq!(colour_in(300.0, 100.0), Some(red), "a wide box");
        assert_eq!(
            colour_in(100.0, 300.0),
            Some(blue),
            "a tall box, in the same window"
        );
    }

    /// **Two listeners at one place both hear**, the inner one first, and a wrapper forwards
    /// them.
    #[test]
    fn listeners_at_one_place_both_hear() {
        let inner = Listener::new(Container::<u8>::new(), |_| Some(1));
        let outer = Listener::new(inner, |_| Some(2));
        let wrapped = Keyed::new(5u64, outer);
        assert!(wrapped.pointer_listener());
        let event = ListenerEvent {
            kind: ListenerEventKind::Down,
            local: Point::new(0.0, 0.0),
            touch: true,
            pointer: 1,
            button: Some(PointerButton::Primary),
            buttons: PointerButtons::PRIMARY,
            modifiers: KeyModifiers::default(),
        };
        assert_eq!(wrapped.on_pointer_event(event), vec![1, 2]);
        assert!(!Widget::<u8>::pointer_listener(&Container::<u8>::new()));
    }

    /// Two listeners at one place hear each its own buttons, and the place hears both.
    #[test]
    fn a_listener_hears_its_buttons_alone() {
        let inner = Listener::new(Container::<u8>::new(), |_| Some(1));
        let outer = Listener::new(inner, |_| Some(2))
            .buttons(PointerButtons::SECONDARY | PointerButtons::MIDDLE);
        let wrapped = Keyed::new(5u64, outer);
        let heard = wrapped.pointer_buttons();
        assert!(heard.contains(PointerButton::Primary) && heard.contains(PointerButton::Middle));
        assert!(!heard.contains(PointerButton::Back));
        assert_eq!(
            heard
                .without(PointerButtons::PRIMARY)
                .without(PointerButtons::MIDDLE),
            PointerButtons::SECONDARY
        );
        let sent = |kind, button: Option<PointerButton>, buttons| {
            wrapped.on_pointer_event(ListenerEvent {
                kind,
                local: Point::new(0.0, 0.0),
                touch: false,
                pointer: 0,
                button,
                buttons,
                modifiers: KeyModifiers::default(),
            })
        };
        let (none, both) = (PointerButtons::NONE, PointerButtons::ALL);
        let right = PointerButtons::SECONDARY;
        assert_eq!(
            sent(ListenerEventKind::Down, Some(PointerButton::Primary), none),
            [1]
        );
        assert_eq!(
            sent(ListenerEventKind::Up, Some(PointerButton::Secondary), none),
            [2]
        );
        assert_eq!(sent(ListenerEventKind::Move, None, right), [2]);
        assert_eq!(sent(ListenerEventKind::Move, None, both), [1, 2]);
        assert_eq!(sent(ListenerEventKind::Hover, None, none), [1, 2]);
    }

    /// At one place the inner listener is asked for the wheel first, and the outer one only for
    /// what it passes on.
    #[test]
    fn the_wheel_is_kept_by_the_first_that_wants_it() {
        let event = |ctrl: bool| WheelEvent {
            local: Point::new(0.0, 0.0),
            delta: Point::new(0.0, 40.0),
            precise: false,
            modifiers: KeyModifiers {
                ctrl,
                ..KeyModifiers::default()
            },
        };
        let inner = Listener::new(Container::<u8>::new(), |_| None).on_wheel(|wheel| {
            match wheel.modifiers.ctrl {
                true => EventAnswer::KeepWith(1),
                false => EventAnswer::PassWith(2),
            }
        });
        let middle = Listener::new(inner, |_| None);
        let outer = Listener::new(middle, |_| None).on_wheel(|_| Some(3));
        let wrapped = Keyed::new(5u64, outer);
        let mut sent = Vec::new();
        assert!(wrapped.on_pointer_wheel(event(true), &mut sent));
        assert_eq!(sent, [1]);
        sent.clear();
        assert!(wrapped.on_pointer_wheel(event(false), &mut sent));
        assert_eq!(sent, [2, 3]);
        let quiet = Listener::new(Container::<u8>::new(), |_| None).on_wheel(|_| None);
        assert!(!quiet.on_pointer_wheel(event(true), &mut sent));
        let quiet = quiet.on_wheel(|_| EventAnswer::Keep);
        assert!(quiet.on_pointer_wheel(event(true), &mut sent));
        assert_eq!(sent.len(), 2);
    }

    /// The wheel is offered to a listener unless something that scrolls is inside it, also when
    /// a header drawn over its section has changed places with it.
    #[test]
    fn a_list_inside_comes_before_the_listener() {
        let hears = |height: f32| {
            let list = crate::SingleChildScrollView::<u8>::new()
                .width(50.0)
                .height(20.0)
                .child(Container::new().width(50.0).height(500.0));
            Listener::new(
                Container::new().width(200.0).height(height).child(list),
                |_| None,
            )
        };
        let tree = crate::StickyHeader::new(hears(40.0), hears(100.0));
        let size = Size::new(200.0, 200.0);
        let ui = build_ui(&tree, size, &Runtime::default(), &Theme::default());
        let asked = |x: f32, y: f32, takes: bool| {
            let at = ui.wheel_listeners_at(Point::new(x, y), |_| takes);
            at.iter().map(|(_, rect)| rect.height).collect::<Vec<_>>()
        };
        for (y, height) in [(10.0, 40.0), (50.0, 100.0)] {
            assert_eq!(asked(150.0, y, true), [height], "beside the list");
            assert!(asked(20.0, y, true).is_empty(), "over the list");
            assert_eq!(
                asked(20.0, y, false),
                [height],
                "one with nothing to scroll"
            );
        }
    }

    /// **A listener is found under the pointer, the innermost first, also from a frame replayed
    /// from the paint cache.**
    #[test]
    fn a_listener_is_found_even_from_the_cache() {
        let tree = Listener::new(
            Container::<u8>::new()
                .repaint_boundary()
                .width(200.0)
                .height(200.0)
                .child(Listener::new(
                    Container::new().width(50.0).height(50.0),
                    |_| None,
                )),
            |_| None,
        );
        let (rt, theme) = (Runtime::default(), Theme::default());
        let size = Size::new(200.0, 200.0);
        let first = build_ui(&tree, size, &rt, &theme);
        let second = build_ui(&tree, size, &rt, &theme);
        assert_eq!(rt.paint_cache.borrow().last_frame_stats().0, 1, "replayed");
        for ui in [&first, &second] {
            let inside = ui.pointer_listeners_at(Point::new(20.0, 20.0));
            assert_eq!(inside.len(), 2);
            assert_eq!(inside[0].1.width, 50.0, "the inner one first");
            assert_eq!(ui.pointer_listeners_at(Point::new(150.0, 150.0)).len(), 1);
        }
    }
}
