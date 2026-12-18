// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`CupertinoScrollbar`]: the Apple-style scrollbar (milestone 923) round the scroll areas
//! of a subtree.

use crate::lazy::Lazy;
use crate::widget::Widget;

/// What a [`CupertinoScrollbar`] was told, until it is laid out.
struct Parts<Msg> {
    child: Box<dyn Widget<Msg>>,
    thickness: Option<f32>,
    thickness_while_dragging: Option<f32>,
    radius: Option<f32>,
    radius_while_dragging: Option<f32>,
    main_axis_margin: Option<f32>,
}

/// **Apple-style scrollbars** for the scroll areas inside its child, on any platform: a thin
/// dark thumb, 3 points thick and 3 clear of the edge and of either end, with corners of
/// 1.5, at least 36 long, black at 35 % (white at 50 % in the dark). It grows to 8 thick
/// with corners of 4 while it is held, and goes 1.2 seconds after the area stops.
///
/// ```
/// use frus_widgets::{Column, CupertinoScrollbar, SingleChildScrollView, Text};
///
/// let rows = (0..50).fold(Column::new(), |c, i| c.child(Text::new(format!("Row {i}"))));
/// let _page: CupertinoScrollbar<()> =
///     CupertinoScrollbar::new(SingleChildScrollView::new().child(rows));
/// ```
///
/// The bars show whatever the platform does — a phone included, whose scroll areas have
/// none of their own; an area that set its own `scrollbars` keeps its word. Under an iOS or
/// macOS theme every bar is already in this style, without the wrapper. Each measurement can
/// be replaced here, or for a whole application through the theme's scrollbar defaults.
pub struct CupertinoScrollbar<Msg = crate::callback::Callback> {
    inner: Lazy<Parts<Msg>, Msg>,
}

impl<Msg: Clone + 'static> CupertinoScrollbar<Msg> {
    /// Apple-style bars for the scroll areas in `child`.
    pub fn new(child: impl Widget<Msg> + 'static) -> Self {
        Self {
            inner: Lazy::new(
                Parts {
                    child: Box::new(child),
                    thickness: None,
                    thickness_while_dragging: None,
                    radius: None,
                    radius_while_dragging: None,
                    main_axis_margin: None,
                },
                build,
            ),
        }
    }

    /// The thumb's thickness at rest, replacing 3.
    pub fn thickness(mut self, thickness: f32) -> Self {
        self.inner.parts_mut().thickness = Some(thickness);
        self
    }

    /// The thumb's thickness while it is held, replacing 8.
    pub fn thickness_while_dragging(mut self, thickness: f32) -> Self {
        self.inner.parts_mut().thickness_while_dragging = Some(thickness);
        self
    }

    /// The thumb's corners at rest, replacing 1.5.
    pub fn radius(mut self, radius: f32) -> Self {
        self.inner.parts_mut().radius = Some(radius);
        self
    }

    /// The thumb's corners while it is held, replacing 4.
    pub fn radius_while_dragging(mut self, radius: f32) -> Self {
        self.inner.parts_mut().radius_while_dragging = Some(radius);
        self
    }

    /// How far the thumb stays from either end of the track, replacing 3.
    pub fn main_axis_margin(mut self, margin: f32) -> Self {
        self.inner.parts_mut().main_axis_margin = Some(margin);
        self
    }
}

crate::composite::composite_widget!(CupertinoScrollbar);

/// The child under a theme tweak asking for the style and for the bars to show.
fn build<Msg: Clone + 'static>(p: Parts<Msg>) -> Box<dyn Widget<Msg>> {
    let Parts {
        child,
        thickness,
        thickness_while_dragging,
        radius,
        radius_while_dragging,
        main_axis_margin,
    } = p;
    Box::new(crate::Themed::tweak(
        move |t| {
            let bar = &mut t.widgets.scrollbar;
            bar.cupertino = Some(true);
            bar.shown = Some(true);
            bar.thickness = thickness.or(bar.thickness);
            bar.thickness_while_dragging =
                thickness_while_dragging.or(bar.thickness_while_dragging);
            bar.radius = radius.or(bar.radius);
            bar.radius_while_dragging = radius_while_dragging.or(bar.radius_while_dragging);
            bar.main_axis_margin = main_axis_margin.or(bar.main_axis_margin);
        },
        child,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::{Runtime, ScrollbarFade};
    use crate::theme::Theme;
    use crate::{build_ui, Container, SingleChildScrollView, Ui};
    use frus_core::{Color, Primitive, Rect, Size, TargetPlatform};

    const W: f32 = 200.0;
    const H: f32 = 100.0;

    /// A tall page in a short window, its bar pinned so it is there to measure.
    fn tall() -> SingleChildScrollView<()> {
        SingleChildScrollView::new()
            .width(W)
            .height(H)
            .thumb_visibility(true)
            .child(Container::<()>::new().width(W).height(1000.0))
    }

    /// Scroll areas on a phone, which draws no bar of its own.
    fn phone() -> crate::ScrollBehaviorGuard {
        crate::ScrollConfiguration::install(
            crate::ScrollBehavior::new().with_platform(TargetPlatform::Ios),
        )
    }

    fn lay(root: impl Widget<()> + 'static, runtime: &Runtime, theme: &Theme) -> Ui<()> {
        build_ui(&root, Size::new(W, H), runtime, theme)
    }

    /// The rectangles painted in the bar's strip at the right-hand edge, with their colour
    /// and corner.
    fn thumbs(ui: &Ui<()>) -> Vec<(Rect, Color, f32)> {
        ui.scene()
            .primitives()
            .iter()
            .filter_map(|p| match p {
                Primitive::Rect {
                    rect,
                    color,
                    radius,
                    ..
                } if rect.x >= W - 20.0 => Some((*rect, *color, radius.top_left)),
                _ => None,
            })
            .collect()
    }

    /// **Round a list on a phone, an Apple bar appears**: 3 thick and 3 clear of the edge,
    /// 3 down from the top, 36 long at least, corners of 1.5, black at 35 %.
    #[test]
    fn the_wrapper_draws_a_thin_apple_bar_even_on_a_phone() {
        let _phone = phone();
        let theme = Theme::light();
        let runtime = Runtime::default();
        assert!(
            thumbs(&lay(tall(), &runtime, &theme)).is_empty(),
            "a phone has no bar of its own"
        );
        let ui = lay(CupertinoScrollbar::new(tall()), &runtime, &theme);
        let found = thumbs(&ui);
        assert_eq!(found.len(), 1, "{found:?}");
        let (thumb, color, radius) = found[0];
        assert_eq!(thumb, Rect::new(W - 3.0 - 3.0, 3.0, 3.0, 36.0));
        assert_eq!(color, Color::from_argb_u32(0x59000000));
        assert_eq!(radius, 1.5);
        // In the dark it is white at half strength.
        let dark = thumbs(&lay(
            CupertinoScrollbar::new(tall()),
            &runtime,
            &Theme::dark(),
        ));
        assert_eq!(dark[0].1, Color::from_argb_u32(0x80FFFFFF));
    }

    /// **Under a macOS theme the bar is already Apple's**, without the wrapper; under
    /// another desktop theme it is the default one.
    #[test]
    fn a_mac_theme_draws_the_apple_bar_on_its_own() {
        let runtime = Runtime::default();
        let mut mac = Theme::light();
        mac.platform = TargetPlatform::MacOs;
        let found = thumbs(&lay(tall(), &runtime, &mac));
        assert_eq!(found[0].0.width, 3.0, "{found:?}");
        let mut linux = Theme::light();
        linux.platform = TargetPlatform::Linux;
        let found = thumbs(&lay(tall(), &runtime, &linux));
        assert_eq!(found[0].0.width, 8.0, "{found:?}");
    }

    /// **Held, the thumb grows to 8 with corners of 4**, inwards from the same margin; the
    /// wrapper's own numbers replace those.
    #[test]
    fn a_held_thumb_grows() {
        let _phone = phone();
        let theme = Theme::light();
        let id = Runtime::default();
        let ui = lay(CupertinoScrollbar::new(tall()), &id, &theme);
        let area = ui.scrollbars()[0].id;
        let mut held = Runtime::default();
        held.scrollbar_dragged = Some(area);
        held.scrollbar_fade.insert(
            area,
            ScrollbarFade {
                opacity: 1.0,
                grip: 1.0,
                ..ScrollbarFade::default()
            },
        );
        let (thumb, color, radius) =
            thumbs(&lay(CupertinoScrollbar::new(tall()), &held, &theme))[0];
        assert_eq!((thumb.x, thumb.width), (W - 3.0 - 8.0, 8.0));
        assert_eq!(radius, 4.0);
        assert_eq!(
            color,
            Color::from_argb_u32(0x59000000),
            "one colour, held or not"
        );

        let custom = CupertinoScrollbar::new(tall())
            .thickness(5.0)
            .thickness_while_dragging(12.0)
            .radius_while_dragging(6.0)
            .main_axis_margin(10.0);
        let (thumb, _, radius) = thumbs(&lay(custom, &held, &theme))[0];
        assert_eq!((thumb.width, thumb.y, radius), (12.0, 10.0, 6.0));
    }

    /// **The Apple bar waits 1.2 seconds before it goes**, where the default one has gone
    /// after a second.
    #[test]
    fn the_apple_bar_lingers_longer() {
        let _phone = phone();
        // Not an Apple theme, or the plain bar would be the Apple one too (as it is on a Mac).
        let theme = Theme::light().with_platform(TargetPlatform::Android);
        let opacity_after = |root: Box<dyn Widget<()>>, seconds: f32| {
            let mut rt = Runtime::default();
            let ui = build_ui(&root, Size::new(W, H), &rt, &theme);
            let area = ui.scroll_regions()[0];
            // Seen still once, then moved: the bar answers movement.
            rt.advance_scroll(&[area], 0.016);
            rt.scroll.insert(area.id, (0.0, 40.0));
            let mut t = 0.0;
            while t < seconds {
                rt.advance_scroll(&[area], 0.016);
                t += 0.016;
            }
            (area.scrollbar_timing, rt.scrollbar_fade_of(area.id).opacity)
        };
        let (apple, lingering) = opacity_after(Box::new(CupertinoScrollbar::new(tall())), 1.0);
        assert_eq!(
            apple,
            crate::ScrollbarTiming {
                time_to_fade: 1.2,
                fade: 0.25
            }
        );
        assert_eq!(lingering, 1.0);
        let (plain, gone) = opacity_after(Box::new(tall()), 1.0);
        assert_eq!(plain, crate::ScrollbarTiming::default());
        assert_eq!(gone, 0.0);
    }
}
