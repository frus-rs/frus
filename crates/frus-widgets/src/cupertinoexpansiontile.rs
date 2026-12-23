// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoExpansionTile`]: the Apple-style row that opens to show more (milestone 996),
//! the reference's `CupertinoExpansionTile` (`cupertino/expansion_tile.dart`).
//!
//! A [`CupertinoListTile`](crate::CupertinoListTile) with a blue chevron at its end that
//! turns a quarter, from pointing along the row to pointing down, as the body opens under
//! it. The row does not darken while pressed: the turning chevron is the feedback.

use std::cell::{OnceCell, RefCell};

use frus_core::animation::Curve;
use frus_core::{Alignment, Color, Rect, Scene};
use frus_layout::{Align, FlexDirection, Style};

use crate::cupertinocolors::CupertinoColors;
use crate::cupertinolistsection::body;
use crate::interaction::Status;
use crate::theme::Theme;
use crate::widget::Widget;

/// How long the body takes to open or close, and the easing of both
/// (`expansion_tile.dart:23-29`).
const DURATION: f32 = 0.25;
fn curve() -> Curve {
    Curve::ease_in_out()
}
/// The chevron's size, in a square as wide as the body text is tall (`:35`, `:147-148`).
/// The reference draws a 15-point glyph from its own icon font, which fills more of its
/// square than the bundled chevron fills of its own: the bundled one is drawn at 20 so its
/// stroke is about as tall, ten points.
const CHEVRON: f32 = 20.0;

/// How a [`CupertinoExpansionTile`]'s body comes and goes (the reference's
/// `ExpansionTileTransitionMode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExpansionTileTransitionMode {
    /// The body fades in at its full height as the room for it opens, and fades out as the
    /// room closes. The reference's default.
    #[default]
    Fade,
    /// The body stays opaque and is uncovered as the room for it opens: it seems to slide
    /// out from under the header, and back under it as it closes.
    Scroll,
}

/// **A row that opens to show more, in the Apple style**: a title, a blue chevron at the end
/// of the row that turns down as the row opens, and a body under it.
///
/// **Controlled**, like [`ExpansionTile`](crate::ExpansionTile): it is told whether it is
/// open and sends a message asking to change, so the application decides, and can make a
/// column of them an accordion.
///
/// ```
/// # use frus_widgets::{CupertinoExpansionTile, Text};
/// # #[derive(Clone)] enum Msg { Toggle }
/// CupertinoExpansionTile::new(Text::new("Wi-Fi"), true, Msg::Toggle)
///     .child(Text::new("Home network"));
/// ```
pub struct CupertinoExpansionTile<Msg = crate::callback::Callback> {
    title: RefCell<Option<Box<dyn Widget<Msg>>>>,
    open: bool,
    on_toggle: Msg,
    child: RefCell<Option<Box<dyn Widget<Msg>>>>,
    mode: ExpansionTileTransitionMode,
    /// `[header, body]`, assembled on the first walk under the theme the tile sits in.
    built: OnceCell<Vec<Box<dyn Widget<Msg>>>>,
}

impl<Msg: Clone + 'static> CupertinoExpansionTile<Msg> {
    /// A row showing `title`, whether it is open, and the message a tap on it sends.
    pub fn new(title: impl Widget<Msg> + 'static, open: bool, on_toggle: Msg) -> Self {
        Self {
            title: RefCell::new(Some(Box::new(title))),
            open,
            on_toggle,
            child: RefCell::new(None),
            mode: ExpansionTileTransitionMode::default(),
            built: OnceCell::new(),
        }
    }

    /// What the row shows when it is open, often a
    /// [`CupertinoListSection`](crate::CupertinoListSection).
    #[must_use]
    pub fn child(self, child: impl Widget<Msg> + 'static) -> Self {
        *self.child.borrow_mut() = Some(Box::new(child));
        self
    }

    /// How the body comes and goes; [`ExpansionTileTransitionMode::Fade`] by default.
    #[must_use]
    pub fn transition_mode(mut self, mode: ExpansionTileTransitionMode) -> Self {
        self.mode = mode;
        self
    }

    fn assemble(&self, theme: &Theme) -> Vec<Box<dyn Widget<Msg>>> {
        let side = body(theme)
            .size
            .unwrap_or(frus_core::DEFAULT_TEXT_SIZE)
            .max(CHEVRON);
        let chevron = crate::Icon::new(crate::Icons::CHEVRON_RIGHT)
            .size(CHEVRON)
            .color(CupertinoColors::ACTIVE_BLUE.resolve(theme));
        let chevron = crate::Container::new()
            .width(side)
            .height(side)
            .alignment(Alignment::CENTER)
            .child(chevron);
        // A quarter turn, clockwise: along the row when shut, down when open
        // (`expansion_tile.dart:113`, `:143-158`).
        let turn = if self.open {
            std::f32::consts::FRAC_PI_2
        } else {
            0.0
        };
        let chevron = crate::AnimatedRotation::new(turn, DURATION, curve(), chevron);
        let title = self.title.borrow_mut().take().expect("assembled once");
        let header = crate::CupertinoListTile::new(crate::ConstrainedBox::new_boxed(title))
            .trailing(chevron)
            .on_tap(self.on_toggle.clone())
            .background_color_activated(Color::TRANSPARENT);
        let mut out: Vec<Box<dyn Widget<Msg>>> = vec![Box::new(header)];
        if let Some(child) = self.child.borrow_mut().take() {
            out.push(Box::new(self.body(child)));
        }
        out
    }

    /// The body, between nothing and itself. The room for it opens and closes over the
    /// same quarter second as the chevron turns, and what of the body runs past the room
    /// is cut.
    fn body(&self, child: Box<dyn Widget<Msg>>) -> crate::AnimatedCrossFade<Msg> {
        let nothing = crate::SizedBox::new(crate::Flex::<Msg>::row()).height(0.0);
        let child = crate::ConstrainedBox::new_boxed(child);
        let fade =
            crate::AnimatedCrossFade::new(nothing, child, !self.open, DURATION).size_curve(curve());
        match self.mode {
            ExpansionTileTransitionMode::Fade => fade
                .first_curve(curve())
                .second_curve(curve())
                .alignment(Alignment::TOP_CENTER),
            // Opaque the whole way: shown at once when it opens, and kept until the room
            // has closed over it when it shuts. The reference centres the body in the
            // room as the room grows, so its middle comes out first.
            ExpansionTileTransitionMode::Scroll => fade
                .second_curve(opaque_body(self.open))
                .alignment(Alignment::CENTER),
        }
    }
}

/// The body's fade in [`ExpansionTileTransitionMode::Scroll`]: a step at the start when it
/// is coming in, and at the end when it is going out, so it is opaque while it moves.
fn opaque_body(open: bool) -> Curve {
    let (begin, end) = if open { (0.0, 1e-3) } else { (1.0 - 1e-3, 1.0) };
    Curve::Interval {
        begin,
        end,
        inner: Box::new(Curve::Linear),
    }
}

impl<Msg: Clone + 'static> Widget<Msg> for CupertinoExpansionTile<Msg> {
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            align: Align::Stretch,
            ..Default::default()
        }
    }

    fn build_themed(&self, theme: &Theme) {
        self.built.get_or_init(|| self.assemble(theme));
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        self.built.get().map(|v| &v[..]).unwrap_or(&[])
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    fn debug_name(&self) -> &'static str {
        "CupertinoExpansionTile"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Text;

    fn assembled(tile: &CupertinoExpansionTile<()>) -> usize {
        Widget::build_themed(tile, &Theme::default());
        Widget::children(tile).len()
    }

    #[test]
    fn the_body_is_kept_under_the_header_open_or_shut() {
        // Shut, the body is still there, faded out in a room of no height, so that it can
        // be seen on its way out when the tile closes.
        let shut = CupertinoExpansionTile::new(Text::new("Wi-Fi"), false, ()).child(Text::new("x"));
        assert_eq!(assembled(&shut), 2);
        let open = CupertinoExpansionTile::new(Text::new("Wi-Fi"), true, ()).child(Text::new("x"));
        assert_eq!(assembled(&open), 2);
        let bare = CupertinoExpansionTile::new(Text::new("Wi-Fi"), true, ());
        assert_eq!(assembled(&bare), 1, "no body, only the header");
    }

    #[test]
    fn a_scrolling_body_is_opaque_while_it_moves() {
        // Coming in, the fade is done at once; going out, it waits for the room to close.
        let coming = opaque_body(true);
        let going = opaque_body(false);
        for t in [0.01, 0.25, 0.5, 0.75, 0.99] {
            assert_eq!(coming.transform(t), 1.0, "in at {t}");
            assert_eq!(going.transform(t), 0.0, "still shown at {t}");
        }
        assert_eq!(going.transform(1.0), 1.0);
    }
}
