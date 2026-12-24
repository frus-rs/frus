// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`ExpandIcon`]: a chevron button that **turns half a circle** when what it controls
//! opens, and back when it shuts (milestone 1000).
//!
//! The tiles and panels here draw their own chevron. This is the same control on its
//! own, for a card, a row or a section header of the application's that opens and shuts
//! something the framework does not know about. It follows the reference's
//! `ExpandIcon`: a 24-point `expand_more` in 8 points of padding, turned by 180° over
//! 200 ms on the fast-out-slow-in curve, and drawn already turned when it starts open.
//! `on_pressed` is told the state the control **was** in when it was pressed, so the
//! application flips it.

use std::cell::RefCell;
use std::rc::Rc;

use frus_core::{Color, Curve};

use crate::icons::Icons;
use crate::theme::Theme;
use crate::widget::Widget;
use crate::{AnimatedRotation, Container, Icon, InkWell, ThemeBuilder};

/// The glyph's size.
const SIZE: f32 = 24.0;
/// The room around it, which takes taps too.
const PADDING: f32 = 8.0;
/// The smallest tap target: the reference's `kMinInteractiveDimension`.
const MIN_TARGET: f32 = 48.0;
/// How long a half turn takes: the reference's theme animation duration.
const TURN: f32 = 0.2;

type PressFn<Msg> = Rc<dyn Fn(bool) -> Msg>;

struct Spec<Msg> {
    expanded: bool,
    on_pressed: Option<PressFn<Msg>>,
    size: f32,
    padding: f32,
    color: Option<Color>,
    expanded_color: Option<Color>,
    disabled_color: Option<Color>,
}

/// A chevron button that turns when what it controls opens.
///
/// ```
/// use frus_widgets::ExpandIcon;
///
/// #[derive(Clone)]
/// enum Msg {
///     Toggle(bool),
/// }
/// let open = false;
/// let _chevron: ExpandIcon<Msg> = ExpandIcon::new(open).on_pressed(|was_open| Msg::Toggle(!was_open));
/// ```
pub struct ExpandIcon<Msg = crate::callback::Callback> {
    spec: Rc<RefCell<Spec<Msg>>>,
    inner: Box<dyn Widget<Msg>>,
}

impl<Msg: Clone + 'static> ExpandIcon<Msg> {
    /// The chevron for something open when `expanded`, shut otherwise. Without
    /// [`on_pressed`](Self::on_pressed) it is disabled.
    pub fn new(expanded: bool) -> Self {
        let spec = Rc::new(RefCell::new(Spec {
            expanded,
            on_pressed: None,
            size: SIZE,
            padding: PADDING,
            color: None,
            expanded_color: None,
            disabled_color: None,
        }));
        let read = Rc::clone(&spec);
        let inner = ThemeBuilder::new(move |theme: &Theme| build(&read.borrow(), theme));
        Self {
            spec,
            inner: Box::new(inner),
        }
    }

    /// What a press sends, given whether the control **was** expanded.
    #[must_use]
    pub fn on_pressed<R: crate::callback::IntoMsg<Msg>>(
        self,
        on_pressed: impl Fn(bool) -> R + 'static,
    ) -> Self {
        self.spec.borrow_mut().on_pressed = Some(Rc::new(crate::callback::handler1(on_pressed)));
        self
    }

    /// The glyph's size, 24 by default.
    #[must_use]
    pub fn size(self, size: f32) -> Self {
        self.spec.borrow_mut().size = size.max(0.0);
        self
    }

    /// The room around the glyph on every side, which takes taps too; 8 by default.
    #[must_use]
    pub fn padding(self, padding: f32) -> Self {
        self.spec.borrow_mut().padding = padding.max(0.0);
        self
    }

    /// The glyph's colour; by default a translucent black on a light theme and a
    /// translucent white on a dark one.
    #[must_use]
    pub fn color(self, color: Color) -> Self {
        self.spec.borrow_mut().color = Some(color);
        self
    }

    /// The glyph's colour while expanded, over [`color`](Self::color).
    #[must_use]
    pub fn expanded_color(self, color: Color) -> Self {
        self.spec.borrow_mut().expanded_color = Some(color);
        self
    }

    /// The glyph's colour while disabled.
    #[must_use]
    pub fn disabled_color(self, color: Color) -> Self {
        self.spec.borrow_mut().disabled_color = Some(color);
        self
    }
}

/// The colour the glyph is drawn in: the reference's `_iconColor`, and its disabled one.
fn glyph_color<Msg>(spec: &Spec<Msg>, theme: &Theme) -> Color {
    let dark = theme.brightness() == crate::Brightness::Dark;
    if spec.on_pressed.is_none() {
        return spec.disabled_color.unwrap_or(if dark {
            Color::WHITE.fade(0.38)
        } else {
            Color::BLACK.fade(0.38)
        });
    }
    if spec.expanded {
        if let Some(color) = spec.expanded_color {
            return color;
        }
    }
    spec.color.unwrap_or(if dark {
        Color::WHITE.fade(0.60)
    } else {
        Color::BLACK.fade(0.54)
    })
}

fn build<Msg: Clone + 'static>(spec: &Spec<Msg>, theme: &Theme) -> Box<dyn Widget<Msg>> {
    // The glyph in its padding, in a tap target never under the reference's interactive
    // minimum: its `IconButton` is 48 points square however small the glyph.
    let side = (spec.size + 2.0 * spec.padding).max(MIN_TARGET);
    let fast_out_slow_in = Curve::Cubic {
        x1: 0.4,
        y1: 0.0,
        x2: 0.2,
        y2: 1.0,
    };
    let glyph = AnimatedRotation::new(
        if spec.expanded {
            std::f32::consts::PI
        } else {
            0.0
        },
        TURN,
        fast_out_slow_in,
        Icon::new(Icons::EXPAND_MORE)
            .size(spec.size)
            .color(glyph_color(spec, theme)),
    );
    let centred = Container::new()
        .width(side)
        .height(side)
        .alignment(frus_core::Alignment::CENTER)
        .child(glyph);
    let mut semantics = frus_core::SemanticsProperties::new(frus_core::Role::Button)
        .label(if spec.expanded { "Collapse" } else { "Expand" })
        .expanded(spec.expanded);
    let Some(on_pressed) = &spec.on_pressed else {
        semantics = semantics.disabled(true);
        return Box::new(
            InkWell::new()
                .radius(side / 2.0)
                .semantics(semantics)
                .child(centred),
        );
    };
    Box::new(
        InkWell::new()
            .radius(side / 2.0)
            .semantics(semantics)
            .on_click(on_pressed(spec.expanded))
            .child(centred),
    )
}

impl<Msg> ExpandIcon<Msg> {
    /// A button's box is its contents'.
    fn restyle(&self, base: frus_layout::Style) -> frus_layout::Style {
        base
    }
}

crate::transparent::forward_transparent!(ExpandIcon {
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
    use crate::{build_ui, Runtime};
    use frus_core::{Primitive, Size};

    #[derive(Clone, Debug, PartialEq)]
    enum Msg {
        Pressed(bool),
    }

    fn frame(icon: &ExpandIcon<Msg>) -> crate::Ui<Msg> {
        build_ui(
            icon,
            Size::new(200.0, 200.0),
            &Runtime::default(),
            &Theme::default(),
        )
    }

    /// **48 points square, told what it was**: a press of an open one says it was open.
    #[test]
    fn a_press_says_what_it_was() {
        let icon = ExpandIcon::new(true).on_pressed(Msg::Pressed);
        let ui = frame(&icon);
        let (id, rect, semantics) = ui
            .semantics()
            .iter()
            .find(|(_, _, props)| props.role == frus_core::Role::Button)
            .cloned()
            .expect("a button");
        assert_eq!((rect.width, rect.height), (48.0, 48.0));
        assert_eq!(ui.hit(frus_core::Point::new(24.0, 24.0)), Some(id));
        assert_eq!(semantics.label.as_deref(), Some("Collapse"));
        let button = crate::find_widget(&icon, id)
            .or_else(|| ui.built_widget(id))
            .expect("the button");
        assert_eq!(button.on_click(), Some(Msg::Pressed(true)));
    }

    /// **Turned half a circle when open**, and not at all when shut.
    #[test]
    fn open_it_is_turned_over() {
        let turned = |expanded: bool| {
            let icon = ExpandIcon::new(expanded).on_pressed(Msg::Pressed);
            frame(&icon)
                .scene()
                .primitives()
                .iter()
                .find_map(|p| match p {
                    Primitive::Layer {
                        transform: Some(t), ..
                    } => Some(*t),
                    _ => None,
                })
        };
        assert!(turned(false).is_none(), "shut, it is drawn as it is");
        let open = turned(true).expect("open, it is turned");
        let p = open.affine.apply(frus_core::Point::new(24.0, 12.0));
        assert!(
            (p.x - 24.0).abs() < 0.01 && (p.y - 36.0).abs() < 0.01,
            "half a circle about the middle: {p:?}"
        );
    }

    /// Without `on_pressed` it is disabled and drawn fainter.
    #[test]
    fn without_a_handler_it_is_disabled() {
        let theme = Theme::default();
        let spec = |on_pressed: Option<PressFn<Msg>>| Spec::<Msg> {
            expanded: false,
            on_pressed,
            size: SIZE,
            padding: PADDING,
            color: None,
            expanded_color: None,
            disabled_color: None,
        };
        let enabled = glyph_color(&spec(Some(Rc::new(Msg::Pressed))), &theme);
        let disabled = glyph_color(&spec(None), &theme);
        assert!(disabled.a < enabled.a, "{disabled:?} under {enabled:?}");
    }
}
