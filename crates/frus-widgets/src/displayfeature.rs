// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **A foldable's hinge, its fold and the cut-outs that split a screen** (milestone 1020,
//! #594).
//!
//! The platform reports them as [`DisplayFeature`]s, and the shell puts them on the
//! [`MediaQuery`] as [`display_features`](MediaQuery::display_features), in the window's
//! logical pixels. A feature that **obstructs** the screen splits it into sub-screens:
//! a hinge always, a fold while the device is half opened (a laptop's posture, a book's).
//!
//! What frus does with them:
//!
//! - dialogs, bottom sheets, and the other panels centred in the window open in **one**
//!   sub-screen, the top-start one, never across the hinge;
//! - menus at a point open in the sub-screen nearest that point;
//! - [`TwoPane`](crate::TwoPane) puts its two panes on the two sides of a hinge;
//! - [`DisplayFeatureSubScreen`] puts any content in one sub-screen.
//!
//! The splitting is the reference's: a feature splits a screen when it is at least as tall
//! as the screen (into a left and a right sub-screen) or at least as wide (a top and a
//! bottom one), and the sub-screen closest to an anchor point is the one used.

use std::cell::Cell;
use std::rc::Rc;

use frus_core::{Insets, Point, Rect, Scene};
use frus_layout::Style;

use crate::interaction::Status;
use crate::media::MediaQuery;
use crate::theme::Theme;
use crate::widget::Widget;

/// **What kind of feature** splits the screen — the reference's `DisplayFeatureType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum DisplayFeatureType {
    /// A feature the platform reports but does not name.
    #[default]
    Unknown,
    /// A fold in a flexible screen: no gap, so it obstructs the screen only while the device
    /// is half opened.
    Fold,
    /// A hinge between two screens: a gap that always splits them.
    Hinge,
    /// A cut-out in the screen for a camera or a sensor.
    Cutout,
}

/// **The posture** a fold or a hinge is in — the reference's `DisplayFeatureState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum DisplayFeatureState {
    /// Not reported, or not a fold or a hinge (a cut-out).
    #[default]
    Unknown,
    /// Opened flat: the two halves make one surface.
    PostureFlat,
    /// Half opened, between flat and closed: a laptop's posture, or a book's. A fold in
    /// this posture splits the screen even with no gap.
    PostureHalfOpened,
}

/// **One area of the screen a feature takes**, in the window's logical pixels.
///
/// ```
/// use frus_core::Rect;
/// use frus_widgets::{DisplayFeature, DisplayFeatureState, DisplayFeatureType};
///
/// // A hinge twenty points wide down the middle of an 800 × 600 window.
/// let hinge = DisplayFeature::new(
///     Rect::new(390.0, 0.0, 20.0, 600.0),
///     DisplayFeatureType::Hinge,
///     DisplayFeatureState::PostureFlat,
/// );
/// assert!(hinge.obstructs());
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayFeature {
    /// Where the feature is, in the window's logical pixels. A fold has no width (or no
    /// height): it is a line.
    pub bounds: Rect,
    /// What it is.
    pub kind: DisplayFeatureType,
    /// Its posture, for a fold or a hinge.
    pub state: DisplayFeatureState,
}

impl DisplayFeature {
    /// No feature: what an empty slot of a [`DisplayFeatures`] holds.
    const EMPTY: Self = Self {
        bounds: Rect::new(0.0, 0.0, 0.0, 0.0),
        kind: DisplayFeatureType::Unknown,
        state: DisplayFeatureState::Unknown,
    };

    /// A feature at `bounds`.
    pub const fn new(bounds: Rect, kind: DisplayFeatureType, state: DisplayFeatureState) -> Self {
        Self {
            bounds,
            kind,
            state,
        }
    }

    /// **Whether it obstructs the screen**: it takes an area, or it is half opened. Only
    /// such a feature splits the screen into sub-screens — a flat fold is a line nothing
    /// needs to avoid.
    pub fn obstructs(&self) -> bool {
        self.bounds.width.min(self.bounds.height) > 0.0
            || self.state == DisplayFeatureState::PostureHalfOpened
    }
}

/// The most features a [`MediaQuery`] carries. Real devices report one hinge or fold, and
/// at most a cut-out or two.
pub const MAX_DISPLAY_FEATURES: usize = 4;

/// **The features of the screen**, as [`MediaQuery::display_features`] carries them: a
/// short list kept by value, so that the description stays `Copy`. Beyond
/// [`MAX_DISPLAY_FEATURES`] a feature is dropped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayFeatures {
    items: [DisplayFeature; MAX_DISPLAY_FEATURES],
    len: u8,
}

impl Default for DisplayFeatures {
    fn default() -> Self {
        Self::NONE
    }
}

impl DisplayFeatures {
    /// No features: a screen in one piece.
    pub const NONE: Self = Self {
        items: [DisplayFeature::EMPTY; MAX_DISPLAY_FEATURES],
        len: 0,
    };

    /// The features `features` lists, up to [`MAX_DISPLAY_FEATURES`].
    pub fn new(features: impl IntoIterator<Item = DisplayFeature>) -> Self {
        let mut out = Self::NONE;
        for feature in features.into_iter().take(MAX_DISPLAY_FEATURES) {
            out.items[usize::from(out.len)] = feature;
            out.len += 1;
        }
        out
    }

    /// The features, in the order the platform gave them.
    pub fn as_slice(&self) -> &[DisplayFeature] {
        &self.items[..usize::from(self.len)]
    }

    /// The features, one by one.
    pub fn iter(&self) -> std::slice::Iter<'_, DisplayFeature> {
        self.as_slice().iter()
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        usize::from(self.len)
    }

    /// Whether the screen has none.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The same list with only the features `keep` accepts.
    pub fn filtered(&self, keep: impl Fn(&DisplayFeature) -> bool) -> Self {
        Self::new(self.iter().copied().filter(|f| keep(f)))
    }
}

impl<'a> IntoIterator for &'a DisplayFeatures {
    type Item = &'a DisplayFeature;
    type IntoIter = std::slice::Iter<'a, DisplayFeature>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// **The areas the features obstruct** (see [`DisplayFeature::obstructs`]): what a
/// sub-screen has to stay out of.
pub fn avoid_bounds(media: &MediaQuery) -> impl Iterator<Item = Rect> + '_ {
    media
        .display_features
        .iter()
        .filter(|f| f.obstructs())
        .map(|f| f.bounds)
}

/// **The sub-screens of `wanted`**, cut along every area of `avoid` that is at least as
/// tall as a sub-screen (into a left and a right one) or at least as wide (a top and a
/// bottom one). An area that does neither leaves the sub-screen whole.
///
/// ```
/// use frus_core::Rect;
/// use frus_widgets::sub_screens_in_bounds;
///
/// let screens = sub_screens_in_bounds(
///     Rect::new(0.0, 0.0, 800.0, 600.0),
///     [Rect::new(390.0, 0.0, 20.0, 600.0)],
/// );
/// assert_eq!(
///     screens,
///     vec![Rect::new(0.0, 0.0, 390.0, 600.0), Rect::new(410.0, 0.0, 390.0, 600.0)]
/// );
/// ```
pub fn sub_screens_in_bounds(wanted: Rect, avoid: impl IntoIterator<Item = Rect>) -> Vec<Rect> {
    let mut screens = vec![wanted];
    for bounds in avoid {
        let (b_right, b_bottom) = (bounds.x + bounds.width, bounds.y + bounds.height);
        let mut next = Vec::with_capacity(screens.len() + 1);
        for screen in screens {
            let (s_right, s_bottom) = (screen.x + screen.width, screen.y + screen.height);
            if screen.y >= bounds.y && s_bottom <= b_bottom {
                // The feature is at least as tall: a left and a right sub-screen.
                if screen.x < bounds.x {
                    next.push(Rect::new(
                        screen.x,
                        screen.y,
                        bounds.x - screen.x,
                        screen.height,
                    ));
                }
                if s_right > b_right {
                    next.push(Rect::new(
                        b_right,
                        screen.y,
                        s_right - b_right,
                        screen.height,
                    ));
                }
            } else if screen.x >= bounds.x && s_right <= b_right {
                // At least as wide: a top and a bottom sub-screen.
                if screen.y < bounds.y {
                    next.push(Rect::new(
                        screen.x,
                        screen.y,
                        screen.width,
                        bounds.y - screen.y,
                    ));
                }
                if s_bottom > b_bottom {
                    next.push(Rect::new(
                        screen.x,
                        b_bottom,
                        screen.width,
                        s_bottom - b_bottom,
                    ));
                }
            } else {
                next.push(screen);
            }
        }
        screens = next;
    }
    screens
}

/// How far `point` is from `rect`: zero inside it, else the distance to its nearest edge
/// or corner.
fn distance_to_rect(point: Point, rect: Rect) -> f32 {
    let dx = (rect.x - point.x)
        .max(point.x - (rect.x + rect.width))
        .max(0.0);
    let dy = (rect.y - point.y)
        .max(point.y - (rect.y + rect.height))
        .max(0.0);
    (dx * dx + dy * dy).sqrt()
}

/// **The sub-screen closest to `anchor`**: the one it is in, else the one with the nearest
/// edge; the first of two at the same distance. `wanted` itself when there are none.
pub fn closest_sub_screen(screens: &[Rect], anchor: Point, wanted: Rect) -> Rect {
    let mut best: Option<(Rect, f32)> = None;
    for &screen in screens {
        let distance = distance_to_rect(anchor, screen);
        if best.is_none_or(|(_, d)| distance < d) {
            best = Some((screen, distance));
        }
    }
    best.map_or(wanted, |(screen, _)| screen)
}

/// The sub-screen whose **centre** is nearest `point` — how the reference picks the screen
/// a menu opens in, from the centre of what opened it.
pub(crate) fn sub_screen_nearest_centre(screens: &[Rect], point: Point, wanted: Rect) -> Rect {
    let centre_distance = |r: Rect| {
        let (cx, cy) = (r.x + r.width * 0.5, r.y + r.height * 0.5);
        (cx - point.x).hypot(cy - point.y)
    };
    let mut best: Option<(Rect, f32)> = None;
    for &screen in screens {
        let distance = centre_distance(screen);
        if best.is_none_or(|(_, d)| distance < d) {
            best = Some((screen, distance));
        }
    }
    best.map_or(wanted, |(screen, _)| screen)
}

/// **The sub-screen of the window that content anchored at `anchor` goes in**, in the
/// window's logical pixels; with no anchor, the top-left one, or the top-right one in a
/// right-to-left reading direction (the reference's fallback). The whole window when no
/// feature splits it.
pub fn sub_screen(media: &MediaQuery, anchor: Option<Point>, rtl: bool) -> Rect {
    let wanted = Rect::new(0.0, 0.0, media.size.width, media.size.height);
    if !media.display_features.iter().any(DisplayFeature::obstructs) {
        return wanted;
    }
    let anchor = anchor.unwrap_or(if rtl {
        Point::new(media.size.width, 0.0)
    } else {
        Point::new(0.0, 0.0)
    });
    // An anchor off the window is brought to its nearest edge.
    let anchor = Point::new(
        anchor.x.clamp(0.0, media.size.width.max(0.0)),
        anchor.y.clamp(0.0, media.size.height.max(0.0)),
    );
    let screens = sub_screens_in_bounds(wanted, avoid_bounds(media));
    closest_sub_screen(&screens, anchor, wanted)
}

/// **Puts its child in one sub-screen**, clear of every feature that splits the screen —
/// the reference's `DisplayFeatureSubScreen`.
///
/// The sub-screen is the one closest to the [anchor point](Self::anchor_point); with none,
/// the top-left one, or the top-right one in a right-to-left reading direction. Like
/// [`SafeArea`](crate::SafeArea), it assumes nothing pads it from the window: it pads its
/// child by the distance from each window edge to the sub-screen's. The child is told the
/// window's padding on the sides it no longer touches is gone, and is told only of the
/// features inside its sub-screen ([`MediaQuery::remove_display_features`]).
///
/// On a screen in one piece it is its child, with no padding.
///
/// ```
/// use frus_widgets::{Container, DisplayFeatureSubScreen};
///
/// let content: DisplayFeatureSubScreen<()> = DisplayFeatureSubScreen::new(Container::new());
/// ```
pub struct DisplayFeatureSubScreen<Msg = crate::callback::Callback> {
    anchor: Option<Point>,
    children: Vec<Box<dyn Widget<Msg>>>,
    /// The anchor and the reading direction, shared with the scope around the child: the
    /// direction is known when this widget is laid out, just before its child is walked.
    placing: Rc<Cell<(Option<Point>, bool)>>,
}

impl<Msg: 'static> DisplayFeatureSubScreen<Msg> {
    /// Puts `child` in the top-start sub-screen.
    pub fn new(child: impl Widget<Msg> + 'static) -> Self {
        let placing = Rc::new(Cell::new((None, false)));
        let shared = placing.clone();
        let scoped = crate::MediaScope::tweak(
            move |mq: &mut MediaQuery| {
                let (anchor, rtl) = shared.get();
                let screen = sub_screen(mq, anchor, rtl);
                *mq = mq.remove_display_features(screen);
            },
            child,
        );
        Self {
            anchor: None,
            children: vec![Box::new(scoped)],
            placing,
        }
    }

    /// **The point** whose closest sub-screen is used, in the window's logical pixels: a
    /// sub-screen it lies in, else the one with the nearest edge. `(0, 0)` is the top-left
    /// corner of the window.
    pub fn anchor_point(mut self, anchor: Point) -> Self {
        self.anchor = Some(anchor);
        self.placing.set((Some(anchor), false));
        self
    }

    /// The padding that puts the child in its sub-screen, on the window's physical sides.
    fn padding(&self, rtl: bool) -> Insets {
        self.placing.set((self.anchor, rtl));
        let media = MediaQuery::of();
        let screen = sub_screen(&media, self.anchor, rtl);
        Insets::new(
            screen.y,
            (media.size.width - (screen.x + screen.width)).max(0.0),
            (media.size.height - (screen.y + screen.height)).max(0.0),
            screen.x,
        )
    }
}

impl<Msg: Clone + 'static> Widget<Msg> for DisplayFeatureSubScreen<Msg> {
    fn style_themed(&self, theme: &Theme) -> Style {
        let rtl = theme.direction == frus_core::TextDirection::Rtl;
        Style {
            padding: frus_core::InsetsGeometry::Physical(self.padding(rtl))
                .laid_out(theme.direction),
            ..Default::default()
        }
    }

    fn style(&self) -> Style {
        Style {
            padding: self.padding(false),
            ..Default::default()
        }
    }

    /// It fills the window it is placed against, as a safe area does.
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
    use frus_core::Size;

    fn hinge(x: f32, width: f32, height: f32) -> DisplayFeature {
        DisplayFeature::new(
            Rect::new(x, 0.0, width, height),
            DisplayFeatureType::Hinge,
            DisplayFeatureState::PostureFlat,
        )
    }

    fn fold(state: DisplayFeatureState) -> DisplayFeature {
        DisplayFeature::new(
            Rect::new(0.0, 300.0, 800.0, 0.0),
            DisplayFeatureType::Fold,
            state,
        )
    }

    fn window(features: &[DisplayFeature]) -> MediaQuery {
        MediaQuery::new(Size::new(800.0, 600.0))
            .with_display_features(DisplayFeatures::new(features.iter().copied()))
    }

    #[test]
    fn a_hinge_obstructs_and_a_flat_fold_does_not() {
        assert!(hinge(390.0, 20.0, 600.0).obstructs());
        assert!(!fold(DisplayFeatureState::PostureFlat).obstructs());
        assert!(fold(DisplayFeatureState::PostureHalfOpened).obstructs());
    }

    #[test]
    fn a_vertical_hinge_makes_a_left_and_a_right_screen() {
        let media = window(&[hinge(390.0, 20.0, 600.0)]);
        assert_eq!(
            sub_screen(&media, None, false),
            Rect::new(0.0, 0.0, 390.0, 600.0)
        );
        assert_eq!(
            sub_screen(&media, None, true),
            Rect::new(410.0, 0.0, 390.0, 600.0)
        );
        // An anchor on the right picks the right screen, one in the hinge the nearest.
        assert_eq!(
            sub_screen(&media, Some(Point::new(700.0, 100.0)), false).x,
            410.0
        );
        assert_eq!(
            sub_screen(&media, Some(Point::new(395.0, 100.0)), false).x,
            0.0
        );
    }

    #[test]
    fn a_half_opened_fold_makes_a_top_and_a_bottom_screen() {
        let media = window(&[fold(DisplayFeatureState::PostureHalfOpened)]);
        let screens =
            sub_screens_in_bounds(Rect::new(0.0, 0.0, 800.0, 600.0), avoid_bounds(&media));
        assert_eq!(
            screens,
            vec![
                Rect::new(0.0, 0.0, 800.0, 300.0),
                Rect::new(0.0, 300.0, 800.0, 300.0)
            ]
        );
        // A flat fold leaves the window whole.
        let flat = window(&[fold(DisplayFeatureState::PostureFlat)]);
        assert_eq!(
            sub_screen(&flat, None, false),
            Rect::new(0.0, 0.0, 800.0, 600.0)
        );
    }

    #[test]
    fn a_feature_that_crosses_neither_way_leaves_the_screen_whole() {
        // A cut-out in a corner.
        let notch = DisplayFeature::new(
            Rect::new(10.0, 0.0, 40.0, 30.0),
            DisplayFeatureType::Cutout,
            DisplayFeatureState::Unknown,
        );
        let media = window(&[notch]);
        assert_eq!(
            sub_screen(&media, None, false),
            Rect::new(0.0, 0.0, 800.0, 600.0)
        );
    }

    #[test]
    fn the_list_holds_four_and_drops_the_rest() {
        let many = DisplayFeatures::new((0..6).map(|i| hinge(i as f32, 1.0, 600.0)));
        assert_eq!(many.len(), MAX_DISPLAY_FEATURES);
        assert_eq!(many.as_slice()[3].bounds.x, 3.0);
        assert!(DisplayFeatures::NONE.is_empty());
    }

    #[test]
    fn removing_the_features_keeps_those_in_the_sub_screen_and_drops_padding() {
        let media = window(&[hinge(390.0, 20.0, 600.0)]).with_insets(
            frus_core::WindowInsets::bars(Insets::new(24.0, 16.0, 0.0, 16.0)),
        );
        let left = media.remove_display_features(Rect::new(0.0, 0.0, 390.0, 600.0));
        // The hinge touches nothing inside the left screen: it is gone.
        assert!(left.display_features.is_empty());
        // The right padding belonged to the right screen's edge.
        assert_eq!(left.padding, Insets::new(24.0, 0.0, 0.0, 16.0));
        // The whole window changes nothing.
        let whole = media.remove_display_features(Rect::new(0.0, 0.0, 800.0, 600.0));
        assert_eq!(whole, media);
    }

    #[test]
    fn the_sub_screen_widget_pads_its_child_into_the_left_screen() {
        let media = window(&[hinge(390.0, 20.0, 600.0)]);
        let _surface = media.install();
        let widget = DisplayFeatureSubScreen::<()>::new(crate::Container::new());
        assert_eq!(
            Widget::<()>::style(&widget).padding,
            Insets::new(0.0, 410.0, 0.0, 0.0)
        );
        let right = DisplayFeatureSubScreen::<()>::new(crate::Container::new())
            .anchor_point(Point::new(800.0, 0.0));
        assert_eq!(
            Widget::<()>::style(&right).padding,
            Insets::new(0.0, 0.0, 0.0, 410.0)
        );
    }
}
