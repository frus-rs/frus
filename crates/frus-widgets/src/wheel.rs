// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`ListWheel`]: the scrolling cylinder of values you spin to pick one.
//!
//! The selected row is in the middle and the rest curve away above and below, packing
//! together and shrinking as they go. It is the control behind every date, time and
//! duration picker that is **not** a calendar — and the one an application reaches for
//! when it needs a picker of its own: a quantity, a font size, a unit.
//!
//! ## What a cylinder is, and what this one is
//!
//! A true cylinder needs a rotation about a **horizontal** axis and a perspective divide.
//! The paint here transforms a subtree by an [`frus_core::Affine`], and an affine maps
//! parallel lines to parallel lines — so it cannot produce the trapezoid a tipped row
//! actually is, its near edge wider than its far one. **A real cylinder is not
//! expressible**, and saying it is would be the sort of claim that is found out on a
//! screen rather than in a test.
//!
//! What is expressible is every part of a cylinder that a reader notices:
//!
//! - rows **pack together** towards the ends, their centres at `r·sin θ` rather than at
//!   the flat distance the strip would put them;
//! - rows **squash** vertically by `cos θ`, which is foreshortening exactly;
//! - rows **narrow** slightly as they recede, which is the perspective the affine can
//!   still express — a scale, being uniform across the row, rather than a taper;
//! - rows **fade** with the same `cos θ`, which is where the missing taper's share of the
//!   illusion goes.
//!
//! What is left out is the taper itself, and at the angles a wheel is read at it is the
//! one part nobody looks for. Anything past a **quarter turn** has gone over the horizon
//! and is not drawn at all.
//!
//! ## What it is made of
//!
//! Nothing new: the spin, the fling and the settling-on-a-row are the paged scrollable's
//! ([`crate::PageView`]), with each row a page of its own height. So a wheel inherits the
//! release that springs to the nearest row rather than stopping between two, the
//! virtualised window — a wheel of three thousand minutes costs what a wheel of ten does
//! — and the requested-row-on-the-first-frame rule. What a wheel adds is the geometry
//! below and a way of saying, to a reader who cannot see it, which value is chosen.

use std::f32::consts::FRAC_PI_2;

use frus_core::{Rect, Scene};
use frus_layout::{Dimension, Style};

use crate::interaction::Status;
use crate::pageview::PagedView;
use crate::physics::ScrollPhysics;
use crate::scroll::Axis;
use crate::theme::Theme;
use crate::widget::Widget;

/// The shape of the cylinder rows are laid on.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct WheelGeometry {
    /// The cylinder's diameter as a multiple of the viewport's height. **Larger is
    /// flatter**: at a diameter of twice the viewport only the middle thirty degrees of
    /// the cylinder are ever in front of it, and thirty degrees of a turn is a slope
    /// rather than a wheel.
    pub diameter_ratio: f32,
    /// How much a row narrows per pixel it has receded. `0.0` leaves every row the full
    /// width, which reads as a fold rather than a turn.
    pub perspective: f32,
    /// How tightly the rows are packed round the cylinder (milestone 916). `1.0` turns a row
    /// at the viewport's edge to where the cylinder meets that edge; `2.0` turns it half as
    /// far, so twice as many rows are in front. A picker styled for iOS packs them `1.45`.
    pub squeeze: f32,
    /// The opacity of what lies outside the middle row's band (milestone 916): the rows
    /// above and below, and the part of a row crossing the band's edge that is past it.
    /// `1.0` dims nothing.
    pub off_centre_opacity: f32,
    /// Where the cylinder's axis is across the wheel, as a fraction of its width from the
    /// middle (milestone 917): `0.0` in the middle; `-0.3` a little to the left, so the rows
    /// recede towards it, as the columns of a date picker lean to its centre.
    pub off_axis_fraction: f32,
    /// How much larger the middle row's band draws what is in it (milestone 917): `1.0`, the
    /// default, not at all. The band is the row's extent times this tall.
    pub magnification: f32,
}

impl Default for WheelGeometry {
    /// A diameter only a little larger than the wheel is tall, which puts the ends of
    /// the visible strip most of the way round to the horizon and is what makes a picker
    /// look like a picker rather than like a list with the ends dimmed.
    ///
    /// These are the reference's own numbers for its picker, and its comment on them is
    /// that they were **eyeballed against a real one**. That is worth repeating rather
    /// than rederiving: the geometry here is deliberately not a cylinder (see the module
    /// documentation), so a figure argued from first principles would be arguing about
    /// the wrong shape.
    fn default() -> Self {
        Self {
            diameter_ratio: 1.07,
            perspective: 0.003,
            squeeze: 1.0,
            off_centre_opacity: 1.0,
            off_axis_fraction: 0.0,
            magnification: 1.0,
        }
    }
}

/// Where one row has ended up on the cylinder, and what it looks like there.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RowOnWheel {
    /// How far round the cylinder the row has turned, in radians, signed.
    pub angle: f32,
    /// Where the row's **centre** sits, in pixels from the viewport's centre — always
    /// nearer to it than the flat strip would have put it.
    pub offset: f32,
    /// Horizontal scale: the row receding.
    pub scale_x: f32,
    /// Vertical scale: the row foreshortened, which is `cos θ`.
    pub scale_y: f32,
    /// What is left of the row's opacity.
    pub opacity: f32,
}

impl WheelGeometry {
    /// The cylinder's radius in a viewport `extent` pixels along.
    pub fn radius(&self, extent: f32) -> f32 {
        (extent * self.diameter_ratio / 2.0).max(1.0)
    }

    /// How far round the cylinder a row at the viewport's edge has turned: as far as puts
    /// it where the cylinder's outline meets that edge, or a quarter turn for a cylinder
    /// narrower than the viewport.
    fn edge_angle(&self) -> f32 {
        if self.diameter_ratio < 1.0 {
            FRAC_PI_2
        } else {
            (1.0 / self.diameter_ratio).asin()
        }
    }

    /// The flat distance from the middle at which a row has turned a quarter and gone over
    /// the horizon: the strip a wheel has to lay out either side of its middle.
    pub fn horizon(&self, extent: f32) -> f32 {
        extent.max(1.0) * self.squeeze.max(0.01) * FRAC_PI_2 / (2.0 * self.edge_angle())
    }

    /// Where a row goes, given the viewport's extent and where the row's centre would
    /// sit on an **unrolled** strip, measured from the viewport's centre.
    ///
    /// `None` once the row has turned past a quarter — it has gone over the horizon, and
    /// a row drawn there would be a line of text lying edge-on.
    pub fn row(&self, extent: f32, flat: f32) -> Option<RowOnWheel> {
        let radius = self.radius(extent);
        // The reference's turn: a row at the viewport's edge turns to where the cylinder
        // meets that edge, so the drawn wheel fills its viewport exactly, and a squeeze
        // turns every row less, packing more of them in front.
        let angle = flat / extent.max(1.0) * 2.0 * self.edge_angle() / self.squeeze.max(0.01);
        if angle.abs() >= FRAC_PI_2 {
            return None;
        }
        let cos = angle.cos();
        // How far the row has receded from the plane of the viewport.
        let z = radius * (1.0 - cos);
        Some(RowOnWheel {
            angle,
            offset: radius * angle.sin(),
            scale_x: 1.0 / (1.0 + self.perspective * z),
            scale_y: cos,
            // A wheel dimmed outside its band the reference's way is dimmed by that alone,
            // as the reference's picker is; the fade stands in for it otherwise.
            opacity: if self.off_centre_opacity < 1.0 {
                1.0
            } else {
                cos
            },
        })
    }
}

/// A scrolling cylinder of rows, resting on one of them. See the module documentation.
///
/// ```
/// use frus_widgets::{text, ListWheel};
///
/// let _minutes: ListWheel<usize> = ListWheel::new(60, 34.0, |i| text(format!("{i:02}")))
///     .height(180.0)
///     .selected(15)
///     .on_selected(|i| i)
///     .label(|i| format!("{i} minutes"));
/// ```
pub struct ListWheel<Msg = crate::callback::Callback> {
    count: usize,
    extent: f32,
    geometry: WheelGeometry,
    selected: usize,
    build: Box<dyn Fn(usize) -> Box<dyn Widget<Msg>>>,
    on_selected: Option<Box<dyn Fn(usize) -> Option<Msg>>>,
    label: Option<Box<dyn Fn(usize) -> String>>,
    physics: Option<ScrollPhysics>,
    width: Dimension,
    height: Dimension,
    /// Whether the width and the height were given; an axis that was not takes the room on
    /// offer, as the reference's does (milestone 590).
    sized: (bool, bool),
    flex: f32,
    /// Where the chosen row is kept for restoration; see [`ListWheel::restoration_id`].
    restoration: Option<Vec<String>>,
    /// The rows go round: after the last comes the first again (milestone 810).
    looping: bool,
    /// A haptic tick as each row passes the middle (milestone 810).
    ticks: bool,
    /// The rows it may come to rest on, `first..=last` (milestone 917).
    rest: Option<(usize, usize)>,
    /// The page on show when the wheel was built, for a looping wheel to rest on the nearest
    /// copy of its row rather than travel to another.
    shown: std::cell::Cell<Option<usize>>,
}

/// How many rows a looping wheel lays out in all: enough turns either way that nobody
/// reaches an end, and few enough that an offset in pixels stays exact in an `f32`.
const LOOP_ROWS: usize = 10_000;

impl<Msg> ListWheel<Msg> {
    /// A wheel of `count` rows, each `extent` pixels tall, built on demand.
    pub fn new<W: Widget<Msg> + 'static>(
        count: usize,
        extent: f32,
        build: impl Fn(usize) -> W + 'static,
    ) -> Self {
        Self {
            count,
            extent: extent.max(1.0),
            geometry: WheelGeometry::default(),
            selected: 0,
            // A looping wheel's rows are copies: the row at any place is its place round the
            // count. For a wheel that does not loop the place is the row.
            build: Box::new(move |index| {
                Box::new(build(index % count.max(1))) as Box<dyn Widget<Msg>>
            }),
            on_selected: None,
            label: None,
            physics: None,
            width: Dimension::Auto,
            height: Dimension::Length(180.0),
            sized: (false, false),
            flex: 0.0,
            restoration: None,
            looping: false,
            ticks: false,
            rest: None,
            shown: std::cell::Cell::new(None),
        }
    }

    /// **The rows go round** (milestone 810): spun past the last, the wheel comes to the first
    /// again, the way the minutes of a clock do. [`selected`](ListWheel::selected),
    /// [`on_selected`](ListWheel::on_selected) and [`label`](ListWheel::label) still speak of
    /// the rows `0..count`; which copy of a row is on show is the wheel's business.
    pub fn looping(mut self, looping: bool) -> Self {
        self.looping = looping && self.count > 1;
        self
    }

    /// A **haptic tick** as each row passes the middle (milestone 810), where the platform
    /// has haptics and the theme's [`enable_feedback`](crate::Theme::enable_feedback) is on.
    /// Off by default; a [`WheelPicker`](crate::WheelPicker) turns it on.
    pub fn haptic_ticks(mut self, ticks: bool) -> Self {
        self.ticks = ticks;
        self
    }

    /// How many places the wheel lays out: the rows, or for a looping wheel, many turns of
    /// them.
    fn places(&self) -> usize {
        if self.looping {
            let turns = (LOOP_ROWS / self.count.max(1)).max(3);
            turns * self.count
        } else {
            self.count
        }
    }

    /// The place the wheel asks to rest on: the chosen row, and for a looping wheel the copy
    /// of it nearest to what is on show — so a value the application echoes back is where
    /// the wheel already is, and a value it changes is reached the short way round.
    fn requested_place(&self) -> usize {
        let chosen = self.chosen();
        if !self.looping {
            return chosen;
        }
        let count = self.count;
        let places = self.places();
        let Some(shown) = self.shown.get().filter(|&p| p < places) else {
            // The middle turn: as far from either end as the wheel goes.
            return (places / count / 2) * count + chosen;
        };
        let base = shown - shown % count;
        [
            base + chosen,
            (base + chosen).wrapping_sub(count),
            base + chosen + count,
        ]
        .into_iter()
        .filter(|&p| p < places)
        .min_by_key(|&p| p.abs_diff(shown))
        .unwrap_or(chosen)
    }

    /// The row the application says is chosen. Applied on the first frame and on every
    /// change, the way [`crate::PageView::page`] is — so a wheel opens on the value it
    /// holds rather than on the first one and then jumping.
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index;
        self
    }

    /// What to send when the wheel comes to rest on a different row.
    pub fn on_selected<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        message: impl Fn(usize) -> R + 'static,
    ) -> Self {
        let message = crate::callback::handler1(message);
        self.on_selected = Some(Box::new(move |i| Some(message(i))));
        self
    }

    /// **Restores the row** the wheel rests on after the system ended the process
    /// (milestone 756): when the application has restoration on, the row is kept under
    /// `id`, and a process started again opens the wheel on it rather than on
    /// [`selected`](ListWheel::selected) — and reports it through
    /// [`on_selected`](ListWheel::on_selected) on its first frame, so the application
    /// holds the same answer the wheel shows. `id` names the wheel within its restoration
    /// scope — the page, or a [`restoration_scope`](crate::restoration_scope).
    pub fn restoration_id(mut self, id: &str) -> Self {
        self.restoration = Some(crate::restoration::path_here(id));
        self
    }

    /// **What each row is called**, for a reader who cannot see it.
    ///
    /// Not optional in spirit: a wheel with no words is a control that announces its
    /// position as a number out of a count and its value as nothing at all. The index is
    /// what the caller has; only the caller knows it means half past three.
    pub fn label(mut self, label: impl Fn(usize) -> String + 'static) -> Self {
        self.label = Some(Box::new(label));
        self
    }

    /// How curved the cylinder is: the diameter as a multiple of the wheel's own height.
    pub fn diameter_ratio(mut self, ratio: f32) -> Self {
        self.geometry.diameter_ratio = ratio.max(0.1);
        self
    }

    /// How much a receding row narrows. `0.0` for none.
    pub fn perspective(mut self, perspective: f32) -> Self {
        self.geometry.perspective = perspective.max(0.0);
        self
    }

    /// How tightly the rows are packed round the cylinder (milestone 916): `2.0` shows twice
    /// as many in front as `1.0`, the default. See [`WheelGeometry::squeeze`].
    pub fn squeeze(mut self, squeeze: f32) -> Self {
        self.geometry.squeeze = squeeze.max(0.01);
        self
    }

    /// The opacity of everything outside the middle row's band (milestone 916). `1.0`, the
    /// default, dims nothing. See [`WheelGeometry::off_centre_opacity`].
    pub fn off_centre_opacity(mut self, opacity: f32) -> Self {
        self.geometry.off_centre_opacity = opacity.clamp(0.0, 1.0);
        self
    }

    /// What to send when the wheel comes to a different row, if anything (milestone 917): a
    /// date picker says nothing as its day wheel passes the 30th of February.
    pub(crate) fn on_selected_if(
        mut self,
        message: impl Fn(usize) -> Option<Msg> + 'static,
    ) -> Self {
        self.on_selected = Some(Box::new(message));
        self
    }

    /// **Comes to rest only on the rows `first..=last`** (milestone 917): a release that would
    /// settle past them settles on the nearer of the two, in the same turn of a looping wheel.
    /// The rows outside can still be turned past, and are still reported as they reach the
    /// middle; only the resting place is kept within them.
    pub fn rest_rows(mut self, first: usize, last: usize) -> Self {
        self.rest = Some((first.min(last), first.max(last)));
        self
    }

    /// Moves the cylinder's axis across the wheel by a fraction of its width (milestone 917).
    /// See [`WheelGeometry::off_axis_fraction`].
    pub fn off_axis_fraction(mut self, fraction: f32) -> Self {
        self.geometry.off_axis_fraction = fraction;
        self
    }

    /// Draws the middle row's band larger by `magnification` (milestone 917). See
    /// [`WheelGeometry::magnification`].
    pub fn magnification(mut self, magnification: f32) -> Self {
        self.geometry.magnification = magnification.max(0.1);
        self
    }

    /// The scroll physics of the spin — its scroll behaviour's by default
    /// ([`ScrollBehavior`](crate::ScrollBehavior)).
    pub fn physics(mut self, physics: ScrollPhysics) -> Self {
        self.physics = Some(physics);
        self
    }

    /// A fixed width.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Dimension::Length(width);
        self.sized.0 = true;
        self
    }

    /// A fixed height. A wheel needs one: it is a window onto a cylinder, and a window
    /// that hugged its content would be the whole strip.
    pub fn height(mut self, height: f32) -> Self {
        self.height = Dimension::Length(height);
        self.sized.1 = true;
        self
    }

    /// Grows to fill the space its parent has left along the main axis.
    pub fn flex(mut self, grow: f32) -> Self {
        self.flex = grow;
        self
    }

    /// The row a reader is on, clamped to what there is.
    fn chosen(&self) -> usize {
        self.selected.min(self.count.saturating_sub(1))
    }
}

impl<Msg: Clone + 'static> Widget<Msg> for ListWheel<Msg> {
    /// Registers the chosen row under its restoration id, if it has one (milestone 756).
    fn build_in(
        &self,
        id: crate::interaction::WidgetId,
        runtime: &crate::runtime::Runtime,
        theme: &Theme,
    ) {
        self.shown.set(runtime.page_shown.get(&id).copied());
        if let Some(path) = &self.restoration {
            runtime
                .restoration
                .register_page(path.clone(), id, self.requested_place());
        }
        self.build_themed(theme)
    }

    fn style(&self) -> Style {
        Style {
            width: self.width,
            height: self.height,
            flex_grow: self.flex,
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {
        // The rows are the picture, and the walk draws them.
    }

    fn on_click(&self) -> Option<Msg> {
        None
    }

    /// **All the room on offer** on an axis nobody sized, as the reference's takes
    /// (milestone 590) — unless it was told to grow, which says the same thing already.
    fn fill_axes(&self, _theme: &Theme) -> crate::widget::FillAxes {
        if self.flex > 0.0 {
            return crate::widget::FillAxes::NONE;
        }
        crate::widget::FillAxes {
            horizontal: !self.sized.0,
            vertical: !self.sized.1,
        }
    }

    /// The default size is only a default: the room replaces it wherever the layout can
    /// give the room, and it stands where the reference would have nothing to give.
    fn soft_extent(&self) -> crate::widget::FillAxes {
        crate::widget::FillAxes {
            horizontal: false,
            vertical: !self.sized.1,
        }
    }

    fn page_view(&self) -> Option<PagedView<'_, Msg>> {
        Some(PagedView {
            count: self.places(),
            axis: Axis::Vertical,
            viewport_fraction: 1.0,
            extent: Some(self.extent),
            requested: self.requested_place(),
            // The first row rests **centred**, not against the top edge: the middle of a
            // wheel is where the answer is, so that is where row nought has to be able to
            // get to. This is also what makes the last row reachable at all.
            pad_ends: true,
            snapping: true,
            // A wheel coasts: a flick spins it through many rows before it settles on one
            // (milestone 814).
            coasting: true,
            wheel: Some(self.geometry),
            rest: self.rest.map(|(first, last)| crate::pageview::RestRows {
                first,
                last,
                period: self.count.max(1),
            }),
            build: &*self.build,
        })
    }

    fn on_page_changed(&self, index: usize) -> Option<Msg> {
        self.on_selected
            .as_ref()
            .and_then(|f| f(index % self.count.max(1)))
    }

    fn page_tick(&self) -> bool {
        self.ticks
    }

    fn scroll_physics(&self) -> Option<ScrollPhysics> {
        self.physics
    }

    /// **The wheel is the control, and this is how a reader hears it change.**
    ///
    /// Not a list to walk row by row: a wheel is a one-dimensional selector, so it says
    /// so — the role a platform's own picker reports, the chosen value in the caller's
    /// words, and the position in the set as the range. A reader gets "half past three,
    /// 15 of 60", and gets it again, by itself, every time the wheel settles somewhere
    /// else. Rows carry their own annotations underneath; this is the one that speaks
    /// for the whole.
    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        let chosen = self.chosen();
        let mut props = frus_core::SemanticsProperties::new(frus_core::Role::Slider).range(
            0.0,
            chosen as f32,
            self.count.saturating_sub(1) as f32,
        );
        props.value = Some(match self.label.as_ref() {
            Some(label) => label(chosen),
            // Without words there is still a position, and a position is better than
            // silence — but it is not an answer to "what is this set to".
            None => format!("{} of {}", chosen + 1, self.count),
        });
        Some(props)
    }

    fn debug_name(&self) -> &'static str {
        "ListWheel"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_ui, Container, Runtime};
    use frus_core::{Color, Primitive, Size};
    use std::cell::Cell;
    use std::rc::Rc;

    const EXTENT: f32 = 34.0;
    const VIEWPORT: f32 = 200.0;

    fn wheel(count: usize, selected: usize, built: Rc<Cell<usize>>) -> ListWheel<()> {
        ListWheel::new(count, EXTENT, move |index| {
            built.set(built.get() + 1);
            Container::new()
                .width(160.0)
                .height(EXTENT)
                .color(Color::rgb(index as f32 / 60.0, 0.0, 0.0))
        })
        .width(160.0)
        .height(VIEWPORT)
        .selected(selected)
    }

    fn ui_of(widget: &ListWheel<()>, runtime: &Runtime) -> crate::Ui<()> {
        build_ui(
            widget,
            Size::new(160.0, VIEWPORT),
            runtime,
            &Theme::default(),
        )
    }

    /// **The middle of the wheel is where the answer is**, so the row the application
    /// says is chosen has to be able to get there — and has to be there on the first
    /// frame rather than after one that showed row nought.
    #[test]
    fn the_chosen_row_rests_across_the_middle() {
        let wheel = wheel(60, 30, Rc::new(Cell::new(0)));
        let runtime = Runtime::default();
        let ui = ui_of(&wheel, &runtime);
        let area = ui.scroll_regions().first().copied().expect("a region");
        let snap = area.page.expect("a wheel is a paged region");
        assert_eq!(snap.extent, EXTENT, "one row is one page");
        assert_eq!(snap.count, 60);
        assert!(!snap.horizontal, "a wheel turns the short way");
        // The offset a wheel opens at, and the row it puts across the middle.
        let along = snap.offset_of(30);
        assert_eq!(snap.page_at(along), 30);
        // Both ends are padded by half a viewport less half a row, which is what lets
        // row nought and row fifty-nine reach the middle at all.
        let pad = (VIEWPORT - EXTENT) / 2.0;
        assert!(
            (area.max_y - (60.0 * EXTENT + 2.0 * pad - VIEWPORT)).abs() < 0.01,
            "the travel is exactly the last row's own offset: {}",
            area.max_y
        );
        assert!(
            (area.max_y - snap.offset_of(59)).abs() < 0.01,
            "which is to say the last row can be reached: {}",
            area.max_y
        );
    }

    /// **A release settles on a row, never between two.** The wheel does not invent this
    /// — it is the paged scrollable's release — but a wheel that failed to declare
    /// itself paged would fling like a list and stop wherever it ran out, which is the
    /// one thing a picker must not do.
    #[test]
    fn a_spin_comes_to_rest_on_a_row() {
        let wheel = wheel(60, 30, Rc::new(Cell::new(0)));
        let mut runtime = Runtime::default();
        let area = ui_of(&wheel, &runtime)
            .scroll_regions()
            .first()
            .copied()
            .expect("a region");
        let snap = area.page.expect("paged");
        // Let go from exactly halfway between two rows, so nothing but the direction of
        // the release can decide which one it goes to — and ask it both ways, because a
        // wheel that settled on a row and always the same row would pass the first half
        // of this on its own.
        let between = snap.offset_of(30) + EXTENT / 2.0;
        let settle = |runtime: &mut Runtime, velocity: f32| {
            runtime.scroll.insert(area.id, (0.0, between));
            runtime.scroll_ballistic.remove(&area.id);
            assert!(
                runtime.fling_scroll(area, area.physics, (0.0, velocity)),
                "a release on a wheel is a motion to a row"
            );
            for _ in 0..600 {
                if !runtime.advance_scroll(&[area], 1.0 / 60.0) {
                    break;
                }
            }
            runtime.scroll.get(&area.id).copied().unwrap_or_default().1
        };

        let onwards = settle(&mut runtime, 300.0);
        let row = (onwards / EXTENT).round();
        assert!(
            (onwards - row * EXTENT).abs() < 0.5,
            "settled on a row and not between two: {onwards} is {} rows",
            onwards / EXTENT
        );
        assert!(
            snap.page_at(onwards) >= 31,
            "and on the side it was sent towards"
        );

        let back = settle(&mut runtime, -300.0);
        assert!(
            (back - (back / EXTENT).round() * EXTENT).abs() < 0.5,
            "and the other way is a row too: {back}"
        );
        assert!(snap.page_at(back) <= 30, "the side behind it");
    }

    /// Lets go of a wheel of sixty at `from` with `velocity` under `physics`, runs the
    /// frames at 60 Hz on the driver's clock, and answers where it rests.
    fn release(physics: ScrollPhysics, from: f32, velocity: f32) -> (f32, crate::PageSnap) {
        let mut runtime = Runtime::default();
        let area = crate::Scrollable {
            physics,
            ..ui_of(&wheel(60, 30, Rc::new(Cell::new(0))), &runtime).scroll_regions()[0]
        };
        runtime.scroll.insert(area.id, (0.0, from));
        runtime.fling_scroll(area, physics, (0.0, velocity));
        for _ in 0..600 {
            if !runtime.advance_scroll(&[area], 1.0 / 60.0) {
                break;
            }
        }
        assert!(runtime.scroll_at_rest(area.id), "the wheel came to rest");
        let rest = runtime.scroll.get(&area.id).copied().unwrap_or_default().1;
        (rest, area.page.expect("paged"))
    }

    const FAMILIES: [ScrollPhysics; 2] = [ScrollPhysics::BOUNCING, ScrollPhysics::CLAMPING];

    /// **A flick spins the wheel through many rows** and it settles exactly on one
    /// (milestone 814), both ways, on both families of physics. Before, a release turned
    /// exactly one row however fast it was.
    #[test]
    fn a_flick_coasts_through_several_rows() {
        for physics in FAMILIES {
            for velocity in [2000.0, -2000.0] {
                let from = 30.0 * EXTENT + 3.0;
                let (rest, snap) = release(physics, from, velocity);
                let row = snap.page_at(rest);
                assert!(
                    row.abs_diff(30) >= 3,
                    "{velocity} px/s passed only to row {row} ({physics:?})"
                );
                assert_eq!(
                    (row > 30),
                    velocity > 0.0,
                    "the way it was flicked ({physics:?})"
                );
                assert!(
                    (rest - snap.offset_of(row)).abs() < 1e-3,
                    "exactly on row {row}: {rest} ({physics:?})"
                );
            }
        }
    }

    /// **A slow release goes to the nearer row**, either side — not on to the next one
    /// the way a page view turns its page (milestone 814).
    #[test]
    fn a_slow_release_snaps_to_the_nearest_row() {
        for physics in FAMILIES {
            let (rest, snap) = release(physics, 30.0 * EXTENT + 10.0, 30.0);
            assert_eq!(rest, snap.offset_of(30), "back to row 30 ({physics:?})");
            let (rest, snap) = release(physics, 30.0 * EXTENT + 24.0, -30.0);
            assert_eq!(rest, snap.offset_of(31), "on to row 31 ({physics:?})");
        }
    }

    /// **A flick past an end stops on the end row** (milestone 814): the first or the
    /// last, exactly, whatever the platform's edge does on the way.
    #[test]
    fn a_flick_past_an_end_rests_on_the_end_row() {
        for physics in FAMILIES {
            let (rest, snap) = release(physics, 55.0 * EXTENT, 8000.0);
            assert_eq!(snap.page_at(rest), 59, "the last row ({physics:?})");
            assert!((rest - snap.offset_of(59)).abs() < 0.01, "exactly: {rest}");
            let (rest, snap) = release(physics, 4.0 * EXTENT, -8000.0);
            assert_eq!(rest, snap.offset_of(0), "the first row ({physics:?})");
        }
    }

    /// **Only the rows the cylinder shows are built.** A wheel of three thousand minutes
    /// is normal, and one that built three thousand rows a frame would be a picker
    /// nobody could open.
    ///
    /// Squeezed as a picker's is, it is more than a flat strip would show, and that is the
    /// point: rows a quarter turn away are compressed into the last pixels at either end,
    /// so their flat positions are outside the viewport and the window has to be widened
    /// to reach them. What it must not do is widen without limit.
    #[test]
    fn a_wheel_of_three_thousand_builds_a_dozen() {
        let built = Rc::new(Cell::new(0));
        let wheel = wheel(3000, 1500, built.clone()).squeeze(1.45);
        let runtime = Runtime::default();
        ui_of(&wheel, &runtime);
        let flat = (VIEWPORT / EXTENT).ceil() as usize + 1;
        assert!(
            built.get() > flat,
            "a wheel shows more rows than a flat strip: {} vs {flat}",
            built.get()
        );
        assert!(
            built.get() < 3 * flat,
            "and not without limit: {} of three thousand",
            built.get()
        );
    }

    /// **The rows are not where a flat strip would put them.** The one thing that says
    /// the geometry reached the paint rather than merely being computed: the rows either
    /// side of the middle are drawn closer in than their own height, and shorter.
    #[test]
    fn the_paint_puts_the_rows_on_the_cylinder() {
        let wheel = wheel(60, 30, Rc::new(Cell::new(0)));
        let runtime = Runtime::default();
        let ui = ui_of(&wheel, &runtime);
        // Every row's painted band, by the red channel the builder above numbered them
        // with. Layers are transformed at compositing time, so the rects inside carry
        // the flat geometry — what is asked here is the transform the layer holds.
        let layers: Vec<_> = ui
            .scene()
            .primitives()
            .iter()
            .filter_map(|p| match p {
                Primitive::Layer {
                    transform: Some(t), ..
                } => Some(t.affine),
                _ => None,
            })
            .collect();
        assert!(
            layers.len() >= 5,
            "one layer per row on the cylinder: {}",
            layers.len()
        );
        // `m` is `[a, b, c, d, e, f]`: `a` and `d` are the two scales. The middle row is
        // the untouched one — at the centre the cylinder is tangent to the screen, so
        // its transform is the identity to within rounding.
        let flat = layers
            .iter()
            .filter(|m| (m.m[0] - 1.0).abs() < 1e-3 && (m.m[3] - 1.0).abs() < 1e-3)
            .count();
        assert_eq!(flat, 1, "exactly one row is face on");
        // And nothing is stretched: every row is squashed or unchanged, never taller.
        assert!(
            layers.iter().all(|m| m.m[3] <= 1.0 + 1e-3),
            "a cylinder turns rows away from the reader, never towards"
        );
    }

    /// **A reader hears which value is chosen, in the caller's words.**
    ///
    /// A wheel is a one-dimensional selector rather than a list to walk row by row, so
    /// it says so as one: the role a platform's own picker reports, the value spelled
    /// out, and the position in the set as the range. That is also what makes the
    /// change announced — it is the same path a slider's value travels.
    #[test]
    fn the_wheel_says_what_it_is_set_to() {
        let wheel = wheel(60, 30, Rc::new(Cell::new(0))).label(|i| format!("{i} minutes"));
        let runtime = Runtime::default();
        let ui = ui_of(&wheel, &runtime);
        let (_, _, props) = ui
            .semantics()
            .iter()
            .find(|(_, _, s)| s.role == frus_core::Role::Slider)
            .expect("the wheel announces itself as a selector");
        assert_eq!(props.value.as_deref(), Some("30 minutes"));
        assert_eq!(props.range, Some((0.0, 30.0, 59.0)), "30 of 60");

        // And moving it says something else, which is the whole of "announced as it
        // changes": the value a reader is given is a function of where the wheel is.
        let moved = wheel_at(31);
        let ui = ui_of(&moved, &Runtime::default());
        let (_, _, props) = ui
            .semantics()
            .iter()
            .find(|(_, _, s)| s.role == frus_core::Role::Slider)
            .expect("still a selector");
        assert_eq!(props.value.as_deref(), Some("31 minutes"));
    }

    /// **A spin carries on while the application echoes each value** (milestone 810).
    ///
    /// A wheel tells the application of each row as it passes the middle, mid-drag, and an
    /// application keeps its value by answering with it — so the next build asks for the
    /// row the wheel already shows. Treated as a request to go there, it glided back to that
    /// row: the finger dragged the wheel and every frame pulled it back to the value just
    /// passed, and the release ended on the first row it had passed.
    ///
    /// The drag goes **onwards** (a growing offset), several rows, the application echoing
    /// each one, and the release flicks onwards again. Since milestone 814 the flick coasts
    /// through several more rows, the application still echoing each one, and nothing it
    /// says stops the wheel short.
    #[test]
    fn a_spin_survives_the_application_echoing_each_row() {
        let mut runtime = Runtime::default();
        let mut selected = 10;
        let area = |selected: usize, runtime: &Runtime| {
            ui_of(&wheel(60, selected, Rc::new(Cell::new(0))), runtime)
                .scroll_regions()
                .first()
                .copied()
                .expect("a region")
        };
        let first = area(selected, &runtime);
        runtime.sync_pages(&[first]);
        runtime.page_changes(&[first]);
        let start = runtime.scroll.get(&first.id).copied().expect("an offset").1;
        assert_eq!(start, first.page.expect("paged").offset_of(10));

        // The order of a frame in the shell: the requests, the springs, the reports — and
        // the application answering each report with the row it was told of.
        let mut passed = 0;
        let mut frame = |runtime: &mut Runtime, selected: &mut usize| {
            let now = area(*selected, runtime);
            runtime.sync_pages(&[now]);
            let moving = runtime.advance_scroll(&[now], 1.0 / 60.0);
            for (_, page) in runtime.page_changes(&[now]) {
                *selected = page;
                passed += 1;
            }
            (now, moving)
        };

        // A finger drags the wheel five rows on, a third of a row a frame.
        runtime.hold_scroll(first.id);
        for step in 1..=15 {
            // Computed afresh each step, so the last lands exactly on row 15.
            let offset = start + EXTENT * step as f32 / 3.0;
            runtime.scroll.insert(first.id, (0.0, offset));
            frame(&mut runtime, &mut selected);
            let shown = runtime.scroll.get(&first.id).copied().expect("an offset").1;
            assert_eq!(
                shown, offset,
                "an echoed value never pulls the wheel back under the finger (row {selected})"
            );
        }
        assert_eq!(
            selected, 15,
            "the application was told of each row on the way"
        );

        // The finger lets go with a flick onwards: one more row, and it stays there.
        runtime.release_scroll(first.id);
        let (now, _) = frame(&mut runtime, &mut selected);
        assert!(runtime.fling_scroll(now, now.physics, (0.0, 2500.0)));
        for _ in 0..240 {
            if !frame(&mut runtime, &mut selected).1 {
                break;
            }
        }
        let rest = runtime.scroll.get(&first.id).copied().expect("an offset").1;
        let snap = first.page.expect("paged");
        assert!(
            selected >= 18,
            "the flick coasted on through several rows: row {selected}, {passed} changes"
        );
        assert_eq!(
            snap.page_at(rest),
            selected,
            "the application's value is the row the wheel rests on"
        );
        assert!(
            (rest - snap.offset_of(selected)).abs() < 1e-3,
            "and the wheel rests exactly on it: {rest}"
        );
        assert!(passed >= 8, "told of rows on the way: {passed}");
    }

    /// **A looping wheel goes round**: the row after the last is the first, and the
    /// application's value is the row, never the copy.
    #[test]
    fn a_looping_wheel_wraps() {
        let wheel = wheel(12, 11, Rc::new(Cell::new(0))).looping(true);
        let ui = ui_of(&wheel, &Runtime::default());
        let told: ListWheel<usize> =
            ListWheel::new(12, EXTENT, |_| Container::new().height(EXTENT))
                .looping(true)
                .on_selected(|i| i);
        let snap = ui.scroll_regions()[0].page.expect("paged");
        assert!(snap.count > 12 * 3);
        assert_eq!(snap.requested % 12, 11);
        assert_eq!(told.on_page_changed(snap.requested + 1), Some(0));
        let (_, _, props) = ui
            .semantics()
            .iter()
            .find(|(_, _, s)| s.role == frus_core::Role::Slider)
            .expect("a selector");
        assert_eq!(props.range, Some((0.0, 11.0, 11.0)), "the row, of twelve");
    }

    /// A wheel with words on it, at a given row.
    fn wheel_at(selected: usize) -> ListWheel<()> {
        wheel(60, selected, Rc::new(Cell::new(0))).label(|i| format!("{i} minutes"))
    }

    /// Without words, a position is still better than silence — and is still not an
    /// answer to "what is this set to". Said out loud so that nobody reads the fallback
    /// as good enough.
    #[test]
    fn a_wheel_with_no_words_gives_back_a_position() {
        let wheel = wheel(60, 30, Rc::new(Cell::new(0)));
        let ui = ui_of(&wheel, &Runtime::default());
        let (_, _, props) = ui
            .semantics()
            .iter()
            .find(|(_, _, s)| s.role == frus_core::Role::Slider)
            .expect("a selector");
        assert_eq!(props.value.as_deref(), Some("31 of 60"));
    }

    /// The geometry itself, at the three points worth pinning: the middle, a turn, and
    /// the horizon.
    #[test]
    fn the_cylinder_packs_shrinks_and_ends() {
        let g = WheelGeometry::default();
        let radius = g.radius(VIEWPORT);

        // Face on: nothing happens at all, which is what makes the chosen row the one
        // that is drawn as it was written.
        let middle = g.row(VIEWPORT, 0.0).expect("the middle is on the cylinder");
        assert_eq!(middle.angle, 0.0);
        assert_eq!(middle.offset, 0.0);
        assert!((middle.scale_x - 1.0).abs() < 1e-6);
        assert!((middle.scale_y - 1.0).abs() < 1e-6);
        assert!((middle.opacity - 1.0).abs() < 1e-6);

        // A row a sixth of the viewport down has turned a third of the way to the edge's
        // angle, and sits where the cylinder puts it, `r·sin θ` from the middle: shorter,
        // narrower and fainter, each of those in the same direction.
        let edge = (1.0 / g.diameter_ratio).asin();
        let flat = VIEWPORT / 6.0;
        let turned = g.row(VIEWPORT, flat).expect("still in front");
        assert!((turned.angle - edge / 3.0).abs() < 1e-5);
        assert!(
            (turned.offset - radius * turned.angle.sin()).abs() < 1e-3,
            "on the cylinder: {} of {flat}",
            turned.offset
        );
        assert!(turned.scale_y < 1.0 && turned.scale_y > 0.9);
        assert!(turned.scale_x < 1.0);
        assert!(turned.opacity < 1.0);

        // Symmetric, because a wheel has no top and bottom of its own.
        let mirrored = g.row(VIEWPORT, -flat).expect("still in front");
        assert!((mirrored.offset + turned.offset).abs() < 1e-4);
        assert!((mirrored.scale_y - turned.scale_y).abs() < 1e-6);

        // A quarter turn is the horizon: exactly there and beyond it, a row is a line
        // seen edge-on and is not drawn.
        let horizon = g.horizon(VIEWPORT);
        assert!(g.row(VIEWPORT, horizon * 1.001).is_none());
        assert!(g.row(VIEWPORT, horizon * 1.5).is_none());
        assert!(g.row(VIEWPORT, horizon * 0.99).is_some());

        // A row at the viewport's edge is where the cylinder's outline meets that edge, as
        // the reference draws it: the wheel fills its window, no more and no less.
        let at_edge = g.row(VIEWPORT, VIEWPORT / 2.0).expect("in front");
        assert!(
            (at_edge.offset - VIEWPORT / 2.0).abs() < 0.01,
            "{} of {radius}",
            at_edge.offset
        );
    }

    /// **A squeeze packs the rows** (milestone 916): the same row turns less, so more of them
    /// are in front, and the horizon moves out with it.
    #[test]
    fn a_squeeze_packs_more_rows_in_front() {
        let plain = WheelGeometry::default();
        let squeezed = WheelGeometry {
            squeeze: 1.45,
            ..Default::default()
        };
        let a = plain.row(VIEWPORT, 60.0).unwrap();
        let b = squeezed.row(VIEWPORT, 60.0).unwrap();
        assert!((b.angle - a.angle / 1.45).abs() < 1e-5);
        assert!(b.offset < a.offset);
        assert!((squeezed.horizon(VIEWPORT) - plain.horizon(VIEWPORT) * 1.45).abs() < 0.01);
    }

    /// **Outside the band, the rows are dimmed** (milestone 916): a row clear of the band is
    /// one dimmed layer; the row in the middle is drawn whole inside the band and dimmed
    /// past it. Undimmed, each row is one layer at its own opacity.
    #[test]
    fn rows_outside_the_band_are_dimmed() {
        let layers = |dim: f32| -> Vec<(f32, Rect)> {
            let w = wheel(60, 30, Rc::new(Cell::new(0))).off_centre_opacity(dim);
            let runtime = Runtime::default();
            ui_of(&w, &runtime)
                .scene()
                .primitives()
                .iter()
                .filter_map(|p| match p {
                    Primitive::Layer { opacity, clip, .. } => Some((*opacity, *clip)),
                    _ => None,
                })
                .collect()
        };
        let plain = layers(1.0);
        let dimmed = layers(0.447);
        // The rows touching the band (the middle one and, as in the reference, the two whose
        // edges meet it) are drawn twice: clipped to the band, and dimmed past it.
        assert_eq!(dimmed.len(), plain.len() + 3, "{plain:?}\n{dimmed:?}");
        let band_top = (VIEWPORT - EXTENT) / 2.0;
        let in_band = |clip: &Rect| (clip.y - band_top).abs() < 0.01 && clip.height == EXTENT;
        let whole: Vec<_> = dimmed.iter().filter(|(_, clip)| in_band(clip)).collect();
        assert_eq!(whole.len(), 3, "{whole:?}");
        assert!(
            whole.iter().all(|(o, _)| (o - 1.0).abs() < 1e-5),
            "not dimmed in the band, and not faded either: {whole:?}"
        );
        for (opacity, clip) in &dimmed {
            if !in_band(clip) {
                assert!((opacity - 0.447).abs() < 1e-5, "dimmed outside: {opacity}");
            }
        }
    }

    /// **A flatter wheel is a bigger cylinder**, and the numbers have to move that way
    /// round: it is the one parameter a caller will reach for, and one whose sign is
    /// backwards is worse than one that does not exist.
    #[test]
    fn a_larger_diameter_is_a_flatter_wheel() {
        let flat_at = |ratio: f32| {
            WheelGeometry {
                diameter_ratio: ratio,
                ..Default::default()
            }
            .row(VIEWPORT, 60.0)
            .expect("in front")
        };
        let curved = flat_at(1.07);
        let flatter = flat_at(6.0);
        assert!(
            flatter.angle < curved.angle,
            "the same row has turned less: {} vs {}",
            flatter.angle,
            curved.angle
        );
        assert!(
            flatter.scale_y > curved.scale_y,
            "so it is squashed less: {} vs {}",
            flatter.scale_y,
            curved.scale_y
        );
        assert!(
            (flatter.offset - 60.0).abs() < (curved.offset - 60.0).abs(),
            "and it sits nearer where a flat strip would: {} vs {}",
            flatter.offset,
            curved.offset
        );
    }
}
