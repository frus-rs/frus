// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`Tooltip`]: a short label that appears while a pointer rests on something.
//!
//! The framework has had the *place a tooltip goes* since the overlay system was built
//! — [`Placement::Tooltip`] positions a bubble above its anchor, flips it below when
//! there is no room above, nudges it back inside a window edge, and shows it only while
//! the anchor is hovered — and **nothing used it**. This is the widget that does.

use frus_core::{
    BorderRadius, Color, Insets, Point, Rect, ResolvedTextStyle, Scene, ShapeBorder, TextAlign,
    TextStyle,
};
use frus_layout::{Dimension, Style};

use crate::interaction::Status;
use crate::portal::Placement;
use crate::theme::Theme;
use crate::widget::Widget;

/// The room kept round the label. The reference gives a tooltip sixteen pixels either
/// side on a touch platform and eight on a pointer one (`tooltip.dart`); this takes the
/// pointer pair, since a bubble that appears on hover is a pointer's idiom, and leaves
/// both to [`Tooltip::padding`].
const PAD_X: f32 = 8.0;
const PAD_Y: f32 = 4.0;

/// How wide a bubble is allowed to get before its text wraps. Not a number the reference
/// has — it constrains a tooltip by the window — but a bubble as wide as a desktop
/// window is not a tooltip, it is a paragraph that appeared under the mouse.
const MAX_WIDTH: f32 = 320.0;

/// The bubble's corner (`tooltip.dart:496`). Small, and deliberately not
/// `Theme::radius`: a tooltip is not a surface of the interface, it is a label on top of
/// one, and it reads as attached to what it describes rather than as another panel.
const RADIUS: f32 = 4.0;

/// How long a mouse rests on the child before the bubble shows, in seconds, when neither the
/// tooltip nor the theme says: none, as in the reference (`tooltip.dart:394`).
pub const TOOLTIP_WAIT_DURATION: f32 = 0.0;
/// How long the bubble stays once the finger that brought it up has lifted, in seconds
/// (`tooltip.dart:392`).
pub const TOOLTIP_SHOW_DURATION: f32 = 1.5;
/// How long the bubble stays once a mouse has left the child, in seconds
/// (`tooltip.dart:393`): long enough that a pointer slipping off the edge for a moment
/// does not make it flicker.
pub const TOOLTIP_EXIT_DURATION: f32 = 0.1;

/// **What brings a tooltip up under a finger.** A mouse always shows it by resting on the
/// child; this says what a touch does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TooltipTriggerMode {
    /// A finger held on the child past the long-press delay — the default. A tap shows
    /// nothing, so a tooltip never flashes over the button it was tapping.
    #[default]
    LongPress,
    /// A tap on the child. For a child that does nothing else when tapped, such as an
    /// information icon.
    Tap,
    /// Nothing a finger does: the application shows it with [`Tooltip::open`].
    Manual,
}

/// **The timing of a tooltip**, as a widget gives it to the walk
/// ([`Widget::tooltip_timing`]). Every duration is in seconds, and unset is the theme's, then
/// the framework's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TooltipTiming {
    /// How long a mouse rests on the child before the bubble shows.
    pub wait_duration: Option<f32>,
    /// How long the bubble stays after the finger that brought it up lifts.
    pub show_duration: Option<f32>,
    /// How long the bubble stays after a mouse leaves the child.
    pub exit_duration: Option<f32>,
    /// What brings the bubble up under a finger.
    pub trigger_mode: Option<TooltipTriggerMode>,
    /// Whether the bubble shows, when the application says so itself; `None` leaves it to
    /// the pointer.
    pub open: Option<bool>,
}

/// The timing of one tooltip, resolved against the theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TipDelays {
    pub(crate) wait: f32,
    pub(crate) show: f32,
    pub(crate) exit: f32,
    pub(crate) trigger: TooltipTriggerMode,
}

impl TooltipTiming {
    /// The caller's timing, then the theme's, then the framework's.
    pub(crate) fn resolve(&self, theme: &Theme) -> TipDelays {
        let t = &theme.widgets.tooltip;
        TipDelays {
            wait: self
                .wait_duration
                .or(t.wait_duration)
                .unwrap_or(TOOLTIP_WAIT_DURATION),
            show: self
                .show_duration
                .or(t.show_duration)
                .unwrap_or(TOOLTIP_SHOW_DURATION),
            exit: self
                .exit_duration
                .or(t.exit_duration)
                .unwrap_or(TOOLTIP_EXIT_DURATION),
            trigger: self.trigger_mode.or(t.trigger_mode).unwrap_or_default(),
        }
    }
}

/// What a delay may fall short by and still be over: the clock is an `f32` of seconds, in
/// which `2.1 - 2.0` is a hair under `0.1`.
const CLOCK_SLACK: f32 = 1e-4;

/// **What the runtime keeps about one tooltip** between frames: whether its child was under
/// the pointer and since when, whether the bubble shows, and until when once a finger has
/// lifted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct TipIntent {
    pub(crate) over: bool,
    pub(crate) since: f32,
    pub(crate) shown: bool,
    pub(crate) until: Option<f32>,
}

/// What the pointer is doing this frame, as far as one tooltip is concerned.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct TipInput {
    /// The tooltip's child is the hovered widget.
    pub(crate) over: bool,
    /// Some pointer is in the window: a mouse inside it, or a finger down.
    pub(crate) present: bool,
    /// That pointer, or the last one, is a finger.
    pub(crate) touch: bool,
    /// The finger down has rested past the long-press delay.
    pub(crate) held: bool,
}

/// One frame of a tooltip's timing, at time `now`. Returns whether a delay is still
/// **running**, and so whether another frame is needed.
///
/// - A mouse shows the bubble once it has rested `wait` seconds on the child, and hides it
///   `exit` seconds after leaving.
/// - A finger shows it on a long press, or on a tap in [`TooltipTriggerMode::Tap`]; the
///   bubble stays `show` seconds after the finger lifts. A finger coming down anywhere else
///   hides it at once.
pub(crate) fn step_tip(intent: &mut TipIntent, input: TipInput, now: f32, d: TipDelays) -> bool {
    if input.touch {
        if !input.present {
            // The finger lifted. Off the child it had been on: what it brought up stays for
            // the show duration, and a tap brings it up in the tap mode.
            if intent.over {
                intent.over = false;
                intent.since = now;
                if intent.shown || d.trigger == TooltipTriggerMode::Tap {
                    intent.shown = true;
                    intent.until = Some(now + d.show);
                }
            }
            return match intent.until {
                Some(until) if intent.shown && now + CLOCK_SLACK >= until => {
                    intent.shown = false;
                    intent.until = None;
                    false
                }
                Some(_) if intent.shown => true,
                _ => false,
            };
        }
        if input.over {
            if !intent.over {
                intent.over = true;
                intent.since = now;
            }
            if input.held && d.trigger == TooltipTriggerMode::LongPress {
                intent.shown = true;
            }
            // Held under the finger, it stays: its clock starts again when it lifts.
            if intent.shown {
                intent.until = None;
            }
        } else {
            // Down somewhere else: whatever showed goes, as a touch elsewhere dismisses it.
            intent.over = false;
            intent.shown = false;
            intent.until = None;
        }
        return false;
    }
    // A mouse.
    intent.until = None;
    if input.over != intent.over {
        intent.over = input.over;
        intent.since = now;
    }
    let elapsed = now - intent.since;
    if input.over && !intent.shown {
        if elapsed + CLOCK_SLACK >= d.wait {
            intent.shown = true;
            return false;
        }
        return true;
    }
    if !input.over && intent.shown {
        if elapsed + CLOCK_SLACK >= d.exit {
            intent.shown = false;
            return false;
        }
        return true;
    }
    false
}

/// **A short label that appears while a pointer rests on something.**
///
/// ```ignore
/// Tooltip::new("Delete this row").child(IconButton::new(Icons::DELETE).on_press(Msg::Delete))
/// ```
///
/// It wraps a child, shows nothing until the child is hovered, and then floats a bubble
/// above it — below, if there is no room above. An empty message shows nothing at all
/// and costs nothing, which is what lets a caller write
/// `Tooltip::new(maybe_hint).child(..)` without branching.
///
/// # When it shows
///
/// A **mouse** shows the bubble once it has rested on the child for
/// [`wait_duration`](Self::wait_duration) (none by default), and hides it
/// [`exit_duration`](Self::exit_duration) after leaving (a tenth of a second). A **finger**
/// shows it on a long press, or on a tap with [`TooltipTriggerMode::Tap`]; the bubble then
/// stays [`show_duration`](Self::show_duration) after the finger lifts (a second and a
/// half), and a touch anywhere else hides it at once. [`open`](Self::open) takes it out of
/// the pointer's hands. The runtime keeps the clock: an application needs no timer.
///
/// ```ignore
/// Tooltip::new("What this field is for")
///     .trigger_mode(TooltipTriggerMode::Tap)
///     .show_duration(3.0)
///     .child(Icon::new(Icons::INFO))
/// ```
pub struct Tooltip<Msg = crate::callback::Callback> {
    /// `[child]`, or `[child, bubble]` when there is something to show.
    children: Vec<Box<dyn Widget<Msg>>>,
    /// The child itself, for its box: `children[0]` holds it without its margin, which
    /// this leaves around itself (milestone 817).
    own: Option<std::rc::Rc<dyn Widget<Msg>>>,
    message: String,
    enabled: bool,
    background: Option<Color>,
    text_style: Option<TextStyle>,
    text_color: Option<Color>,
    text_align: Option<TextAlign>,
    padding: Option<Insets>,
    shape: Option<ShapeBorder>,
    max_width: Option<f32>,
    timing: TooltipTiming,
}

impl<Msg: Clone + 'static> Tooltip<Msg> {
    /// Creates a tooltip carrying `message`. Add the thing it describes with
    /// [`child`](Self::child).
    ///
    /// An **empty** message is not an error: the tooltip becomes the child and nothing
    /// else, so a caller with an optional hint does not have to branch.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            children: Vec::new(),
            own: None,
            message: message.into(),
            enabled: true,
            background: None,
            text_style: None,
            text_color: None,
            text_align: None,
            padding: None,
            shape: None,
            max_width: None,
            timing: TooltipTiming::default(),
        }
    }

    /// **How long a mouse rests** on the child before the bubble shows, in seconds, over
    /// the theme's and none.
    #[must_use]
    pub fn wait_duration(mut self, seconds: f32) -> Self {
        self.timing.wait_duration = Some(seconds.max(0.0));
        self
    }

    /// **How long the bubble stays after a finger lifts**, in seconds, over the theme's and
    /// 1.5.
    #[must_use]
    pub fn show_duration(mut self, seconds: f32) -> Self {
        self.timing.show_duration = Some(seconds.max(0.0));
        self
    }

    /// **How long the bubble stays after a mouse leaves** the child, in seconds, over the
    /// theme's and 0.1.
    #[must_use]
    pub fn exit_duration(mut self, seconds: f32) -> Self {
        self.timing.exit_duration = Some(seconds.max(0.0));
        self
    }

    /// **What brings the bubble up under a finger**, over the theme's and a long press. A
    /// mouse shows it by resting on the child whatever this says.
    #[must_use]
    pub fn trigger_mode(mut self, mode: TooltipTriggerMode) -> Self {
        self.timing.trigger_mode = Some(mode);
        self
    }

    /// **Shows the bubble, or hides it, whatever the pointer does**: for a tooltip the
    /// application brings up itself, as [`TooltipTriggerMode::Manual`] expects.
    #[must_use]
    pub fn open(mut self, open: bool) -> Self {
        self.timing.open = Some(open);
        self
    }

    /// The widget the tooltip describes.
    #[must_use]
    pub fn child(mut self, child: impl Widget<Msg> + 'static) -> Self {
        let (own, node) = crate::nested::Unmargined::split(Box::new(child));
        self.own = Some(own);
        if self.children.is_empty() {
            self.children.push(node);
        } else {
            self.children[0] = node;
        }
        self.rebuild();
        self
    }

    /// Whether the tooltip shows at all. A disabled one is its child and nothing more.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self.rebuild();
        self
    }

    /// **The bubble's surface**, over the theme's and `inverse_surface`.
    #[must_use]
    pub fn background(mut self, color: Color) -> Self {
        self.background = Some(color);
        self.rebuild();
        self
    }

    /// The label's type, over the theme's and `body_small`.
    #[must_use]
    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.text_style = Some(style);
        self.rebuild();
        self
    }

    /// The label's colour, over the theme's and `on_inverse_surface`.
    #[must_use]
    pub fn text_color(mut self, color: Color) -> Self {
        self.text_color = Some(color);
        self.rebuild();
        self
    }

    /// How the label sits in the bubble when it has wrapped onto more than one line.
    #[must_use]
    pub fn text_align(mut self, align: TextAlign) -> Self {
        self.text_align = Some(align);
        self.rebuild();
        self
    }

    /// The room kept round the label.
    #[must_use]
    pub fn padding(mut self, padding: Insets) -> Self {
        self.padding = Some(padding);
        self.rebuild();
        self
    }

    /// **What shape the bubble is**, over the theme's and the framework's four.
    #[must_use]
    pub fn shape(mut self, shape: ShapeBorder) -> Self {
        self.shape = Some(shape);
        self.rebuild();
        self
    }

    /// The shorthand for a rounded rectangle.
    #[must_use]
    pub fn radius(self, radius: impl Into<BorderRadius>) -> Self {
        self.shape(ShapeBorder::rounded(radius.into()))
    }

    /// **How wide the bubble may get** before the label wraps.
    #[must_use]
    pub fn max_width(mut self, width: f32) -> Self {
        self.max_width = Some(width);
        self.rebuild();
        self
    }

    /// (Re)builds the bubble (child 1).
    ///
    /// Every builder calls this, so **the order they are written in does not matter** —
    /// the trap milestone 458 found in [`BottomSheet`](crate::BottomSheet), where the
    /// panel is built by one particular method and anything said after it is dropped.
    fn rebuild(&mut self) {
        self.children.truncate(1);
        if self.children.is_empty() || self.message.is_empty() || !self.enabled {
            return;
        }
        self.children.push(Box::new(Bubble {
            message: self.message.clone(),
            background: self.background,
            text_style: self.text_style,
            text_color: self.text_color,
            text_align: self.text_align,
            padding: self.padding,
            shape: self.shape,
            max_width: self.max_width,
        }));
    }
}

impl<Msg: Clone> Widget<Msg> for Tooltip<Msg> {
    fn style(&self) -> Style {
        Style::default()
    }

    /// A tooltip is not a box: it is whatever its child is, with something floating over
    /// it. It forwards the child's structure the way every transparent wrapper in this
    /// crate has to (milestone 425) — a tooltip round a row must not turn the row into a
    /// column.
    fn style_themed(&self, theme: &Theme) -> Style {
        // Everything but the padding, which is the child's own: the child is a node
        // inside this one, and a padding said twice squeezes it by its own room — a
        // button's 24 px either side, since buttons lay out their content (milestone 632).
        // And the margin is left once, by this: the child is held without it.
        self.own
            .as_ref()
            .map(|c| crate::nested::nested_box(c.style_themed(theme)))
            .unwrap_or_default()
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn overlay(&self) -> Option<(&dyn Widget<Msg>, Placement)> {
        self.children
            .get(1)
            .map(|bubble| (bubble.as_ref(), Placement::Tooltip))
    }

    fn tooltip_timing(&self) -> Option<TooltipTiming> {
        Some(self.timing)
    }

    /// A region the pointer enters and leaves, with no cursor of its own: so that the shell
    /// draws a frame when a mouse comes onto a child that is no press target — an icon, a
    /// label — whose bubble would otherwise wait for something else to move.
    fn hover_region(&self) -> Option<crate::HoverRegion> {
        (self.children.len() > 1).then(crate::HoverRegion::default)
    }

    /// A tooltip **says** what it says. Without this the bubble is a picture: the label
    /// is drawn, a sighted reader gets the hint, and a reader who cannot see it gets
    /// nothing — on a control whose whole reason for having a tooltip is usually that
    /// its icon does not say what it does.
    ///
    /// It goes in as a **label**, which
    /// [`SemanticsProperties::over`](frus_core::SemanticsProperties::over) joins to the
    /// child's own on its own line, so a reader hears the hint and the control. The
    /// reference has a separate `tooltip` property and both platforms have a field for
    /// it (`AccessibilityNodeInfo.setTooltipText`, `AXHelp`); this framework's
    /// `SemanticsProperties` does not, and adding it is a change to the platform bridge
    /// rather than to a widget. See the roadmap.
    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        if self.message.is_empty() || !self.enabled {
            return None;
        }
        Some(frus_core::SemanticsProperties::new(frus_core::Role::None).label(self.message.clone()))
    }
}

/// The floating label itself.
///
/// A widget rather than a `Container` holding a `Text`, for the reason every themed
/// panel in this crate is one: the rungs resolve against a `&Theme`, and a tree built by
/// a builder has none in hand.
struct Bubble {
    message: String,
    background: Option<Color>,
    text_style: Option<TextStyle>,
    text_color: Option<Color>,
    text_align: Option<TextAlign>,
    padding: Option<Insets>,
    shape: Option<ShapeBorder>,
    max_width: Option<f32>,
}

impl Bubble {
    /// The label's type, **resolved once** so that the number the box is measured with is
    /// the number the glyphs are drawn at. Resolving is the single place the reader's
    /// font setting is applied (milestone 403).
    fn label_style(&self, theme: Option<&Theme>) -> ResolvedTextStyle {
        self.text_style
            .or(theme.and_then(|t| t.widgets.tooltip.text_style))
            .unwrap_or_else(|| crate::theme::type_scale(theme).body_small)
            .resolved()
    }

    /// Where the lines sit in the bubble once the label has wrapped. It travels with the
    /// width rather than on the style, because an alignment with nothing to align
    /// against is not a setting — see [`TextBlock`](frus_core::TextBlock).
    fn align(&self, theme: Option<&Theme>) -> TextAlign {
        self.text_align
            .or(theme.and_then(|t| t.widgets.tooltip.text_align))
            .unwrap_or(TextAlign::Start)
    }

    fn padding(&self, theme: Option<&Theme>) -> Insets {
        self.padding
            .or(theme.and_then(|t| t.widgets.tooltip.padding))
            .unwrap_or(Insets::new(PAD_Y, PAD_X, PAD_Y, PAD_X))
    }

    fn max_width(&self, theme: Option<&Theme>) -> f32 {
        self.max_width
            .or(theme.and_then(|t| t.widgets.tooltip.max_width))
            .unwrap_or(MAX_WIDTH)
    }

    fn shape_of(&self, theme: &Theme) -> ShapeBorder {
        crate::resolve_shape(
            self.shape,
            theme.widgets.tooltip.shape,
            theme.widgets.tooltip.radius.map(BorderRadius::uniform),
            ShapeBorder::rounded(RADIUS),
        )
    }

    fn sizing(&self, theme: Option<&Theme>) -> Style {
        let padding = self.padding(theme);
        let style = self.label_style(theme);
        let room = (self.max_width(theme) - padding.left - padding.right).max(1.0);
        let measured = frus_text::measure_wrapped_resolved(&self.message, &style, Some(room));
        Style {
            width: Dimension::Length((measured.width + padding.left + padding.right).ceil()),
            height: Dimension::Length((measured.height + padding.top + padding.bottom).ceil()),
            ..Default::default()
        }
    }
}

impl<Msg> Widget<Msg> for Bubble {
    fn style(&self) -> Style {
        self.sizing(None)
    }

    fn style_themed(&self, theme: &Theme) -> Style {
        self.sizing(Some(theme))
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn paint(&self, bounds: Rect, status: Status, theme: &Theme, scene: &mut Scene) {
        let o = status.opacity;
        let t = &theme.widgets.tooltip;
        // The **inverted** surface, which is what a tooltip is everywhere: a label that
        // does not read as another panel of the interface. The reference builds it by
        // hand from white and grey with the theme's brightness in a `switch`
        // (`tooltip.dart:481`); the scheme has had the role for it since it was written.
        let fill = self
            .background
            .or(t.background)
            .unwrap_or(theme.scheme.inverse_surface);
        scene.draw_shape(bounds, self.shape_of(theme), fill.fade(o));
        let padding = self.padding(Some(theme));
        let style = self.label_style(Some(theme));
        let ink = self
            .text_color
            .or(t.text_color)
            .unwrap_or(theme.scheme.on_inverse_surface);
        scene.text_block(
            Point::new(bounds.x + padding.left, bounds.y + padding.top),
            self.message.clone(),
            &style,
            ink.fade(o),
            frus_core::TextBlock {
                width: Some((bounds.width - padding.left - padding.right).max(0.0)),
                soft_wrap: true,
                align: self.align(Some(theme)),
            },
        );
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_ui, Container, Runtime, Size, Text};
    use frus_core::Primitive;

    fn child() -> Container<()> {
        Container::<()>::new().width(40.0).height(20.0)
    }

    /// **The framework had the place a tooltip goes and no tooltip.**
    /// `Placement::Tooltip` positions a bubble above its anchor, flips it below when
    /// there is no room, nudges it inside a window edge and shows it only while the
    /// anchor is hovered — and nothing in the crate used it.
    #[test]
    fn a_tooltip_floats_a_bubble_over_its_child() {
        let tip = Tooltip::<()>::new("Delete this row").child(child());
        assert!(Widget::<()>::overlay(&tip).is_some());
        assert_eq!(
            Widget::<()>::overlay(&tip).map(|(_, placement)| placement),
            Some(Placement::Tooltip)
        );
        assert_eq!(Widget::<()>::children(&tip).len(), 2);
    }

    /// **Nothing to say costs nothing.** An empty message, or a disabled tooltip, is the
    /// child and no overlay at all — which is what lets a caller write
    /// `Tooltip::new(hint)` where `hint` may be empty without branching.
    #[test]
    fn an_empty_message_is_no_tooltip() {
        let empty = Tooltip::<()>::new("").child(child());
        assert!(Widget::<()>::overlay(&empty).is_none());
        assert_eq!(Widget::<()>::children(&empty).len(), 1);

        let off = Tooltip::<()>::new("Something")
            .child(child())
            .enabled(false);
        assert!(Widget::<()>::overlay(&off).is_none());
    }

    /// **A tooltip is not a box.** It is whatever its child is, with something floating
    /// over it — so it forwards the child's own layout rather than replacing it with a
    /// default. Milestone 425's rule, which every transparent wrapper here has to keep.
    #[test]
    fn a_tooltip_forwards_its_child_s_layout() {
        let theme = Theme::default();
        let bare = child().width(123.0);
        let wrapped = Tooltip::<()>::new("hint").child(child().width(123.0));
        assert_eq!(
            Widget::<()>::style_themed(&wrapped, &theme).width,
            Widget::<()>::style_themed(&bare, &theme).width
        );
    }

    /// **A tooltip says what it says.** Without semantics the bubble is a picture: a
    /// sighted reader gets the hint and a reader who cannot see it gets nothing, on a
    /// control that usually has a tooltip *because* its icon does not say what it does.
    #[test]
    fn a_tooltip_is_spoken() {
        let tip = Tooltip::<()>::new("Delete this row").child(child());
        let semantics = Widget::<()>::semantics(&tip).expect("a tooltip speaks");
        assert_eq!(semantics.label.as_deref(), Some("Delete this row"));
        assert!(semantics.is_meaningful(), "so it reaches the tree at all");
        assert!(Widget::<()>::semantics(&Tooltip::<()>::new("").child(child())).is_none());
    }

    fn bubble_of(tip: &Tooltip<()>, theme: &Theme) -> (frus_core::Color, BorderRadius) {
        let (bubble, _) = Widget::<()>::overlay(tip).expect("a bubble");
        let mut scene = Scene::new();
        bubble.paint(
            Rect::new(0.0, 0.0, 100.0, 24.0),
            Status::default(),
            theme,
            &mut scene,
        );
        scene
            .primitives()
            .iter()
            .find_map(|p| match p {
                Primitive::Rect { color, radius, .. } => Some((*color, *radius)),
                _ => None,
            })
            .expect("a surface")
    }

    /// The bubble is the **inverted** surface — the role the scheme has had all along,
    /// where the reference builds the same thing out of white and grey by hand
    /// (`tooltip.dart:481`) — and every part of it answers to a theme and to a caller
    /// over the theme.
    #[test]
    fn a_bubble_is_the_inverted_surface_and_answers_to_a_theme() {
        let theme = Theme::default();
        let plain = Tooltip::<()>::new("hint").child(child());
        assert_eq!(
            bubble_of(&plain, &theme),
            (theme.scheme.inverse_surface, BorderRadius::uniform(RADIUS))
        );

        let mut themed = Theme::default();
        themed.widgets.tooltip.background = Some(Color::rgb(0.2, 0.4, 0.6));
        themed.widgets.tooltip.radius = Some(11.0);
        assert_eq!(
            bubble_of(&plain, &themed),
            (Color::rgb(0.2, 0.4, 0.6), BorderRadius::uniform(11.0))
        );

        let told = Tooltip::<()>::new("hint")
            .child(child())
            .background(Color::rgb(0.9, 0.1, 0.1))
            .radius(3.0);
        assert_eq!(
            bubble_of(&told, &themed),
            (Color::rgb(0.9, 0.1, 0.1), BorderRadius::uniform(3.0))
        );
    }

    /// **A bubble stops growing.** A hint long enough to fill a desktop window is not a
    /// tooltip any more, so the label wraps at `max_width` — the one number here the
    /// reference does not have, since it constrains a tooltip by the window instead.
    #[test]
    fn a_long_hint_wraps_rather_than_crossing_the_window() {
        let theme = Theme::default();
        let long = "This row cannot be deleted while it is the last one left in the table, \
                    because a table with no rows has nothing to describe its columns.";
        let box_of = |width: Option<f32>| {
            let mut tip = Tooltip::<()>::new(long).child(child());
            if let Some(width) = width {
                tip = tip.max_width(width);
            }
            let (bubble, _) = Widget::<()>::overlay(&tip).expect("a bubble");
            let style = bubble.style_themed(&theme);
            match (style.width, style.height) {
                (Dimension::Length(w), Dimension::Length(h)) => (w, h),
                other => panic!("a measured box, not {other:?}"),
            }
        };

        // The box is the widest line plus its padding, so it lands at or just under the
        // allowance rather than exactly on it — the text breaks at a word.
        let (wide_w, wide_h) = box_of(None);
        assert!(
            wide_w <= MAX_WIDTH && wide_w > MAX_WIDTH - 20.0,
            "it filled the allowance and did not cross it: {wide_w}"
        );
        assert!(wide_h > 30.0, "it wrapped onto several lines: {wide_h}");

        // And a caller can say how wide is wide enough. Narrower means taller: the same
        // words in a narrower box.
        let (narrow_w, narrow_h) = box_of(Some(120.0));
        assert!(narrow_w <= 120.0, "{narrow_w}");
        assert!(narrow_h > wide_h, "{narrow_h} vs {wide_h}");
    }

    /// The bubble shows **only while the child is hovered**, which is the overlay
    /// system's own rule for this placement and the reason a tooltip needs no state of
    /// its own. With nothing hovered, the frame has no bubble in it.
    #[test]
    fn a_bubble_waits_for_the_pointer() {
        let tip = Tooltip::<()>::new("hint").child(child());
        let ui = build_ui(
            &tip,
            Size::new(300.0, 200.0),
            &Runtime::default(),
            &Theme::default(),
        );
        let painted = ui.scene().primitives().len();
        assert_eq!(painted, 0, "nothing is hovered, so nothing floats");

        // The same tree with something to draw, to prove the assertion above is not
        // passing because the tooltip draws nothing at all.
        let with_text = Tooltip::<()>::new("hint").child(Text::new("x"));
        let ui = build_ui(
            &with_text,
            Size::new(300.0, 200.0),
            &Runtime::default(),
            &Theme::default(),
        );
        assert!(!ui.scene().primitives().is_empty(), "the child is drawn");
    }

    /// A **mouse** shows a tooltip the moment it hovers; a **finger** must rest past the
    /// long-press delay first, or every tap would flash one — a press hovers its target
    /// while it is held down. The shell turns `touch_dwell_elapsed` on once the finger has
    /// rested; here we drive the three states directly.
    #[test]
    fn a_touch_tooltip_waits_for_the_hold() {
        let tip = Tooltip::<()>::new("HINT").child(Text::new("x"));
        let size = Size::new(300.0, 200.0);
        let anchor = crate::WidgetId::ROOT.child(0);

        let shows = |pointer_touch: bool, dwell: bool| {
            let mut rt = Runtime::default();
            rt.input.hovered = Some(anchor);
            rt.input.pointer = Some(frus_core::Point::new(5.0, 5.0));
            rt.input.pointer_touch = pointer_touch;
            rt.input.touch_dwell_elapsed = dwell;
            let ui = build_ui(&tip, size, &rt, &Theme::default());
            ui.scene()
                .primitives()
                .iter()
                .any(|p| matches!(p, Primitive::Text { text, .. } if text == "HINT"))
        };

        assert!(
            shows(false, false),
            "a mouse hovering shows the tooltip at once"
        );
        assert!(
            !shows(true, false),
            "a finger down but not yet rested shows nothing: a tap must not flash a tooltip"
        );
        assert!(
            shows(true, true),
            "a finger rested past the long-press delay shows the tooltip, as a hold does"
        );
    }

    const DELAYS: TipDelays = TipDelays {
        wait: 0.5,
        show: 1.5,
        exit: 0.1,
        trigger: TooltipTriggerMode::LongPress,
    };

    fn mouse(over: bool) -> TipInput {
        TipInput {
            over,
            present: true,
            touch: false,
            held: false,
        }
    }

    fn finger(over: bool, held: bool) -> TipInput {
        TipInput {
            over,
            present: true,
            touch: true,
            held,
        }
    }

    const LIFTED: TipInput = TipInput {
        over: false,
        present: false,
        touch: true,
        held: false,
    };

    /// **A mouse waits, then shows, then lingers.** The bubble shows once the pointer has
    /// rested the wait duration, and stays the exit duration after it leaves, so a pointer
    /// slipping off the edge for a moment does not make it flicker. While either clock runs,
    /// the step asks for another frame.
    #[test]
    fn a_mouse_waits_before_the_bubble_and_it_lingers_after() {
        let mut tip = TipIntent::default();
        assert!(
            step_tip(&mut tip, mouse(true), 1.0, DELAYS),
            "the wait runs"
        );
        assert!(!tip.shown);
        assert!(step_tip(&mut tip, mouse(true), 1.3, DELAYS));
        assert!(!tip.shown, "0.3 s of a 0.5 s wait");
        assert!(!step_tip(&mut tip, mouse(true), 1.5, DELAYS));
        assert!(tip.shown, "the wait is over");

        assert!(
            step_tip(&mut tip, mouse(false), 2.0, DELAYS),
            "the exit runs"
        );
        assert!(tip.shown, "it lingers");
        assert!(!step_tip(&mut tip, mouse(false), 2.1, DELAYS));
        assert!(!tip.shown, "and goes");

        // A pointer that leaves before the wait is over brings up nothing.
        let mut passing = TipIntent::default();
        step_tip(&mut passing, mouse(true), 0.0, DELAYS);
        assert!(!step_tip(&mut passing, mouse(false), 0.2, DELAYS));
        assert!(!step_tip(&mut passing, mouse(false), 5.0, DELAYS));
        assert!(!passing.shown);
    }

    /// **A finger brings it up with a long press, and it stays after the finger lifts**
    /// for the show duration — there is nothing for a finger to rest on once it is off the
    /// glass. A tap brings up nothing in the default mode.
    #[test]
    fn a_long_press_shows_the_bubble_until_the_show_duration_after_the_lift() {
        let mut tip = TipIntent::default();
        step_tip(&mut tip, finger(true, false), 0.0, DELAYS);
        assert!(!tip.shown, "down, not yet held");
        step_tip(&mut tip, finger(true, true), 0.5, DELAYS);
        assert!(tip.shown, "held");

        assert!(
            step_tip(&mut tip, LIFTED, 1.0, DELAYS),
            "the show clock runs"
        );
        assert!(tip.shown, "it stays after the lift");
        assert!(step_tip(&mut tip, LIFTED, 2.4, DELAYS));
        assert!(tip.shown);
        assert!(!step_tip(&mut tip, LIFTED, 2.5, DELAYS));
        assert!(!tip.shown, "1.5 s after the lift it goes");

        let mut tapped = TipIntent::default();
        step_tip(&mut tapped, finger(true, false), 0.0, DELAYS);
        assert!(!step_tip(&mut tapped, LIFTED, 0.1, DELAYS));
        assert!(
            !tapped.shown,
            "a tap on a button must not flash its tooltip"
        );
    }

    /// **A touch anywhere else hides it at once**, the way the reference dismisses a
    /// tooltip on the next pointer down.
    #[test]
    fn a_touch_elsewhere_hides_the_bubble_at_once() {
        let mut tip = TipIntent::default();
        step_tip(&mut tip, finger(true, false), 0.0, DELAYS);
        step_tip(&mut tip, finger(true, true), 0.5, DELAYS);
        step_tip(&mut tip, LIFTED, 1.0, DELAYS);
        assert!(tip.shown);
        assert!(!step_tip(&mut tip, finger(false, false), 1.2, DELAYS));
        assert!(!tip.shown, "gone well before its show duration");
    }

    /// **The tap mode** brings the bubble up on a tap, for a child that does nothing else
    /// when tapped; **the manual mode** brings it up on nothing a finger does. A mouse shows
    /// it in both, as the trigger mode is about touch alone.
    #[test]
    fn the_trigger_mode_says_what_a_finger_does() {
        let tap = TipDelays {
            trigger: TooltipTriggerMode::Tap,
            ..DELAYS
        };
        let mut tip = TipIntent::default();
        step_tip(&mut tip, finger(true, false), 0.0, tap);
        assert!(!tip.shown, "not while the finger is down");
        assert!(step_tip(&mut tip, LIFTED, 0.1, tap));
        assert!(tip.shown, "the tap brought it up");
        assert!(!step_tip(&mut tip, LIFTED, 1.6, tap));
        assert!(!tip.shown, "for the show duration");

        // A finger that slid off the child before lifting — a scroll — was no tap.
        let mut slid = TipIntent::default();
        step_tip(&mut slid, finger(true, false), 0.0, tap);
        step_tip(&mut slid, finger(false, false), 0.1, tap);
        step_tip(&mut slid, LIFTED, 0.2, tap);
        assert!(!slid.shown);

        let manual = TipDelays {
            trigger: TooltipTriggerMode::Manual,
            ..DELAYS
        };
        let mut tip = TipIntent::default();
        step_tip(&mut tip, finger(true, false), 0.0, manual);
        step_tip(&mut tip, finger(true, true), 0.5, manual);
        step_tip(&mut tip, LIFTED, 0.6, manual);
        assert!(!tip.shown, "neither a hold nor a tap");
        step_tip(&mut tip, mouse(true), 1.0, manual);
        step_tip(&mut tip, mouse(true), 1.5, manual);
        assert!(tip.shown, "a mouse still shows it");
    }

    /// The timing answers to the caller, then the theme, then the reference's numbers.
    #[test]
    fn the_timing_answers_to_the_caller_then_the_theme() {
        let plain = Tooltip::<()>::new("hint").child(child());
        let timing = Widget::<()>::tooltip_timing(&plain).expect("a tooltip has a timing");
        assert_eq!(
            timing.resolve(&Theme::default()),
            TipDelays {
                wait: TOOLTIP_WAIT_DURATION,
                show: TOOLTIP_SHOW_DURATION,
                exit: TOOLTIP_EXIT_DURATION,
                trigger: TooltipTriggerMode::LongPress,
            }
        );
        assert_eq!(
            (
                TOOLTIP_WAIT_DURATION,
                TOOLTIP_SHOW_DURATION,
                TOOLTIP_EXIT_DURATION
            ),
            (0.0, 1.5, 0.1)
        );

        let mut themed = Theme::default();
        themed.widgets.tooltip.wait_duration = Some(0.4);
        themed.widgets.tooltip.trigger_mode = Some(TooltipTriggerMode::Tap);
        let told = Tooltip::<()>::new("hint")
            .child(child())
            .wait_duration(0.2)
            .show_duration(3.0)
            .exit_duration(-1.0);
        let resolved = Widget::<()>::tooltip_timing(&told)
            .unwrap()
            .resolve(&themed);
        assert_eq!(resolved.wait, 0.2, "the caller's over the theme's");
        assert_eq!(resolved.show, 3.0);
        assert_eq!(resolved.exit, 0.0, "a negative duration is none");
        assert_eq!(resolved.trigger, TooltipTriggerMode::Tap, "the theme's");
    }

    /// **Through the walk**: the runtime keeps the clock, frame to frame. A mouse on the
    /// child shows the bubble after the wait; off it, the bubble lingers the exit duration;
    /// and [`Tooltip::open`] decides alone.
    #[test]
    fn the_walk_keeps_the_tooltip_s_clock() {
        let size = Size::new(300.0, 200.0);
        let anchor = crate::WidgetId::ROOT.child(0);
        let shows = |tip: &Tooltip<()>, rt: &Runtime| {
            build_ui(tip, size, rt, &Theme::default())
                .scene()
                .primitives()
                .iter()
                .any(|p| matches!(p, Primitive::Text { text, .. } if text == "HINT"))
        };
        let tip = Tooltip::<()>::new("HINT")
            .wait_duration(0.5)
            .child(Text::new("x"));
        let mut rt = Runtime::default();
        rt.input.hovered = Some(anchor);
        rt.input.pointer = Some(frus_core::Point::new(5.0, 5.0));
        rt.time = 10.0;
        assert!(!shows(&tip, &rt), "the wait has started");
        rt.time = 10.6;
        assert!(shows(&tip, &rt), "the wait is over");
        rt.input.hovered = None;
        rt.input.pointer = Some(frus_core::Point::new(250.0, 150.0));
        rt.time = 11.0;
        assert!(shows(&tip, &rt), "it lingers off the child");
        rt.time = 11.2;
        assert!(!shows(&tip, &rt), "and goes");
        assert!(
            rt.tooltips.borrow().is_empty(),
            "a tooltip at rest is forgotten"
        );

        let pinned = Tooltip::<()>::new("HINT").open(true).child(Text::new("x"));
        assert!(shows(&pinned, &Runtime::default()), "open(true) shows it");
        let mut hovered = Runtime::default();
        hovered.input.hovered = Some(anchor);
        let shut = Tooltip::<()>::new("HINT").open(false).child(Text::new("x"));
        assert!(
            !shows(&shut, &hovered),
            "open(false) hides it under a mouse"
        );
    }

    /// A tooltip takes its child's box, and the child's **margin and padding** come out
    /// once, as without the tooltip: the margin used to be left twice (milestone 817).
    #[test]
    fn a_tooltip_leaves_its_child_s_margin_and_padding_once() {
        use frus_core::{Color, Rect};
        // Spaced by 6 around and padded by 4 inside: the red square lands at 10.
        let spaced = || {
            Container::<()>::new().margin(6.0).padding(4.0).child(
                Container::<()>::new()
                    .width(20.0)
                    .height(20.0)
                    .color(Color::rgb(1.0, 0.0, 0.0)),
            )
        };
        let rects = |first: Box<dyn Widget<()>>| {
            let column: crate::Column<()> = crate::Column::new()
                .main_axis_size(crate::MainAxisSize::Min)
                .cross_axis_alignment(frus_layout::Align::Start)
                .child(first)
                .child(
                    Container::<()>::new()
                        .width(10.0)
                        .height(10.0)
                        .color(Color::rgb(0.0, 0.0, 1.0)),
                );
            let ui = build_ui(
                &column,
                Size::new(300.0, 200.0),
                &Runtime::default(),
                &Theme::default(),
            );
            ui.scene()
                .primitives()
                .iter()
                .filter_map(|p| match p {
                    Primitive::Rect { rect, .. } => Some(*rect),
                    _ => None,
                })
                .collect::<Vec<Rect>>()
        };
        let bare = rects(Box::new(spaced()));
        let wrapped = rects(Box::new(Tooltip::<()>::new("hint").child(spaced())));
        assert_eq!(bare[0], Rect::new(10.0, 10.0, 20.0, 20.0));
        assert_eq!(wrapped, bare, "the boxes, as without the tooltip");
    }
}
