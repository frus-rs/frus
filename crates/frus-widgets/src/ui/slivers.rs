// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The walk of a [`CustomScrollView`] (milestone 780).
//!
//! Two passes over the pieces. The first asks each how far it scrolls, which is what the
//! offset is kept inside of; the second lays each out at the offset, in order, the way the
//! sliver protocol has it — how far into it the view has scrolled, how much of the viewport
//! is left, how much the pieces before it paint over — and builds only the children that
//! fall in the viewport or its cache extent. Then the children are walked, and the headers'
//! paint and touch targets raised over what scrolls under them.

use super::*;
use crate::scroll::Axis;
use crate::sliver::{
    box_geometry, fill_extent, fixed_window, grid_metrics, header_layout, padded_constraints,
    padded_geometry, paint_offset, CustomScrollView, ListItems, Sliver, SliverConstraints,
    SliverGeometry, SliverHeaderState, SliverKind, SliverList,
};
use frus_core::Insets;

/// A child the layout placed, waiting to be walked.
struct Placed<'a, Msg> {
    widget: &'a dyn Widget<Msg>,
    id: WidgetId,
    rects: Vec<Rect>,
    /// Along the scroll, from the viewport's start.
    main: f32,
    /// Across it, from the viewport's (physical) start.
    cross: f32,
    /// Built on demand by a list or a grid: walked in its own row scope.
    row: bool,
    /// A header: painted, and touched, over what comes after it.
    raised: bool,
    /// The body of a nested scroll view: the scroll areas in it name the view as theirs.
    nest: bool,
    /// The effects it is walked under (milestone 998), outermost first: indices into
    /// [`Frame::effects`]. A piece's children are placed one after the other, so the
    /// children under one effect are a run, and the run is walked as one group.
    groups: Vec<usize>,
}

/// What a sliver modifier does to the children its piece placed (milestone 998): walked as
/// one group, which is faded as a whole, kept from input, and told a surface of its own.
struct Effect {
    id: WidgetId,
    /// `1.0`: no layer at all.
    opacity: f32,
    barrier: crate::barrier::ModalBarrier,
    media: Option<crate::MediaQuery>,
}

/// A group open while the children are walked.
struct OpenGroup {
    effect: usize,
    base: BarrierBase,
    /// How many raised headers had been seen when it opened.
    raised: usize,
    _surface: Option<crate::SurfaceGuard>,
}

/// What every piece of one view shares while it is laid out.
struct Frame {
    across: bool,
    main_extent: f32,
    rtl: bool,
    at_rest: bool,
    /// What the pinned headers keep of the viewport once collapsed: what a nested scroll
    /// view's body is not given.
    pinned: f32,
    /// How far the view is pulled past its start, when its first piece is a header that
    /// **stretches** into that room rather than being pulled down with the rest (milestone
    /// 992); `0` otherwise.
    stretch: f32,
    /// The effects the pieces asked for, in the order they were laid out.
    effects: std::cell::RefCell<Vec<Effect>>,
}

/// The rows a list built this frame, for what it keeps alive out of view.
type Walked<'a, Msg> = Vec<(WidgetId, &'a SliverList<Msg>, Vec<crate::list::KeptRow>)>;

/// The extent along the scroll of a box.
fn main_of(across: bool, rect: Option<&Rect>) -> f32 {
    rect.map_or(0.0, |r| if across { r.width } else { r.height })
}

/// A box as long as it needs along the scroll and handed the whole cross extent.
fn natural(across: bool, cross: f32, main: f32) -> Constraints {
    if across {
        Constraints::axes(main, cross, [true, false], [false, true])
    } else {
        Constraints::axes(cross, main, [false, true], [true, false])
    }
}

/// A box handed exactly `main` along the scroll and `cross` across it.
fn exactly(across: bool, main: f32, cross: f32) -> Constraints {
    Constraints::filled(if across {
        Size::new(main, cross)
    } else {
        Size::new(cross, main)
    })
}

/// A box handed exactly `main` along the scroll and `cross` across it, whatever size the
/// content gives itself: a nested scroll view's body is the room it is given, and a list in
/// it that is sized by default (a list's 200) must not keep its own.
fn forced(across: bool, main: f32, cross: f32) -> Constraints {
    let size = if across {
        Size::new(main, cross)
    } else {
        Size::new(cross, main)
    };
    Constraints {
        tight: true,
        ..Constraints::filled(size)
    }
}

/// Whether `[from, to)` of a piece reaches the part of it that is built.
fn in_cache(c: &SliverConstraints, from: f32, to: f32) -> bool {
    to > c.scroll_offset - c.cache_before && from < c.scroll_offset + c.remaining_cache_extent
}

impl<'a, Msg: Clone + 'static> Builder<'a, Msg> {
    pub(super) fn walk_slivers(
        &mut self,
        widget: &'a dyn Widget<Msg>,
        view: &'a CustomScrollView<Msg>,
        id: WidgetId,
        draw_rect: Rect,
        clip: Rect,
    ) {
        let viewport = draw_rect;
        let content_clip = clip.intersect(viewport);
        let across = view.axis == Axis::Horizontal;
        let (main_extent, cross_extent) = if across {
            (viewport.width, viewport.height)
        } else {
            (viewport.height, viewport.width)
        };

        // How far it all scrolls, which the offset is kept inside of.
        let pinned = pinned_extent(&view.slivers, &self.theme);
        let mut total = 0.0;
        for (i, sliver) in view.slivers.iter().enumerate() {
            total += self.sliver_extent(
                sliver,
                id.child(i),
                across,
                cross_extent,
                (main_extent, pinned),
                total,
            );
        }
        let max = (total - main_extent).max(0.0);
        let bounds = if across { (max, 0.0) } else { (0.0, max) };
        let offset = self
            .runtime
            .scroll_offset_within(id, bounds)
            .map_or(0.0, |(x, y)| if across { x } else { y });
        let offset = self.compensate_refresh_controls(view, id, across, offset);
        self.scrollables.push(Scrollable {
            id,
            viewport,
            max_x: if across { max } else { 0.0 },
            max_y: if across { 0.0 } else { max },
            axis: if across {
                Axis::Horizontal
            } else {
                Axis::Vertical
            },
            physics: region_physics(widget, &self.theme),
            keyboard_dismiss: region_keyboard_dismiss(widget),
            scrollbar_timing: crate::ui::scrollbar_timing(&self.theme),
            overscroll: crate::ScrollConfiguration::of().overscroll_indicator(&self.theme),
            fling: crate::ScrollConfiguration::of()
                .velocity_tracker(&self.theme)
                .strategy(),
            refresh: self.refresh_host,
            nested: self.nest_host,
            page: None,
            reverse_x: false,
            reverse_y: false,
            host: self.scroll_host,
            keep_visible: None,
        });
        // A reader is told where it rests and can scroll it (milestone 848).
        self.semantics.note_scroll(
            id,
            viewport.intersect(clip),
            frus_core::SemanticsScroll {
                offset: if across { (offset, 0.0) } else { (0.0, offset) },
                max: if across { (max, 0.0) } else { (0.0, max) },
            },
        );

        let stretch_mark = (self.scene.primitives().len(), self.xform_base());
        let outer = self.scroll_host.replace(id);
        let frame = Frame {
            across,
            main_extent,
            rtl: self.rtl(),
            at_rest: self.runtime.scroll_at_rest(id),
            pinned,
            stretch: match view.slivers.first().map(|s| &s.kind) {
                Some(SliverKind::Header(header)) if header.stretch => (-offset).max(0.0),
                _ => 0.0,
            },
            effects: Default::default(),
        };
        let cache = view.cache_extent;

        // The layout proper, piece after piece. A view pulled past its start (a bounce)
        // starts its first piece that far down — unless that piece is a header that
        // stretches, which takes the room itself and stays at the top.
        let mut placed: Vec<Placed<'a, Msg>> = Vec::new();
        let mut walked: Walked<'a, Msg> = Vec::new();
        let mut layout_offset = if frame.stretch > 0.0 {
            0.0
        } else {
            (-offset).max(0.0)
        };
        let mut remaining = offset;
        // A view pulled past its start tells its first piece so as a negative overlap, as the
        // reference's does: the room in front of it is not yet painted, and a piece that can
        // draw there (a refresh control, milestone 993) or that holds its place there (a
        // header) paints that far back.
        let mut max_paint = 0.0;
        let mut preceding = 0.0;
        for (i, sliver) in view.slivers.iter().enumerate() {
            let so = remaining.max(0.0);
            let c = SliverConstraints {
                scroll_offset: so,
                overlap: max_paint - layout_offset,
                remaining_paint_extent: (main_extent - layout_offset).max(0.0),
                viewport_main_extent: main_extent,
                cross_axis_extent: cross_extent,
                preceding_scroll_extent: preceding,
                cache_before: cache.min(so),
                remaining_cache_extent: (main_extent + cache - layout_offset).max(0.0),
            };
            let first = placed.len();
            let geometry = self.lay_sliver(
                sliver,
                id.child(i),
                &c,
                0.0,
                &frame,
                &mut placed,
                &mut walked,
            );
            let base = layout_offset + geometry.paint_origin;
            for child in &mut placed[first..] {
                child.main += base;
            }
            max_paint = (base + geometry.paint_extent).max(max_paint);
            remaining -= geometry.scroll_extent;
            preceding += geometry.scroll_extent;
            layout_offset += geometry.layout_extent;
        }

        // The children, in order; the headers then raised over what came after them, the
        // last first, so that an earlier header ends up over a later one.
        let runtime: &'a Runtime = self.runtime;
        let mut raised = Vec::new();
        let effects = frame.effects.take();
        let mut open: Vec<OpenGroup> = Vec::new();
        for child in placed {
            // The groups this child is not in close; those it is in and that are not open
            // yet open, outermost first.
            let common = open
                .iter()
                .zip(&child.groups)
                .take_while(|(g, e)| g.effect == **e)
                .count();
            while open.len() > common {
                let group = open.pop().expect("open");
                self.close_group(group, &effects, content_clip, &mut raised);
            }
            for &effect in &child.groups[common..] {
                open.push(OpenGroup {
                    effect,
                    base: self.barrier_base(),
                    raised: raised.len(),
                    _surface: effects[effect].media.map(crate::MediaQuery::install),
                });
            }
            let (x, y) = if across {
                (viewport.x + child.main, viewport.y + child.cross)
            } else {
                (viewport.x + child.cross, viewport.y + child.main)
            };
            let start = child.raised.then(|| self.barrier_base());
            let outer_nest = child.nest.then(|| self.nest_host.replace(id));
            let mut index = 0;
            {
                let _row = child.row.then(|| runtime.states.enter_row(child.id, false));
                self.walk(
                    child.widget,
                    child.id,
                    (x, y),
                    content_clip,
                    &child.rects,
                    &mut index,
                );
            }
            if let Some(outer) = outer_nest {
                self.nest_host = outer;
            }
            if let Some(start) = start {
                raised.push((start, self.barrier_base()));
            }
        }
        while let Some(group) = open.pop() {
            self.close_group(group, &effects, content_clip, &mut raised);
        }
        for (start, end) in raised.iter().rev() {
            self.raise_segment(start, end);
        }
        for (list_id, list, rows) in &walked {
            if let ListItems::Built(build) = &list.items {
                let description = crate::list::VirtualList {
                    count: list.count,
                    item_extent: list.item_extent.unwrap_or(list.estimate),
                    axis: view.axis,
                    build: &**build,
                    variable: list.item_extent.is_none(),
                    keep_alive: false,
                    find_child_index: None,
                    hold_position: false,
                    row_keys: None,
                    item_text: None,
                    navigation: false,
                };
                self.keep_rows_alive(*list_id, &description, rows);
            }
        }

        self.scroll_host = outer;
        self.add_overscroll_stretch(id, viewport, content_clip, stretch_mark);
        self.scene.set_clip(clip);
        self.add_overscroll_glow(id, viewport);
        if max > 0.0 {
            self.add_scrollbar(
                id,
                viewport,
                Bar {
                    vertical: !across,
                    offset,
                    max,
                    reverse: false,
                    asked: widget.scrollbars(),
                    visible: widget.thumb_visibility(),
                },
            );
        }
    }

    /// Closes a group the children under one effect were walked in: what they painted
    /// composited at the effect's opacity, as one layer, or not at all; what they registered
    /// held back as its barrier says. A header raised inside it raises the whole group, which
    /// is one layer by now.
    fn close_group(
        &mut self,
        group: OpenGroup,
        effects: &[Effect],
        clip: Rect,
        raised: &mut Vec<(BarrierBase, BarrierBase)>,
    ) {
        let effect = &effects[group.effect];
        if !effect.barrier.paint && effect.opacity < 0.999 {
            let primitives = self.split_scene(group.base.scene);
            if effect.opacity >= 0.001 {
                self.scene.push_primitive(Primitive::Layer {
                    primitives,
                    opacity: effect.opacity,
                    clip,
                    clip_shape: ClipShape::Rect,
                    transform: None,
                    filter: LayerFilter::NONE,
                    owner: effect.id.as_u64(),
                });
            }
        }
        if !effect.barrier.is_none() {
            self.apply_barrier(effect.barrier, &group.base, effect.id, clip);
        }
        if raised.len() > group.raised {
            raised.truncate(group.raised);
            raised.push((group.base, self.barrier_base()));
        }
    }

    /// How far `sliver` scrolls, `preceding` being how far the pieces before it do.
    fn sliver_extent(
        &mut self,
        sliver: &'a Sliver<Msg>,
        sid: WidgetId,
        across: bool,
        cross: f32,
        (main_extent, pinned): (f32, f32),
        preceding: f32,
    ) -> f32 {
        match &sliver.kind {
            SliverKind::Box(child) => {
                let cid = sid.child(0);
                build_deferred_at(child.as_ref(), cid, &self.theme, self.runtime);
                let rects =
                    self.cached_rects(cid, child.as_ref(), natural(across, cross, main_extent));
                main_of(across, rects.first())
            }
            SliverKind::List(list) => match list.item_extent {
                Some(extent) => list.count as f32 * extent,
                None => match self.runtime.item_extents.borrow().get(&sid) {
                    Some(known) => known.total_for(list.count, list.estimate),
                    None => list.count as f32 * list.estimate,
                },
            },
            SliverKind::Grid(grid) => grid_metrics(grid, cross).extent(grid.count, grid.row_gap),
            SliverKind::Padding(pad, inner) => {
                let (before, after, cross_pad) = if across {
                    (pad.left, pad.right, pad.top + pad.bottom)
                } else {
                    (pad.top, pad.bottom, pad.left + pad.right)
                };
                before
                    + after
                    + self.sliver_extent(
                        inner,
                        sid.child(0),
                        across,
                        (cross - cross_pad).max(0.0),
                        (main_extent, pinned),
                        preceding + before,
                    )
            }
            SliverKind::Fill(fill) => {
                let natural_extent = match &fill.child {
                    Some(child) => {
                        let cid = sid.child(0);
                        build_deferred_at(child.as_ref(), cid, &self.theme, self.runtime);
                        (!fill.has_scroll_body).then(|| {
                            let rects = self.cached_rects(
                                cid,
                                child.as_ref(),
                                natural(across, cross, main_extent),
                            );
                            main_of(across, rects.first())
                        })
                    }
                    None => None,
                };
                let c = SliverConstraints {
                    viewport_main_extent: main_extent,
                    preceding_scroll_extent: preceding,
                    ..Default::default()
                };
                fill_extent(&c, natural_extent, fill.has_scroll_body)
            }
            SliverKind::Header(header) => (header.extents)(&self.theme).1,
            SliverKind::Refresh(control) => self
                .runtime
                .refresh_controls
                .borrow()
                .get(&sid)
                .map_or(0.0, |m| m.layout_extent(control.extent)),
            SliverKind::Body(child) => {
                build_deferred_at(child.as_ref(), sid.child(0), &self.theme, self.runtime);
                (main_extent - pinned).max(0.0)
            }
            SliverKind::MainGroup(children) => {
                let mut sum = 0.0;
                for (i, child) in children.iter().enumerate() {
                    sum += self.sliver_extent(
                        child,
                        sid.child(i),
                        across,
                        cross,
                        (main_extent, pinned),
                        preceding + sum,
                    );
                }
                sum
            }
            SliverKind::CrossGroup(children) => {
                let shares = cross_shares(children, cross);
                let mut longest: f32 = 0.0;
                for (i, child) in children.iter().enumerate() {
                    longest = longest.max(self.sliver_extent(
                        child,
                        sid.child(i),
                        across,
                        shares[i],
                        (main_extent, pinned),
                        preceding,
                    ));
                }
                longest
            }
            SliverKind::CrossExpanded(_, inner) | SliverKind::Decorated(_, _, inner) => self
                .sliver_extent(
                    inner,
                    sid.child(0),
                    across,
                    cross,
                    (main_extent, pinned),
                    preceding,
                ),
            SliverKind::ConstrainedCross(max, inner) => self.sliver_extent(
                inner,
                sid.child(0),
                across,
                max.min(cross),
                (main_extent, pinned),
                preceding,
            ),
            SliverKind::Fade(_, _, inner)
            | SliverKind::IgnorePointer(_, inner)
            | SliverKind::Offstage(false, inner) => self.sliver_extent(
                inner,
                sid.child(0),
                across,
                cross,
                (main_extent, pinned),
                preceding,
            ),
            SliverKind::Offstage(true, _) => 0.0,
            SliverKind::Visibility(shown, inner) => match shown_piece(shown, inner, sid) {
                Some((piece, pid)) => {
                    self.sliver_extent(piece, pid, across, cross, (main_extent, pinned), preceding)
                }
                None => 0.0,
            },
            SliverKind::SafeArea(edges, minimum, inner) => {
                let (pad, surface) = safe_insets(*edges, *minimum);
                let (before, after, cross_pad) = if across {
                    (pad.left, pad.right, pad.top + pad.bottom)
                } else {
                    (pad.top, pad.bottom, pad.left + pad.right)
                };
                let _surface = surface.install();
                before
                    + after
                    + self.sliver_extent(
                        inner,
                        sid.child(0),
                        across,
                        (cross - cross_pad).max(0.0),
                        (main_extent, pinned),
                        preceding + before,
                    )
            }
            SliverKind::FillViewport(fraction, pad_ends, list) => {
                let end = viewport_end_padding(*fraction, *pad_ends, main_extent);
                list.count as f32 * fraction * main_extent + 2.0 * end
            }
            SliverKind::Prototype(prototype, list) => {
                list.count as f32
                    * self.prototype_extent(prototype.as_ref(), sid, across, (cross, main_extent))
            }
        }
    }

    /// The extent along the scroll of a [`SliverPrototypeExtentList`](crate::SliverPrototypeExtentList)'s
    /// prototype: laid out under the list's own id, out of the way of its items, and never
    /// walked.
    fn prototype_extent(
        &mut self,
        prototype: &dyn Widget<Msg>,
        sid: WidgetId,
        across: bool,
        (cross, main): (f32, f32),
    ) -> f32 {
        let pid = sid.child(1);
        build_deferred_at(prototype, pid, &self.theme, self.runtime);
        let rects = self.cached_rects(pid, prototype, natural(across, cross, main));
        main_of(across, rects.first())
    }

    /// Lays `sliver` out under `c`, its children placed in `out` relative to where it
    /// paints along the scroll, and at `cross_start` across it.
    #[allow(clippy::too_many_arguments)]
    fn lay_sliver(
        &mut self,
        sliver: &'a Sliver<Msg>,
        sid: WidgetId,
        c: &SliverConstraints,
        cross_start: f32,
        f: &Frame,
        out: &mut Vec<Placed<'a, Msg>>,
        walked: &mut Walked<'a, Msg>,
    ) -> SliverGeometry {
        let across = f.across;
        let so = c.scroll_offset;
        let cross = c.cross_axis_extent;
        let runtime: &'a Runtime = self.runtime;
        match &sliver.kind {
            SliverKind::Box(child) => {
                let cid = sid.child(0);
                let rects =
                    self.cached_rects(cid, child.as_ref(), natural(across, cross, f.main_extent));
                let extent = main_of(across, rects.first());
                if in_cache(c, 0.0, extent) {
                    out.push(Placed {
                        widget: child.as_ref(),
                        id: cid,
                        rects,
                        main: -so,
                        cross: cross_start,
                        row: false,
                        raised: false,
                        nest: false,
                        groups: Vec::new(),
                    });
                }
                box_geometry(c, extent)
            }
            SliverKind::List(list) => {
                self.lay_list(list, list.item_extent, sid, c, cross_start, f, out, walked)
            }
            SliverKind::Grid(grid) => {
                let m = grid_metrics(grid, cross);
                let rows = grid.count.div_ceil(m.columns);
                let lo = so - c.cache_before;
                let hi = so + c.remaining_cache_extent;
                for r in fixed_window(rows, m.row_stride, lo, hi) {
                    for column in 0..m.columns {
                        let index = r * m.columns + column;
                        if index >= grid.count {
                            break;
                        }
                        let item = (grid.build)(index);
                        let cell = child_id(sid, index, item.as_ref());
                        let rects = {
                            let _row = runtime.states.enter_row(cell, true);
                            build_deferred_at(item.as_ref(), cell, &self.theme, runtime);
                            self.cached_rects(
                                cell,
                                item.as_ref(),
                                exactly(across, m.tile_main, m.tile_cross),
                            )
                        };
                        let along = column as f32 * m.column_stride;
                        // Down the screen the columns follow the reading direction.
                        let at = if !across && f.rtl {
                            cross - along - m.tile_cross
                        } else {
                            along
                        };
                        out.push(Placed {
                            widget: self.keep(item, cell),
                            id: cell,
                            rects,
                            main: r as f32 * m.row_stride - so,
                            cross: cross_start + at,
                            row: true,
                            raised: false,
                            nest: false,
                            groups: Vec::new(),
                        });
                    }
                }
                box_geometry(c, m.extent(grid.count, grid.row_gap))
            }
            SliverKind::Padding(pad, inner) => {
                let (before, after, cross_before, cross_after) = if across {
                    (pad.left, pad.right, pad.top, pad.bottom)
                } else {
                    (pad.top, pad.bottom, pad.left, pad.right)
                };
                let inner_c = padded_constraints(c, before, cross_before + cross_after);
                let first = out.len();
                let child = self.lay_sliver(
                    inner,
                    sid.child(0),
                    &inner_c,
                    cross_start + cross_before,
                    f,
                    out,
                    walked,
                );
                let before_paint = paint_offset(c, 0.0, before);
                for placed in &mut out[first..] {
                    placed.main += before_paint;
                }
                padded_geometry(c, before, after, child)
            }
            SliverKind::Fill(fill) => {
                let cid = sid.child(0);
                let natural_extent = match (&fill.child, fill.has_scroll_body) {
                    (Some(child), false) => {
                        let rects = self.cached_rects(
                            cid,
                            child.as_ref(),
                            natural(across, cross, f.main_extent),
                        );
                        Some(main_of(across, rects.first()))
                    }
                    _ => None,
                };
                let extent = fill_extent(c, natural_extent, fill.has_scroll_body);
                if let Some(child) = &fill.child {
                    if in_cache(c, 0.0, extent) {
                        let rects =
                            self.cached_rects(cid, child.as_ref(), exactly(across, extent, cross));
                        out.push(Placed {
                            widget: child.as_ref(),
                            id: cid,
                            rects,
                            main: -so,
                            cross: cross_start,
                            row: false,
                            raised: false,
                            nest: false,
                            groups: Vec::new(),
                        });
                    }
                }
                box_geometry(c, extent)
            }
            SliverKind::Header(header) => {
                let (min, max) = (header.extents)(&self.theme);
                let mode = header.mode();
                let effective = if mode.floats() {
                    let mut floats = runtime.floating_headers.borrow_mut();
                    let state = floats.entry(sid).or_default();
                    if crate::sliver::advance_float(
                        state,
                        so,
                        max,
                        header.snap,
                        f.at_rest,
                        runtime.time,
                    ) {
                        self.wants_animation = true;
                    }
                    state.effective
                } else {
                    0.0
                };
                let mut laid = header_layout(c, min, max, mode, effective);
                // Pulled past the start, a first header that stretches grows by as much:
                // its child is given the larger extent, and what follows starts under it.
                if header.stretch && c.preceding_scroll_extent == 0.0 && f.stretch > 0.0 {
                    let rem = c.remaining_paint_extent.max(0.0);
                    laid.child_extent += f.stretch;
                    laid.geometry.paint_extent = (laid.geometry.paint_extent + f.stretch).min(rem);
                    laid.geometry.layout_extent =
                        (laid.geometry.layout_extent + f.stretch).min(rem);
                }
                if laid.geometry.paint_extent > 0.0 {
                    let state = SliverHeaderState {
                        shrink_offset: laid.shrink_offset,
                        extent: laid.child_extent,
                        min_extent: min,
                        max_extent: max,
                        overlaps_content: laid.overlaps_content,
                        cross_extent: cross,
                    };
                    let built = (header.build)(state);
                    let cid = sid.child(0);
                    build_deferred_at(built.as_ref(), cid, &self.theme, runtime);
                    let rects = self.cached_rects(
                        cid,
                        built.as_ref(),
                        exactly(across, laid.child_extent, cross),
                    );
                    out.push(Placed {
                        widget: self.keep(built, cid),
                        id: cid,
                        rects,
                        main: laid.child_position,
                        cross: cross_start,
                        row: false,
                        raised: true,
                        nest: false,
                        groups: Vec::new(),
                    });
                }
                laid.geometry
            }
            SliverKind::Refresh(control) => self.lay_refresh(control, sid, c, cross_start, f, out),
            SliverKind::Body(child) => {
                // The viewport less what the pinned headers keep: once they have collapsed,
                // the body fills the rest exactly, and the view scrolls no further than the
                // headers collapse.
                let cid = sid.child(0);
                let extent = (f.main_extent - f.pinned).max(0.0);
                if in_cache(c, 0.0, extent) {
                    let rects =
                        self.cached_rects(cid, child.as_ref(), forced(across, extent, cross));
                    out.push(Placed {
                        widget: child.as_ref(),
                        id: cid,
                        rects,
                        main: -so,
                        cross: cross_start,
                        row: false,
                        raised: false,
                        nest: true,
                        groups: Vec::new(),
                    });
                }
                box_geometry(c, extent)
            }
            SliverKind::MainGroup(children) => {
                self.lay_main_group(children, sid, c, cross_start, f, out, walked)
            }
            SliverKind::CrossGroup(children) => {
                self.lay_cross_group(children, sid, c, cross_start, f, out, walked)
            }
            SliverKind::CrossExpanded(_, inner) => {
                self.lay_sliver(inner, sid.child(0), c, cross_start, f, out, walked)
            }
            SliverKind::ConstrainedCross(max, inner) => {
                let width = max.min(cross);
                // At the start of the reading direction.
                let at = if !across && f.rtl { cross - width } else { 0.0 };
                let inner_c = SliverConstraints {
                    cross_axis_extent: width,
                    ..*c
                };
                self.lay_sliver(
                    inner,
                    sid.child(0),
                    &inner_c,
                    cross_start + at,
                    f,
                    out,
                    walked,
                )
            }
            SliverKind::Decorated(decoration, position, inner) => {
                let first = out.len();
                let geometry = self.lay_sliver(inner, sid.child(0), c, cross_start, f, out, walked);
                if geometry.paint_extent > 0.0 {
                    // The whole extent, from where the piece starts — held back by what a
                    // pinned header keeps, so that its part of the decoration stays under it
                    // (`sliver.dart:1745`).
                    let held = obstruction(inner, &self.theme);
                    let leading = so.clamp(0.0, (geometry.scroll_extent - held).max(0.0));
                    let did = sid.child(1);
                    let paint: Box<dyn Widget<Msg>> =
                        Box::new(crate::Container::new().decoration((**decoration).clone()));
                    build_deferred_at(paint.as_ref(), did, &self.theme, runtime);
                    let rects = self.cached_rects(
                        did,
                        paint.as_ref(),
                        exactly(across, geometry.scroll_extent, cross),
                    );
                    let placed = Placed {
                        widget: self.keep(paint, did),
                        id: did,
                        rects,
                        main: -leading,
                        cross: cross_start,
                        row: false,
                        raised: false,
                        nest: false,
                        groups: Vec::new(),
                    };
                    match position {
                        crate::DecorationPosition::Background => out.insert(first, placed),
                        crate::DecorationPosition::Foreground => out.push(placed),
                    }
                }
                geometry
            }
            SliverKind::Fade(fade, semantics, inner) => {
                // The animated one goes where the runtime has taken it; a value it has not
                // seen yet is at its target.
                let opacity = match fade {
                    crate::sliverfx::Fade::Fixed(v) => *v,
                    crate::sliverfx::Fade::Animated { to, .. } => runtime.value_or(sid, *to),
                }
                .clamp(0.0, 1.0);
                let effect = Effect {
                    id: sid,
                    opacity,
                    barrier: ModalBarrier {
                        semantics: opacity < 0.001 && !semantics,
                        ..ModalBarrier::NONE
                    },
                    media: None,
                };
                self.lay_with(effect, f, out, walked, |this, out, walked| {
                    this.lay_sliver(inner, sid.child(0), c, cross_start, f, out, walked)
                })
            }
            SliverKind::IgnorePointer(ignoring, inner) => {
                let effect = Effect {
                    id: sid,
                    opacity: 1.0,
                    barrier: ModalBarrier {
                        pointer: *ignoring,
                        ..ModalBarrier::NONE
                    },
                    media: None,
                };
                self.lay_with(effect, f, out, walked, |this, out, walked| {
                    this.lay_sliver(inner, sid.child(0), c, cross_start, f, out, walked)
                })
            }
            // Out of the view: no extent, nothing drawn and nothing touched, as the reference's
            // offstage sliver has it; and here, as a box `Offstage` has it, not laid out.
            SliverKind::Offstage(true, _) => SliverGeometry::default(),
            SliverKind::Offstage(false, inner) => {
                self.lay_sliver(inner, sid.child(0), c, cross_start, f, out, walked)
            }
            SliverKind::Visibility(shown, inner) => match shown_piece(shown, inner, sid) {
                None => SliverGeometry::default(),
                // Hidden, keeping its extent: laid out, not drawn, and out of the input path
                // and the accessibility tree unless kept there.
                Some((piece, pid)) if !shown.visible && shown.maintain_size => {
                    let effect = Effect {
                        id: sid,
                        opacity: 1.0,
                        barrier: ModalBarrier {
                            paint: true,
                            pointer: !shown.maintain_interactivity,
                            semantics: !shown.maintain_semantics,
                            absorb: false,
                        },
                        media: None,
                    };
                    self.lay_with(effect, f, out, walked, |this, out, walked| {
                        this.lay_sliver(piece, pid, c, cross_start, f, out, walked)
                    })
                }
                Some((piece, pid)) => self.lay_sliver(piece, pid, c, cross_start, f, out, walked),
            },
            SliverKind::SafeArea(edges, minimum, inner) => {
                let (pad, surface) = safe_insets(*edges, *minimum);
                let effect = Effect {
                    id: sid,
                    opacity: 1.0,
                    barrier: ModalBarrier::NONE,
                    media: Some(surface),
                };
                self.lay_with(effect, f, out, walked, |this, out, walked| {
                    let _surface = surface.install();
                    this.lay_padded(
                        pad,
                        c,
                        cross_start,
                        f,
                        out,
                        walked,
                        |this, ic, cs, out, w| {
                            this.lay_sliver(inner, sid.child(0), ic, cs, f, out, w)
                        },
                    )
                })
            }
            SliverKind::FillViewport(fraction, pad_ends, list) => {
                let end = viewport_end_padding(*fraction, *pad_ends, c.viewport_main_extent);
                let pad = if across {
                    Insets::new(0.0, end, 0.0, end)
                } else {
                    Insets::new(end, 0.0, end, 0.0)
                };
                let extent = fraction * c.viewport_main_extent;
                self.lay_padded(
                    pad,
                    c,
                    cross_start,
                    f,
                    out,
                    walked,
                    |this, ic, cs, out, w| {
                        this.lay_list(list, Some(extent), sid, ic, cs, f, out, w)
                    },
                )
            }
            SliverKind::Prototype(prototype, list) => {
                let extent =
                    self.prototype_extent(prototype.as_ref(), sid, across, (cross, f.main_extent));
                self.lay_list(
                    list,
                    Some(extent),
                    sid.child(0),
                    c,
                    cross_start,
                    f,
                    out,
                    walked,
                )
            }
        }
    }

    /// Lays a piece out with `lay`, and has the children it placed walked under `effect`,
    /// as one group.
    fn lay_with(
        &mut self,
        effect: Effect,
        f: &Frame,
        out: &mut Vec<Placed<'a, Msg>>,
        walked: &mut Walked<'a, Msg>,
        lay: impl FnOnce(&mut Self, &mut Vec<Placed<'a, Msg>>, &mut Walked<'a, Msg>) -> SliverGeometry,
    ) -> SliverGeometry {
        let first = out.len();
        let geometry = lay(self, out, walked);
        let idle = effect.opacity >= 0.999 && effect.barrier.is_none() && effect.media.is_none();
        if out.len() > first && !idle {
            let index = {
                let mut effects = f.effects.borrow_mut();
                effects.push(effect);
                effects.len() - 1
            };
            for placed in &mut out[first..] {
                placed.groups.insert(0, index);
            }
        }
        geometry
    }

    /// Lays a piece out with `lay` inside `pad`: told it starts that much later and is that
    /// much narrower, and placed after the room in front of it.
    #[allow(clippy::too_many_arguments)]
    fn lay_padded(
        &mut self,
        pad: Insets,
        c: &SliverConstraints,
        cross_start: f32,
        f: &Frame,
        out: &mut Vec<Placed<'a, Msg>>,
        walked: &mut Walked<'a, Msg>,
        lay: impl FnOnce(
            &mut Self,
            &SliverConstraints,
            f32,
            &mut Vec<Placed<'a, Msg>>,
            &mut Walked<'a, Msg>,
        ) -> SliverGeometry,
    ) -> SliverGeometry {
        let (before, after, cross_before, cross_after) = if f.across {
            (pad.left, pad.right, pad.top, pad.bottom)
        } else {
            (pad.top, pad.bottom, pad.left, pad.right)
        };
        let inner_c = padded_constraints(c, before, cross_before + cross_after);
        let first = out.len();
        let child = lay(self, &inner_c, cross_start + cross_before, out, walked);
        let before_paint = paint_offset(c, 0.0, before);
        for placed in &mut out[first..] {
            placed.main += before_paint;
        }
        padded_geometry(c, before, after, child)
    }

    /// Lays a list out, each item `item_extent` long along the scroll when that is given,
    /// as long as it measures otherwise.
    #[allow(clippy::too_many_arguments)]
    fn lay_list(
        &mut self,
        list: &'a SliverList<Msg>,
        item_extent: Option<f32>,
        sid: WidgetId,
        c: &SliverConstraints,
        cross_start: f32,
        f: &Frame,
        out: &mut Vec<Placed<'a, Msg>>,
        walked: &mut Walked<'a, Msg>,
    ) -> SliverGeometry {
        let across = f.across;
        let so = c.scroll_offset;
        let cross = c.cross_axis_extent;
        let runtime: &'a Runtime = self.runtime;
        let lo = so - c.cache_before;
        let hi = so + c.remaining_cache_extent;
        let mut rows = Vec::new();
        let geometry = match item_extent {
            Some(extent) => {
                for i in fixed_window(list.count, extent, lo, hi) {
                    let (item, row, rects) =
                        self.list_item(list, sid, i, exactly(across, extent, cross));
                    if let Some(row) = row {
                        rows.push(crate::list::KeptRow {
                            row,
                            key: item.key(),
                            index: i,
                        });
                    }
                    out.push(Placed {
                        widget: item,
                        id: row.unwrap_or_else(|| child_id(sid, i, item)),
                        rects,
                        main: i as f32 * extent - so,
                        cross: cross_start,
                        row: row.is_some(),
                        raised: false,
                        nest: false,
                        groups: Vec::new(),
                    });
                }
                box_geometry(c, list.count as f32 * extent)
            }
            None => {
                let mut known = runtime
                    .item_extents
                    .borrow_mut()
                    .remove(&sid)
                    .unwrap_or_default();
                known.fit(list.count);
                let guess = known.estimate(list.estimate);
                let (mut i, mut start) = known.first_at(lo.max(0.0), guess);
                let mut changed = false;
                while i < list.count && start < hi {
                    let (item, row, rects) =
                        self.list_item(list, sid, i, natural(across, cross, f.main_extent));
                    let length = main_of(across, rects.first());
                    changed |= known.measure(i, length);
                    if let Some(row) = row {
                        rows.push(crate::list::KeptRow {
                            row,
                            key: item.key(),
                            index: i,
                        });
                    }
                    out.push(Placed {
                        widget: item,
                        id: row.unwrap_or_else(|| child_id(sid, i, item)),
                        rects,
                        main: start - so,
                        cross: cross_start,
                        row: row.is_some(),
                        raised: false,
                        nest: false,
                        groups: Vec::new(),
                    });
                    start += length;
                    i += 1;
                }
                let total = known.total(known.estimate(list.estimate));
                runtime.item_extents.borrow_mut().insert(sid, known);
                if changed {
                    // Measured something new: the extent the offset was kept inside
                    // of was a guess, and the next frame has the measurement.
                    self.wants_animation = true;
                }
                box_geometry(c, total)
            }
        };
        // The row a reorder carries is built even out of view (milestone 999): a row
        // carried past the edge scrolls its own place out of the window, and the drop asks
        // that row what the move means. Kept, not placed: nothing of it is drawn or hit.
        if let (ListItems::Built(build), Some((carried, from))) =
            (&list.items, runtime.carried_row.get())
        {
            if from < list.count && !rows.iter().any(|row| row.row == carried) {
                let item = build(from);
                let row = child_id(sid, from, item.as_ref());
                if row == carried {
                    let _row = runtime.states.enter_row(row, true);
                    build_deferred_at(item.as_ref(), row, &self.theme, runtime);
                    self.keep(item, row);
                }
            }
        }
        if matches!(list.items, ListItems::Built(_)) {
            walked.push((sid, list, rows));
        }
        geometry
    }

    /// Lays a [`SliverMainAxisGroup`](crate::SliverMainAxisGroup) out
    /// (`sliver_group.dart:288`): each piece after the last, told how far into it the view
    /// has scrolled and what the pieces before it paint over; then whatever paints past the
    /// group's end pulled back inside it, so that a pinned header leaves with its group.
    #[allow(clippy::too_many_arguments)]
    fn lay_main_group(
        &mut self,
        children: &'a [Sliver<Msg>],
        sid: WidgetId,
        c: &SliverConstraints,
        cross_start: f32,
        f: &Frame,
        out: &mut Vec<Placed<'a, Msg>>,
        walked: &mut Walked<'a, Msg>,
    ) -> SliverGeometry {
        let mut scroll = 0.0;
        let mut layout = 0.0;
        let mut paint = c.overlap;
        let mut held_total = 0.0;
        // Each piece's placed children, where its paint ends, and whether it holds room.
        let mut spans = Vec::with_capacity(children.len());
        for (i, child) in children.iter().enumerate() {
            let before = paint_offset(c, 0.0, scroll);
            let so = (c.scroll_offset - scroll).max(0.0);
            // The built window, in the piece's own coordinates.
            let lo = c.scroll_offset - c.cache_before - scroll;
            let hi = c.scroll_offset + c.remaining_cache_extent - scroll;
            let child_c = SliverConstraints {
                scroll_offset: so,
                overlap: (paint - before).max(0.0),
                remaining_paint_extent: (c.remaining_paint_extent - before).max(0.0),
                viewport_main_extent: c.viewport_main_extent,
                cross_axis_extent: c.cross_axis_extent,
                preceding_scroll_extent: c.preceding_scroll_extent + scroll,
                cache_before: (so - lo.max(0.0)).max(0.0),
                remaining_cache_extent: (hi - so).max(0.0),
            };
            let first = out.len();
            let geometry =
                self.lay_sliver(child, sid.child(i), &child_c, cross_start, f, out, walked);
            let at = layout + geometry.paint_origin;
            for placed in &mut out[first..] {
                placed.main += at;
            }
            let held = obstruction(child, &self.theme);
            spans.push((first..out.len(), at + geometry.paint_extent, held > 0.0));
            scroll += geometry.scroll_extent;
            layout += geometry.layout_extent;
            held_total += held;
            paint = f32::max(paint, at + geometry.paint_extent);
        }
        let remaining = (scroll - c.scroll_offset).max(0.0);
        if paint > remaining {
            let pinned_overflow = held_total > remaining - c.overlap;
            let correction = paint - remaining;
            paint = remaining;
            for (range, end, pinned) in spans {
                if end > remaining || (pinned_overflow && pinned) {
                    for placed in &mut out[range] {
                        placed.main -= correction;
                    }
                }
            }
        }
        let painted = paint.clamp(0.0, c.remaining_paint_extent.max(0.0));
        SliverGeometry {
            scroll_extent: scroll,
            paint_extent: painted,
            paint_origin: 0.0,
            layout_extent: painted,
        }
    }

    /// Lays a [`SliverCrossAxisGroup`](crate::SliverCrossAxisGroup) out
    /// (`sliver_group.dart:55`): the cross extent shared out, each piece laid out in its
    /// share under the group's own scroll, the group as long as its longest piece, and a
    /// piece that would paint past the group's end pulled back inside it.
    #[allow(clippy::too_many_arguments)]
    fn lay_cross_group(
        &mut self,
        children: &'a [Sliver<Msg>],
        sid: WidgetId,
        c: &SliverConstraints,
        cross_start: f32,
        f: &Frame,
        out: &mut Vec<Placed<'a, Msg>>,
        walked: &mut Walked<'a, Msg>,
    ) -> SliverGeometry {
        let cross = c.cross_axis_extent;
        let shares = cross_shares(children, cross);
        let mut along = 0.0;
        let mut laid = Vec::with_capacity(children.len());
        let mut group = SliverGeometry::default();
        for (i, child) in children.iter().enumerate() {
            let width = shares[i];
            // Down the screen the pieces follow the reading direction.
            let at = if !f.across && f.rtl {
                cross - along - width
            } else {
                along
            };
            let child_c = SliverConstraints {
                cross_axis_extent: width,
                ..*c
            };
            let first = out.len();
            let geometry = self.lay_sliver(
                child,
                sid.child(i),
                &child_c,
                cross_start + at,
                f,
                out,
                walked,
            );
            if group.scroll_extent < geometry.scroll_extent {
                group = geometry;
            }
            laid.push((first..out.len(), geometry));
            along += width;
        }
        let remaining = group.scroll_extent - c.scroll_offset;
        for (range, geometry) in laid {
            let correction = (geometry.paint_extent - remaining).max(0.0);
            let shift = geometry.paint_origin - group.paint_origin - correction;
            for placed in &mut out[range] {
                placed.main += shift;
            }
        }
        group
    }

    /// Moves `offset` by what the view's refresh controls took or let go of since the last
    /// frame (milestone 993), and has the region's own offset moved by as much at the next:
    /// the reference's scroll offset correction, so that nothing on screen jumps when a
    /// control starts or stops holding room. A control that lets its room go leaves the view
    /// past its start, and it springs back from there: that is the gap closing.
    fn compensate_refresh_controls(
        &mut self,
        view: &'a CustomScrollView<Msg>,
        id: WidgetId,
        across: bool,
        mut offset: f32,
    ) -> f32 {
        for (i, sliver) in view.slivers.iter().enumerate() {
            let SliverKind::Refresh(control) = &sliver.kind else {
                continue;
            };
            let mut machines = self.runtime.refresh_controls.borrow_mut();
            let m = machines.entry(id.child(i)).or_default();
            let wanted = m.layout_extent(control.extent);
            let delta = wanted - m.compensation;
            if delta == 0.0 {
                continue;
            }
            m.compensation = wanted;
            offset += delta;
            let shift = if across { (delta, 0.0) } else { (0.0, delta) };
            self.runtime
                .scroll_corrections
                .borrow_mut()
                .push((id, shift));
            if delta < 0.0 {
                self.runtime.spring_back.borrow_mut().push(id);
            }
            self.wants_animation = true;
        }
        offset
    }

    /// Lays a refresh control out (`refresh.dart:110`): it holds the room it was last
    /// corrected for, and paints over that and the gap the pull opened in front of it.
    fn lay_refresh(
        &mut self,
        control: &'a crate::cupertinorefresh::CupertinoSliverRefreshControl<Msg>,
        sid: WidgetId,
        c: &SliverConstraints,
        cross_start: f32,
        f: &Frame,
        out: &mut Vec<Placed<'a, Msg>>,
    ) -> SliverGeometry {
        let runtime: &'a Runtime = self.runtime;
        let so = c.scroll_offset;
        let overscrolled = (-c.overlap).max(0.0);
        let (layout, mode, ask, waiting) = {
            let mut machines = runtime.refresh_controls.borrow_mut();
            let m = machines.entry(sid).or_default();
            let layout = m.compensation;
            let ask = m.step(
                layout + overscrolled,
                control.trigger,
                control.extent,
                control.message.is_some(),
                control.refreshing,
                runtime.time,
            );
            (layout, m.mode, ask, m.asked_at.is_some())
        };
        if ask {
            if let Some(message) = &control.message {
                self.refresh_requests.push(message.clone());
            }
        }
        // Until the application has had the message, its flag does not answer it: a later
        // frame has to look again.
        if waiting {
            self.wants_animation = true;
        }
        let box_extent = layout + overscrolled;
        if box_extent <= 0.0 && layout <= 0.0 {
            return SliverGeometry::default();
        }
        if let Some(build) = &control.build {
            let built = build(crate::cupertinorefresh::RefreshControlState {
                mode,
                pulled_extent: box_extent,
                trigger_distance: control.trigger,
                indicator_extent: control.extent,
            });
            let cid = sid.child(0);
            build_deferred_at(built.as_ref(), cid, &self.theme, runtime);
            let rects = self.cached_rects(
                cid,
                built.as_ref(),
                exactly(f.across, box_extent, c.cross_axis_extent),
            );
            out.push(Placed {
                widget: self.keep(built, cid),
                id: cid,
                rects,
                main: 0.0,
                cross: cross_start,
                row: false,
                raised: false,
                nest: false,
                groups: Vec::new(),
            });
        }
        SliverGeometry {
            scroll_extent: layout,
            paint_origin: -overscrolled - so,
            paint_extent: (box_extent.max(layout) - so).max(0.0),
            layout_extent: (layout - so).max(0.0),
        }
    }

    /// Item `i` of `list`, built (or borrowed, for a list of given children) and laid out
    /// under `constraints`; the row identity when it was built on demand.
    fn list_item(
        &mut self,
        list: &'a SliverList<Msg>,
        sid: WidgetId,
        i: usize,
        constraints: Constraints,
    ) -> (&'a dyn Widget<Msg>, Option<WidgetId>, Vec<Rect>) {
        let runtime: &'a Runtime = self.runtime;
        match &list.items {
            ListItems::Built(build) => {
                let item = build(i);
                let row = child_id(sid, i, item.as_ref());
                let rects = {
                    let _row = runtime.states.enter_row(row, true);
                    build_deferred_at(item.as_ref(), row, &self.theme, runtime);
                    self.cached_rects(row, item.as_ref(), constraints)
                };
                (self.keep(item, row), Some(row), rects)
            }
            ListItems::Owned(children) => {
                let item = children[i].as_ref();
                let id = child_id(sid, i, item);
                build_deferred_at(item, id, &self.theme, runtime);
                let rects = self.cached_rects(id, item, constraints);
                (item, None, rects)
            }
        }
    }
}

/// What the pinned headers among `slivers` keep of the viewport once collapsed: the sum of
/// their smallest extents.
fn pinned_extent<Msg>(slivers: &[Sliver<Msg>], theme: &crate::theme::Theme) -> f32 {
    slivers
        .iter()
        .map(|sliver| obstruction(sliver, theme))
        .sum()
}

/// What `sliver` keeps of the viewport once scrolled past: a pinned header's smallest
/// extent, the sum along a group, the longest across one (the reference's
/// `maxScrollObstructionExtent`).
fn obstruction<Msg>(sliver: &Sliver<Msg>, theme: &crate::theme::Theme) -> f32 {
    match &sliver.kind {
        SliverKind::Header(header) if header.pinned => (header.extents)(theme).0,
        SliverKind::Padding(_, inner)
        | SliverKind::Decorated(_, _, inner)
        | SliverKind::CrossExpanded(_, inner)
        | SliverKind::ConstrainedCross(_, inner)
        | SliverKind::Fade(_, _, inner)
        | SliverKind::IgnorePointer(_, inner)
        | SliverKind::Offstage(false, inner)
        | SliverKind::SafeArea(_, _, inner) => obstruction(inner, theme),
        SliverKind::Visibility(shown, inner) => {
            shown_piece(shown, inner, WidgetId::ROOT).map_or(0.0, |(s, _)| obstruction(s, theme))
        }
        SliverKind::MainGroup(children) => children.iter().map(|s| obstruction(s, theme)).sum(),
        SliverKind::CrossGroup(children) => children
            .iter()
            .map(|s| obstruction(s, theme))
            .fold(0.0, f32::max),
        _ => 0.0,
    }
}

/// The piece a [`SliverVisibility`](crate::SliverVisibility) lays out, and its id: its own
/// while shown or keeping its extent, its replacement while hidden, nothing when it has
/// none.
fn shown_piece<'s, Msg>(
    shown: &'s crate::sliverfx::Shown<Msg>,
    inner: &'s Sliver<Msg>,
    sid: WidgetId,
) -> Option<(&'s Sliver<Msg>, WidgetId)> {
    if shown.visible || shown.maintain_size {
        Some((inner, sid.child(0)))
    } else {
        shown.replacement.as_ref().map(|r| (r, sid.child(1)))
    }
}

/// The room a [`SliverSafeArea`](crate::SliverSafeArea) leaves (`safe_area.dart:208`): on
/// each edge it keeps clear, the greater of what the screen takes and the minimum; on the
/// others, the minimum. And the surface its pieces are told, those edges taken care of.
fn safe_insets(edges: crate::Edges, minimum: Insets) -> (Insets, crate::MediaQuery) {
    let surface = crate::MediaQuery::of();
    let taken = surface.padding;
    let side = |on: bool, taken: f32, least: f32| if on { taken.max(least) } else { least };
    (
        Insets::new(
            side(edges.top, taken.top, minimum.top),
            side(edges.right, taken.right, minimum.right),
            side(edges.bottom, taken.bottom, minimum.bottom),
            side(edges.left, taken.left, minimum.left),
        ),
        surface.remove_padding(edges),
    )
}

/// The room in front of a [`SliverFillViewport`](crate::SliverFillViewport)'s first item,
/// and after its last, that centres them (`sliver_fill.dart:74`): half of what an item
/// leaves of the viewport, when it leaves any and the ends are padded.
fn viewport_end_padding(fraction: f32, pad_ends: bool, main_extent: f32) -> f32 {
    if pad_ends {
        ((1.0 - fraction) / 2.0).clamp(0.0, 0.5) * main_extent
    } else {
        0.0
    }
}

/// How a cross-axis group shares `cross` out (`sliver_group.dart:61`): a constrained piece
/// takes its width first, up to what is left, and the rest goes to the others by flex.
pub(crate) fn cross_shares<Msg>(children: &[Sliver<Msg>], cross: f32) -> Vec<f32> {
    let flex = |sliver: &Sliver<Msg>| match &sliver.kind {
        SliverKind::ConstrainedCross(..) => 0,
        SliverKind::CrossExpanded(flex, _) => *flex,
        _ => 1,
    };
    let mut remaining = cross.max(0.0);
    let mut total = 0;
    let mut shares: Vec<f32> = children
        .iter()
        .map(|sliver| match &sliver.kind {
            SliverKind::ConstrainedCross(max, _) => {
                let width = max.min(remaining);
                remaining = (remaining - width).max(0.0);
                width
            }
            _ => {
                total += flex(sliver);
                0.0
            }
        })
        .collect();
    let per = if total > 0 {
        remaining / total as f32
    } else {
        0.0
    };
    for (share, sliver) in shares.iter_mut().zip(children) {
        let flex = flex(sliver);
        if flex > 0 {
            *share = per * flex as f32;
        }
    }
    shares
}
