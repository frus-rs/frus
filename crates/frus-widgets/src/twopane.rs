// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`TwoPane`]: the responsive **master-detail** pattern. In `Expanded`, the list
//! and the detail sit **side by side**; otherwise a **single pane** is shown (the
//! list, or the detail if `show_detail` — the app decides as it navigates).
//!
//! **On a foldable** (milestone 1020), a hinge, or a fold half opened, that splits the window
//! puts the two panes on its two sides, whatever the size class: the list on the start side
//! of a hinge from top to bottom, or above a fold across the window, and the detail on the
//! other, with nothing drawn under the feature.

use frus_core::{Rect, Scene, SizeClass};
use frus_layout::{FlexDirection, Style};

use crate::flex::Flex;
use crate::interaction::Status;
use crate::theme::Theme;
use crate::widget::Widget;

/// An adaptive master-detail layout.
pub struct TwoPane<Msg = crate::callback::Callback> {
    class: SizeClass,
    ratio: f32,
    show_detail: bool,
    list: Option<Box<dyn Widget<Msg>>>,
    row: bool,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg: Clone + 'static> TwoPane<Msg> {
    /// Creates a layout for size class `class` (the list ratio defaults to 0.38).
    pub fn new(class: SizeClass) -> Self {
        Self {
            class,
            ratio: 0.38,
            show_detail: false,
            list: None,
            row: false,
            children: Vec::new(),
        }
    }

    /// Fraction of the width given to the list in side-by-side mode (`0.1..=0.9`).
    /// Set this **before** [`detail`](TwoPane::detail).
    pub fn ratio(mut self, ratio: f32) -> Self {
        self.ratio = ratio.clamp(0.1, 0.9);
        self
    }

    /// In single-pane mode, shows the **detail** rather than the list (the app sets
    /// this to `true` when it navigates to an item).
    pub fn show_detail(mut self, show: bool) -> Self {
        self.show_detail = show;
        self
    }

    /// Sets the **list** (the master pane). Call before [`detail`](TwoPane::detail).
    pub fn list(mut self, list: impl Widget<Msg> + 'static) -> Self {
        self.list = Some(Box::new(list));
        self
    }

    /// Sets the **detail** and **finalises** the layout (call this last).
    ///
    /// Where a feature splits the window ([`MediaQuery::display_features`](crate::MediaQuery)),
    /// the panes go on its two sides, sized as the window is split; see the module's notes.
    pub fn detail(mut self, detail: impl Widget<Msg> + 'static) -> Self {
        let detail: Box<dyn Widget<Msg>> = Box::new(detail);
        if let Some(split) = split_on_feature(&crate::MediaQuery::of()) {
            let list = self
                .list
                .take()
                .unwrap_or_else(|| Box::new(crate::Container::new()));
            let (before, gap, after) = split.parts;
            // In a right-to-left reading direction a row is laid out from the right: the list
            // stays on the start side, and takes the length right of the hinge.
            let (rtl_before, rtl_after) = if split.side_by_side {
                (after, before)
            } else {
                (before, after)
            };
            let mut panes: Vec<Box<dyn Widget<Msg>>> = Vec::with_capacity(3);
            panes.push(Box::new(Pane::new(before, rtl_before, list)));
            if gap > 0.0 {
                panes.push(Box::new(Pane::new(
                    gap,
                    gap,
                    Box::new(crate::Container::new()),
                )));
            }
            panes.push(Box::new(Pane::new(after, rtl_after, detail)));
            self.children = panes;
            self.row = split.side_by_side;
            return self;
        }
        if self.class == SizeClass::Expanded {
            // Side by side: proportional widths via flex_grow.
            let list = self
                .list
                .take()
                .expect("list() before detail() in side-by-side mode");
            self.children = vec![
                Box::new(Flex::column().flex(self.ratio).child(list)),
                Box::new(Flex::column().flex(1.0 - self.ratio).child(detail)),
            ];
            self.row = true;
        } else {
            // A single pane: the detail if asked for, otherwise the list.
            let single = if self.show_detail {
                detail
            } else {
                self.list
                    .take()
                    .expect("single-pane mode needs list() or show_detail")
            };
            self.children = vec![Box::new(Flex::column().flex(1.0).child(single))];
            self.row = false;
        }
        self
    }
}

/// How a feature splits the window for [`TwoPane`]: side by side or one above the other, and
/// the lengths before the feature, of it, and after it along that axis.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FeatureSplit {
    side_by_side: bool,
    parts: (f32, f32, f32),
}

/// The first feature that splits the whole window in two, if any: one as tall as the window
/// (side by side) or as wide (one above the other) that obstructs it.
fn split_on_feature(media: &crate::MediaQuery) -> Option<FeatureSplit> {
    let (w, h) = (media.size.width, media.size.height);
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    media.display_features.iter().find_map(|f| {
        if !f.obstructs() {
            return None;
        }
        let b = f.bounds;
        let (right, bottom) = (b.x + b.width, b.y + b.height);
        if b.y <= 0.0 && bottom >= h && b.x > 0.0 && right < w {
            Some(FeatureSplit {
                side_by_side: true,
                parts: (b.x, b.width, w - right),
            })
        } else if b.x <= 0.0 && right >= w && b.y > 0.0 && bottom < h {
            Some(FeatureSplit {
                side_by_side: false,
                parts: (b.y, b.height, h - bottom),
            })
        } else {
            None
        }
    })
}

/// One pane of a split on a feature: a column taking `grow` of the line, or `rtl_grow` in a
/// right-to-left reading direction, from a basis of nothing, so the panes are exactly as long
/// as the window's parts.
struct Pane<Msg> {
    grow: f32,
    rtl_grow: f32,
    children: Vec<Box<dyn Widget<Msg>>>,
}

impl<Msg> Pane<Msg> {
    fn new(grow: f32, rtl_grow: f32, child: Box<dyn Widget<Msg>>) -> Self {
        Self {
            grow,
            rtl_grow,
            children: vec![child],
        }
    }

    fn style_for(&self, grow: f32) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            flex_grow: grow,
            flex_shrink: 1.0,
            flex_basis: frus_layout::Dimension::Length(0.0),
            ..Default::default()
        }
    }
}

impl<Msg: Clone> Widget<Msg> for Pane<Msg> {
    fn style(&self) -> Style {
        self.style_for(self.grow)
    }

    fn style_themed(&self, theme: &Theme) -> Style {
        self.style_for(if theme.direction == frus_core::TextDirection::Rtl {
            self.rtl_grow
        } else {
            self.grow
        })
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }
}

impl<Msg: Clone> Widget<Msg> for TwoPane<Msg> {
    /// It asks to fill **both** axes rather than declaring `100%` on either — see
    /// [`FillAxes`](crate::widget::FillAxes). A percentage resolves against the parent's
    /// *resolved* size, which a parent that shrink-wraps has not got yet, so a shell
    /// nested in one vanished entirely (milestone 404).
    fn style(&self) -> Style {
        Style {
            flex_direction: if self.row {
                FlexDirection::Row
            } else {
                FlexDirection::Column
            },
            ..Default::default()
        }
    }

    /// A shell takes everything it is offered, on both axes.
    fn fill_axes(&self, _theme: &Theme) -> crate::widget::FillAxes {
        crate::widget::FillAxes::BOTH
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &self.children
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Container;

    #[test]
    fn expanded_shows_both_panes_side_by_side() {
        let tp = TwoPane::<()>::new(SizeClass::Expanded)
            .ratio(0.4)
            .list(Container::new())
            .detail(Container::new());
        assert_eq!(Widget::<()>::style(&tp).flex_direction, FlexDirection::Row);
        assert_eq!(Widget::<()>::children(&tp).len(), 2);
        // ListView pane = flex 0.4, detail pane = flex 0.6.
        let panes = Widget::<()>::children(&tp);
        assert_eq!(Widget::<()>::style(&*panes[0]).flex_grow, 0.4);
        assert!((Widget::<()>::style(&*panes[1]).flex_grow - 0.6).abs() < 1e-6);
    }

    #[test]
    fn compact_shows_a_single_pane() {
        let list_only = TwoPane::<()>::new(SizeClass::Compact)
            .list(Container::new())
            .detail(Container::new());
        assert_eq!(
            Widget::<()>::style(&list_only).flex_direction,
            FlexDirection::Column
        );
        assert_eq!(Widget::<()>::children(&list_only).len(), 1);

        // With show_detail, it is the detail that occupies the single pane.
        let detail_shown = TwoPane::<()>::new(SizeClass::Compact)
            .show_detail(true)
            .list(Container::new())
            .detail(Container::new());
        assert_eq!(Widget::<()>::children(&detail_shown).len(), 1);
    }

    fn hinged(bounds: frus_core::Rect, state: crate::DisplayFeatureState) -> crate::MediaQuery {
        crate::MediaQuery::new(frus_core::Size::new(800.0, 600.0)).with_display_features(
            crate::DisplayFeatures::new([crate::DisplayFeature::new(
                bounds,
                crate::DisplayFeatureType::Hinge,
                state,
            )]),
        )
    }

    #[test]
    fn a_hinge_puts_the_panes_on_its_two_sides_even_when_compact() {
        let _surface = hinged(
            frus_core::Rect::new(300.0, 0.0, 20.0, 600.0),
            crate::DisplayFeatureState::PostureFlat,
        )
        .install();
        let tp = TwoPane::<()>::new(SizeClass::Compact)
            .list(Container::new())
            .detail(Container::new());
        assert_eq!(Widget::<()>::style(&tp).flex_direction, FlexDirection::Row);
        let panes = Widget::<()>::children(&tp);
        let grows: Vec<f32> = panes
            .iter()
            .map(|p| Widget::<()>::style(&**p).flex_grow)
            .collect();
        assert_eq!(grows, vec![300.0, 20.0, 480.0]);
    }

    #[test]
    fn a_half_opened_fold_puts_the_list_above_and_the_detail_below() {
        let _surface = hinged(
            frus_core::Rect::new(0.0, 280.0, 800.0, 0.0),
            crate::DisplayFeatureState::PostureHalfOpened,
        )
        .install();
        let tp = TwoPane::<()>::new(SizeClass::Expanded)
            .list(Container::new())
            .detail(Container::new());
        assert_eq!(
            Widget::<()>::style(&tp).flex_direction,
            FlexDirection::Column
        );
        let panes = Widget::<()>::children(&tp);
        // No gap for a fold, which has no width.
        assert_eq!(panes.len(), 2);
        assert_eq!(Widget::<()>::style(&*panes[0]).flex_grow, 280.0);
        assert_eq!(Widget::<()>::style(&*panes[1]).flex_grow, 320.0);
    }

    #[test]
    fn a_flat_fold_changes_nothing() {
        let _surface = hinged(
            frus_core::Rect::new(400.0, 0.0, 0.0, 600.0),
            crate::DisplayFeatureState::PostureFlat,
        )
        .install();
        let tp = TwoPane::<()>::new(SizeClass::Compact)
            .list(Container::new())
            .detail(Container::new());
        assert_eq!(Widget::<()>::children(&tp).len(), 1);
    }
}
