// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! What a subtree can have switched off from above (milestone 1000): its tooltips
//! ([`TooltipVisibility`]) and its shared elements ([`HeroMode`]).
//!
//! Both are the reference's inherited switches. A screen with a tutorial overlay turns the
//! tooltips under it off rather than telling every `Tooltip` one by one. A tab kept alive
//! in the background turns its heroes off, so that a route transition does not fly an
//! element out of a tab nobody is looking at.
//!
//! Both are **transparent**: the child is laid out, drawn and hit exactly as it would be
//! without them. The render walk carries the switches down ([`SubtreeModes`]), and the
//! nearest wrapper wins.
//!
//! ```
//! use frus_widgets::{column, text, HeroMode, Tooltip, TooltipVisibility};
//!
//! let _quiet: TooltipVisibility = TooltipVisibility::new(
//!     false,
//!     column![Tooltip::new("Save the file").child(text("Save"))],
//! );
//! let _background_tab: HeroMode = HeroMode::new(false, text("A tab out of view"));
//! ```

use crate::widget::Widget;

/// What is switched on for a subtree, as it comes down the render walk: everything, unless
/// a [`TooltipVisibility`] or a [`HeroMode`] above says otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct SubtreeModes {
    /// Whether a tooltip may show. Off, a tooltip neither shows on hover nor on a long
    /// press, and a pinned one is not shown either.
    pub tooltips: bool,
    /// Whether a [`Hero`](crate::Hero) takes part in a route transition. Off, it stays
    /// where it is and nothing flies from or to it.
    pub heroes: bool,
}

impl Default for SubtreeModes {
    fn default() -> Self {
        Self::ALL
    }
}

impl SubtreeModes {
    /// Everything on: what the root of every walk starts from.
    pub const ALL: Self = Self {
        tooltips: true,
        heroes: true,
    };
}

/// Shows or hides **every tooltip below**, as the reference's `TooltipVisibility` does.
///
/// ```
/// use frus_widgets::{text, Tooltip, TooltipVisibility};
/// let _quiet: TooltipVisibility =
///     TooltipVisibility::new(false, Tooltip::new("Hidden here").child(text("Save")));
/// ```
pub struct TooltipVisibility<Msg = crate::callback::Callback> {
    visible: bool,
    inner: Box<dyn Widget<Msg>>,
}

impl<Msg> TooltipVisibility<Msg> {
    /// `child`, with its tooltips shown when `visible` and hidden otherwise.
    pub fn new(visible: bool, child: impl Widget<Msg> + 'static) -> Self {
        Self {
            visible,
            inner: Box::new(child),
        }
    }

    /// A switch is not a box: the child's own.
    fn restyle(&self, base: frus_layout::Style) -> frus_layout::Style {
        base
    }
}

/// Turns the **shared elements below** on or off, as the reference's `HeroMode` does: off,
/// a [`Hero`](crate::Hero) in the subtree takes no part in a route transition.
///
/// ```
/// use frus_widgets::{text, Hero, HeroMode};
/// let _still: HeroMode = HeroMode::new(false, Hero::new(7, text("Stays put")));
/// ```
pub struct HeroMode<Msg = crate::callback::Callback> {
    enabled: bool,
    inner: Box<dyn Widget<Msg>>,
}

impl<Msg> HeroMode<Msg> {
    /// `child`, its heroes taking part in transitions when `enabled`.
    pub fn new(enabled: bool, child: impl Widget<Msg> + 'static) -> Self {
        Self {
            enabled,
            inner: Box::new(child),
        }
    }

    /// A switch is not a box: the child's own.
    fn restyle(&self, base: frus_layout::Style) -> frus_layout::Style {
        base
    }
}

/// The hooks every transparent wrapper states, forwarded: a switch is nothing else.
macro_rules! forward_claimed {
    () => {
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
    };
}

crate::transparent::forward_transparent!(modes TooltipVisibility {
    forward_claimed!();

    /// The one thing it does: the tooltips below, on or off. A nearer one below wins.
    fn subtree_modes(&self, inherited: SubtreeModes) -> SubtreeModes {
        self.inner.subtree_modes(SubtreeModes {
            tooltips: self.visible,
            ..inherited
        })
    }
});

crate::transparent::forward_transparent!(modes HeroMode {
    forward_claimed!();

    /// The one thing it does: the heroes below, on or off. A nearer one below wins.
    fn subtree_modes(&self, inherited: SubtreeModes) -> SubtreeModes {
        self.inner.subtree_modes(SubtreeModes {
            heroes: self.enabled,
            ..inherited
        })
    }
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_ui, Container, Hero, Navigator, Runtime, Text, Theme, Tooltip};
    use frus_core::{Color, Primitive, Rect, Size};

    /// The tooltip test's own set-up: a mouse resting on the anchor.
    fn hint_shown(tree: &dyn Widget<()>) -> bool {
        let mut rt = Runtime::default();
        rt.input.hovered = Some(crate::WidgetId::ROOT.child(0));
        rt.input.pointer = Some(frus_core::Point::new(5.0, 5.0));
        let ui = build_ui(tree, Size::new(300.0, 200.0), &rt, &Theme::default());
        ui.scene()
            .primitives()
            .iter()
            .any(|p| matches!(p, Primitive::Text { text, .. } if text == "HINT"))
    }

    /// **Hidden below a `TooltipVisibility(false)`**, shown below a `true` one, and a nearer
    /// one wins.
    #[test]
    fn tooltips_below_are_switched_off() {
        let tip = || Tooltip::<()>::new("HINT").child(Text::new("x"));
        assert!(hint_shown(&tip()), "the set-up shows it");
        assert!(!hint_shown(&TooltipVisibility::new(false, tip())));
        assert!(hint_shown(&TooltipVisibility::new(true, tip())));
        assert!(
            hint_shown(&TooltipVisibility::new(
                false,
                TooltipVisibility::new(true, tip())
            )),
            "the nearer one wins"
        );
    }

    /// The hero test's transition, the entering hero wrapped in a `HeroMode`.
    fn reds(enabled: bool) -> Vec<Rect> {
        const RED: Color = Color::rgb(1.0, 0.0, 0.0);
        let leaving = Container::<()>::new()
            .width(400.0)
            .height(300.0)
            .child(Hero::new(
                7,
                Container::new().width(40.0).height(40.0).color(RED),
            ));
        let entering = Container::<()>::new()
            .width(400.0)
            .height(300.0)
            .child(HeroMode::new(
                enabled,
                Hero::new(7, Container::new().width(200.0).height(200.0).color(RED)),
            ));
        let navigator = Navigator::new("entering", entering)
            .size(400.0, 300.0)
            .from("leaving", leaving, 0.5, true);
        let ui = build_ui(
            &navigator,
            Size::new(400.0, 300.0),
            &Runtime::default(),
            &Theme::dark().with_platform(frus_core::TargetPlatform::Linux),
        );
        fn red(primitives: &[Primitive], out: &mut Vec<Rect>) {
            for p in primitives {
                match p {
                    Primitive::Rect { rect, color, .. } if color.r > 0.5 && color.g < 0.5 => {
                        out.push(*rect)
                    }
                    Primitive::Layer { primitives, .. } => red(primitives, out),
                    _ => {}
                }
            }
        }
        let mut found = Vec::new();
        red(ui.scene().primitives(), &mut found);
        found
    }

    /// **Off, a hero does not fly**: both screens keep their own box, as for two heroes
    /// that do not match.
    #[test]
    fn heroes_below_are_switched_off() {
        assert_eq!(reds(true).len(), 1, "on, one box flies");
        assert_eq!(reds(false).len(), 2, "off, each screen keeps its own");
    }
}
