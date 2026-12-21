// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! [`ListView`]: a **virtualised** list — only the **visible** items are built, laid
//! out and painted. Essential for large lists (thousands of rows): the per-frame
//! cost is proportional to the visible items, not to the total.
//!
//! Contract: a **fixed** item extent along the axis the list runs — down the screen by
//! default, across it with [`ListView::axis`] — or, with [`ListView::builder`], rows of
//! **any** extent, each measured as it comes into view (milestone 716). Items are built
//! on demand by an `index → widget` closure: a row out of view is not built, and what
//! its components keep is let go unless the row asks to be kept
//! ([`ListView::keep_alive`], milestone 748). A row is identified by its index, or by its
//! key when it has one, so that its state follows it when items move.

use frus_core::{Insets, Rect, Scene};
use frus_layout::{Dimension, Style};

use crate::interaction::Status;
use crate::physics::ScrollPhysics;
use crate::scroll::Axis;
use crate::theme::Theme;
use crate::widget::Widget;

/// The description of a virtualised list, exposed to the render driver.
pub struct VirtualList<'a, Msg = crate::callback::Callback> {
    /// Total number of items.
    pub count: usize,
    /// The (logical) extent of one item **along the axis the list scrolls**: its
    /// height down a vertical list, its width across a horizontal one.
    pub item_extent: f32,
    /// Which way the list runs.
    pub axis: Axis,
    /// Builds one item per index.
    pub build: &'a dyn Fn(usize) -> Box<dyn Widget<Msg>>,
    /// Whether each item is as long as it needs to be, rather than `item_extent` long.
    /// `item_extent` is then only the guess for the items nobody has measured yet.
    pub variable: bool,
    /// Whether a row out of view keeps its state unless it says otherwise; see
    /// [`ListView::keep_alive`].
    pub keep_alive: bool,
    /// Where the row with a key is now, if it is still in the list; see
    /// [`ListView::find_child_index`].
    pub find_child_index: Option<&'a dyn Fn(crate::ChildKey) -> Option<usize>>,
    /// Whether the rows in view stay where they are when items arrive before them; see
    /// [`ListView::hold_position`].
    pub hold_position: bool,
    /// The key of every row, in order, when the list knows them without building any: a list
    /// whose items come and go anywhere in it ([`ListView::presence`]) follows its rows by
    /// them, where [`hold_position`](Self::hold_position) alone takes changes to happen at
    /// the start.
    pub row_keys: Option<std::rc::Rc<[u64]>>,
    /// What each item says without being built; see [`ListView::item_text`].
    pub item_text: Option<&'a std::rc::Rc<dyn Fn(usize) -> String>>,
    /// Whether the rows' focus stops take the keys a desktop list does; see
    /// [`ListView::keyboard_navigation`].
    pub navigation: bool,
}

/// A row a list keeps alive while it is out of view (milestone 748): its identity, the key
/// it was built with, and the index it was last at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct KeptRow {
    pub(crate) row: crate::interaction::WidgetId,
    pub(crate) key: Option<u64>,
    pub(crate) index: usize,
}

/// What the frame that laid a list out knows of its shape: enough to say where item `n`
/// is, which a [`ScrollTo::index`](crate::ScrollTo::index) asks (milestone 719).
#[derive(Clone, Copy, Debug)]
pub struct ListShape {
    /// The room before the first item, along the list.
    pub lead: f32,
    /// The extent of one item; for a list of items of any extent, the guess.
    pub item_extent: f32,
    /// How many items.
    pub count: usize,
    /// Whether the items are each as long as they need, measured in `ItemExtents`.
    pub variable: bool,
    /// Whether the list runs across.
    pub across: bool,
    /// The window's extent along the list.
    pub window: f32,
    /// The largest offset the list rests at, as the frame reckoned it.
    pub max: f32,
}

impl ListShape {
    /// Where item `index` puts the list's offset, `align` along the window, from what is
    /// known of the items now: their extents in `known` for a list of any extent.
    pub(crate) fn offset_of(&self, index: usize, align: f32, known: Option<&ItemExtents>) -> f32 {
        let index = index.min(self.count.saturating_sub(1));
        let (start, length) = match known.filter(|_| self.variable) {
            Some(known) => {
                let guess = known.estimate(self.item_extent);
                (known.start_of(index, guess), known.extent_or(index, guess))
            }
            None => (index as f32 * self.item_extent, self.item_extent),
        };
        (self.lead + start - align * (self.window - length)).clamp(0.0, self.max.max(0.0))
    }
}

/// What a list of items of any extent knows of them: the extent of each one it has laid
/// out, kept from one frame to the next, and a guess for the others (milestone 716).
///
/// An item is measured when it is first built, which is when it scrolls into view, so
/// the items above the window are the ones the reader came past: already known, and
/// the window does not jump while one scrolls.
#[derive(Clone, Debug, Default)]
pub struct ItemExtents {
    /// The extent of each item, `NaN` for one not measured yet.
    known: Vec<f32>,
    /// The first keyed row the last frame showed, for a list that holds its position
    /// (milestone 815).
    pub(crate) anchor: Option<RowAnchor>,
    /// The key of each item [`known`](Self::known) holds, for a list that tells them
    /// ([`VirtualList::row_keys`], milestone 984).
    keys: Option<std::rc::Rc<[u64]>>,
}

/// A row a list that [holds its position](ListView::hold_position) keeps in place: its key,
/// the index it was at and where it started along the list, the last time it was laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RowAnchor {
    pub(crate) key: u64,
    pub(crate) index: usize,
    pub(crate) start: f32,
}

/// What a list that holds its position found when its anchor row had moved (milestone 815):
/// the index it is at now, how many items arrived at the start (each unknown yet), and where
/// the row started before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AnchorMoved {
    pub(crate) index: usize,
    pub(crate) inserted: usize,
    pub(crate) was_start: f32,
}

impl ItemExtents {
    /// Fits the record to `count` items: new ones are unknown, gone ones forgotten.
    pub(crate) fn fit(&mut self, count: usize) {
        self.known.resize(count, f32::NAN);
    }

    /// The guess for an item not measured yet: the mean of those that are, or `fallback`
    /// before any is.
    pub(crate) fn estimate(&self, fallback: f32) -> f32 {
        let (sum, n) = self
            .known
            .iter()
            .filter(|e| !e.is_nan())
            .fold((0.0, 0usize), |(sum, n), e| (sum + e, n + 1));
        if n == 0 {
            fallback
        } else {
            sum / n as f32
        }
    }

    /// Item `i`'s extent, measured or guessed, or the guess past the last item.
    pub(crate) fn extent_or(&self, i: usize, estimate: f32) -> f32 {
        if i < self.known.len() {
            self.extent(i, estimate)
        } else {
            estimate
        }
    }

    /// Item `i`'s extent, measured or guessed.
    pub(crate) fn extent(&self, i: usize, estimate: f32) -> f32 {
        let known = self.known[i];
        if known.is_nan() {
            estimate
        } else {
            known
        }
    }

    /// `count` items end to end, measured or guessed from `fallback`, whether or not the
    /// record has been fitted to `count` yet (milestone 780).
    pub(crate) fn total_for(&self, count: usize, fallback: f32) -> f32 {
        let guess = self.estimate(fallback);
        (0..count).map(|i| self.extent_or(i, guess)).sum()
    }

    /// All of them, end to end.
    pub(crate) fn total(&self, estimate: f32) -> f32 {
        (0..self.known.len())
            .map(|i| self.extent(i, estimate))
            .sum()
    }

    /// Where item `i` starts, counting the ones before it measured or guessed.
    pub(crate) fn start_of(&self, i: usize, estimate: f32) -> f32 {
        (0..i.min(self.known.len()))
            .map(|j| self.extent(j, estimate))
            .sum()
    }

    /// The first item that reaches past `along`, and where it starts.
    pub(crate) fn first_at(&self, along: f32, estimate: f32) -> (usize, f32) {
        let mut start = 0.0;
        for i in 0..self.known.len() {
            let end = start + self.extent(i, estimate);
            if end > along {
                return (i, start);
            }
            start = end;
        }
        (self.known.len(), start)
    }

    /// **Follows the anchor row to its new index** (milestone 815): when items were added or
    /// removed before it, as many unknown extents are put at the start of the record, or
    /// taken from it, so that the extents measured stay with the rows they were measured
    /// on. Items that arrive before the rows in view are taken to arrive at the start — the
    /// newest message of a conversation, the newest post of a feed. `None` when the anchor
    /// has not moved, or cannot be found.
    pub(crate) fn follow_anchor(
        &mut self,
        find: Option<&dyn Fn(crate::ChildKey) -> Option<usize>>,
    ) -> Option<AnchorMoved> {
        let anchor = self.anchor.take()?;
        let now = find?(crate::ChildKey(anchor.key))?;
        if now == anchor.index {
            return None;
        }
        let inserted = now.saturating_sub(anchor.index);
        if inserted > 0 {
            self.known
                .splice(0..0, std::iter::repeat_n(f32::NAN, inserted));
        } else {
            let removed = (anchor.index - now).min(self.known.len());
            self.known.drain(0..removed);
        }
        Some(AnchorMoved {
            index: now,
            inserted,
            was_start: anchor.start,
        })
    }

    /// Follows the rows to where `keys` has them now (milestone 984): each keeps its extent
    /// under its key wherever it went, a row that arrived is unknown, one that went is
    /// forgotten; then where the row the last frame showed first is now. `None` when the rows
    /// are the ones they were, or that row has gone.
    ///
    /// Unlike [`follow_anchor`](Self::follow_anchor) it takes nothing to happen at the start:
    /// a row may arrive or go anywhere above the window, any number of them in one frame.
    pub(crate) fn follow_keys(&mut self, keys: &std::rc::Rc<[u64]>) -> Option<AnchorMoved> {
        let anchor = self.anchor.take();
        let was = self.keys.replace(keys.clone())?;
        if std::rc::Rc::ptr_eq(&was, keys) || *was == **keys {
            return None;
        }
        let kept: std::collections::HashMap<u64, f32> = was
            .iter()
            .zip(&self.known)
            .filter(|(_, extent)| !extent.is_nan())
            .map(|(key, extent)| (*key, *extent))
            .collect();
        self.known = keys
            .iter()
            .map(|key| kept.get(key).copied().unwrap_or(f32::NAN))
            .collect();
        let anchor = anchor?;
        let index = keys.iter().position(|key| *key == anchor.key)?;
        Some(AnchorMoved {
            index,
            inserted: 0,
            was_start: anchor.start,
        })
    }

    /// Records item `i`'s extent; whether it differs from what the frame assumed.
    pub(crate) fn measure(&mut self, i: usize, extent: f32) -> bool {
        let before = self.known[i];
        self.known[i] = extent;
        before.is_nan() || (before - extent).abs() > 0.5
    }
}

/// A virtualised list with a fixed item extent.
pub struct ListView<Msg = crate::callback::Callback> {
    count: usize,
    item_extent: f32,
    axis: Axis,
    width: Dimension,
    height: Dimension,
    /// Whether the width and the height were given; an axis that was not takes the room on
    /// offer, as the reference's does (milestone 590).
    sized: (bool, bool),
    flex_grow: f32,
    physics: Option<ScrollPhysics>,
    /// What a finger dragging it does to the focus; `None` follows the scroll behaviour.
    keyboard_dismiss: Option<crate::KeyboardDismissBehavior>,
    /// Whether it is the page's primary scroll view; see [`ListView::primary`].
    primary: Option<bool>,
    reverse: bool,
    /// Room around the items, inside the viewport; see [`ListView::padding`].
    padding: Insets,
    /// The room kept for the system's bars; see [`ListView::safe_area`].
    safe: crate::scroll::SafeEnds,
    /// Told where this list is whenever it moves; see [`ListView::on_scroll`].
    on_scroll: Option<Box<dyn Fn(crate::ScrollPosition) -> Msg>>,
    /// How far it must move before it says so again; see [`ListView::notify_every`].
    grain: f32,
    build: Box<dyn Fn(usize) -> Box<dyn Widget<Msg>>>,
    /// Each item as long as it needs; `item_extent` the guess for those not seen yet.
    variable: bool,
    /// Where the offset is kept for restoration; see [`ListView::restoration_id`].
    restoration: Option<Vec<String>>,
    /// The restoration scopes the rows are built in: below the list's own, a scope per row,
    /// `key <hex>` for a row with a key and `row <index>` for one without (milestones 753
    /// and 762).
    rows_scope: std::rc::Rc<crate::restoration::ItemScopes>,
    /// Whether rows out of view keep their state by default; see [`ListView::keep_alive`].
    keep_alive: bool,
    /// See [`ListView::find_child_index`].
    find_child_index: Option<Box<dyn Fn(crate::ChildKey) -> Option<usize>>>,
    /// See [`ListView::hold_position`].
    hold_position: bool,
    /// A report that may decline to be one: what a widget built on a list (a conversation)
    /// says only when something it cares about changed (milestone 815).
    scroll_filter: Option<ScrollFilter<Msg>>,
    /// A request to glide back to the start, by generation: each new number is one request
    /// (milestone 815).
    to_start: Option<u32>,
    /// What each item says without being built; see [`ListView::item_text`].
    item_text: Option<std::rc::Rc<dyn Fn(usize) -> String>>,
    /// Whether a reader is told it is a list; see [`ListView::semantic_list`].
    semantic_list: bool,
    /// See [`ListView::keyboard_navigation`].
    navigation: bool,
    /// The rows of a list whose items come and go; see [`ListView::presence`].
    presence: Option<std::rc::Rc<crate::presence::PresenceRows<Msg>>>,
}

/// A scroll report that may say nothing.
pub(crate) type ScrollFilter<Msg> = Box<dyn Fn(crate::ScrollPosition) -> Option<Msg>>;

impl<Msg> ListView<Msg> {
    /// Creates a list of `count` items of extent `item_extent`, each item being
    /// built on demand by `build(index)`.
    ///
    /// The extent is measured **along the axis the list scrolls** — a height by
    /// default, a width once [`ListView::axis`] says so. The cross axis is handed to
    /// the item whole.
    pub fn new<W: Widget<Msg> + 'static>(
        count: usize,
        item_extent: f32,
        build: impl Fn(usize) -> W + 'static,
    ) -> Self {
        let rows_scope = crate::restoration::ItemScopes::here("row");
        let rows = rows_scope.clone();
        Self {
            count,
            item_extent,
            axis: Axis::Vertical,
            width: Dimension::Auto,
            height: Dimension::Length(200.0),
            sized: (false, false),
            flex_grow: 0.0,
            physics: None,
            keyboard_dismiss: None,
            primary: None,
            reverse: false,
            padding: Insets::ZERO,
            safe: crate::scroll::SafeEnds::default(),
            on_scroll: None,
            grain: 0.0,
            build: Box::new(move |index| {
                // A row is built during the layout, after the page's build has returned:
                // it is put back in the scope the list was made in, in a bucket of its own,
                // named by its key when it has one.
                rows.build(index, || Box::new(build(index)) as Box<dyn Widget<Msg>>)
            }),
            variable: false,
            restoration: None,
            rows_scope,
            keep_alive: false,
            find_child_index: None,
            hold_position: false,
            scroll_filter: None,
            to_start: None,
            item_text: None,
            semantic_list: true,
            navigation: false,
            presence: None,
        }
    }

    /// **Keeps the rows in view where they are when items arrive before them** (milestone
    /// 815) — unless the list rests at its start, where the new items come into view.
    ///
    /// A conversation built [from the far end](Self::reverse), with index 0 the newest
    /// message, rests at its start while the reader follows it, and each new message comes
    /// in at the bottom. A reader who scrolled up to read something older is not resting
    /// there, and without this every message arriving would push what they read up by its
    /// own height. With it the list moves its offset by what arrived — measured, not
    /// guessed — and the rows stay put.
    ///
    /// It needs to know which row is which: rows with a key ([`keyed`](crate::keyed)) and a
    /// [`find_child_index`](Self::find_child_index). Items are taken to arrive at the start
    /// of the list; items removed before the rows in view are taken from it too.
    pub fn hold_position(mut self, hold: bool) -> Self {
        self.hold_position = hold;
        self
    }

    /// A report that may decline to be one (milestone 815): `on_scroll` is asked with each
    /// position and sends what it answers.
    pub(crate) fn scroll_filter(
        mut self,
        report: impl Fn(crate::ScrollPosition) -> Option<Msg> + 'static,
    ) -> Self {
        self.scroll_filter = Some(Box::new(report));
        self
    }

    /// The key of the row at each index, told before it is built (milestone 855): a list whose
    /// owner knows its rows' keys builds a keyed row once rather than twice the first time it
    /// shows, which is what learning the key by building it costs.
    pub(crate) fn item_keys(self, keys: impl Fn(usize) -> Option<u64> + 'static) -> Self {
        self.rows_scope.set_known_keys(std::rc::Rc::new(keys));
        self
    }

    /// Glides back to the start each time `generation` changes (milestone 815). The first
    /// generation the list is built with is where it starts counting, not a request.
    pub(crate) fn back_to_start_on(mut self, generation: u32) -> Self {
        self.to_start = Some(generation);
        self
    }

    /// A virtualised list of `count` items **of any extent**, built on demand by
    /// `build(index)` — a feed of posts of different lengths, a chat, search results
    /// with and without a picture.
    ///
    /// Each item is laid out at its natural extent along the list, the whole width of the
    /// list across it. Only the items in view are built, as with [`ListView::new`]; an
    /// item's extent is measured the first time it is built and kept, and the ones not
    /// seen yet are counted at the mean of those that were (or at
    /// [`ListView::estimated_extent`] before any was), which is what the scrollbar and
    /// the end of the list are reckoned from.
    ///
    /// ```
    /// use frus_widgets::{ListView, Text};
    ///
    /// let posts = vec!["Short.".to_string(), "A longer post, ".repeat(20)];
    /// let feed: ListView = ListView::builder(posts.len(), move |i| Text::new(posts[i].clone()).wrap());
    /// ```
    pub fn builder<W: Widget<Msg> + 'static>(
        count: usize,
        build: impl Fn(usize) -> W + 'static,
    ) -> Self {
        let mut list = Self::new(count, 56.0, build);
        list.variable = true;
        list
    }

    /// A virtualised list of `count` items with a **separator between each pair** — a divider
    /// between rows, a gap, a date header. `item(i)` builds the item at `i`; `separator(i)`
    /// builds the separator that follows item `i` (so `i` runs `0..count-1`). Both are built on
    /// demand, like [`ListView::builder`], and both may vary in extent.
    ///
    /// There is no trailing separator after the last item, and none before the first — a list of
    /// `count` items has `count - 1` separators, exactly as the reference's `ListView.separated`.
    /// An empty list builds nothing.
    ///
    /// ```
    /// use frus_widgets::{Divider, ListView, Text};
    ///
    /// let items = vec!["Alpha".to_string(), "Beta".to_string(), "Gamma".to_string()];
    /// let list: ListView = ListView::separated(
    ///     items.len(),
    ///     move |i| Text::new(items[i].clone()),
    ///     |_| Divider::new(),
    /// );
    /// ```
    pub fn separated<I, S>(
        count: usize,
        item: impl Fn(usize) -> I + 'static,
        separator: impl Fn(usize) -> S + 'static,
    ) -> Self
    where
        Msg: 'static,
        I: Widget<Msg> + 'static,
        S: Widget<Msg> + 'static,
    {
        // `count` items interleaved with `count - 1` separators: index `2k` is item `k`, index
        // `2k+1` is the separator after item `k`. Built through `builder`, so only what is in
        // view is built and each entry's extent is measured as it appears.
        let total = if count == 0 { 0 } else { count * 2 - 1 };
        Self::builder(total, move |index| -> Box<dyn Widget<Msg>> {
            if index % 2 == 0 {
                Box::new(item(index / 2))
            } else {
                Box::new(separator(index / 2))
            }
        })
    }

    /// A virtualised list **whose items animate in and out** (milestone 983): an item removed
    /// from `items` plays its exit where it was, the rows under it closing up as it goes, and
    /// an item added plays its entrance. Only the rows in view are built, as with
    /// [`ListView::builder`], so a long list costs what is on screen.
    ///
    /// ```
    /// use frus_widgets::{ListView, Text};
    ///
    /// #[derive(Clone)]
    /// struct Task { id: u32, title: String }
    ///
    /// let tasks = vec![Task { id: 1, title: "Write".into() }, Task { id: 2, title: "Ship".into() }];
    /// let _list: ListView =
    ///     ListView::presence(tasks, |task| task.id, |task| Text::new(task.title.clone()));
    /// ```
    ///
    /// Items are told apart by their **key**, not their place, as in
    /// [`PresenceList`](crate::PresenceList), which is the same list unvirtualised: an item
    /// moved stays the same item, and an item is kept, by value, for as long as its exit
    /// lasts. By default a row fades and unfolds in on
    /// [`MotionPreset::StandardEnter`](crate::MotionPreset::StandardEnter) and fades and folds
    /// away on [`MotionPreset::StandardExit`](crate::MotionPreset::StandardExit);
    /// [`enter`](Self::enter), [`exit`](Self::exit), [`stagger`](Self::stagger) and
    /// [`appear`](Self::appear) change that. A row on its way out takes no input and is not
    /// announced. With the motion turned down, rows come and go at once.
    ///
    /// Each row is as long as it needs, and measured as it unfolds or folds. Put the room
    /// between rows inside them (a padding): a row folding away takes its own room with it.
    pub fn presence<T, K, W>(
        items: impl IntoIterator<Item = T>,
        key: impl Fn(&T) -> K,
        build: impl Fn(&T) -> W + 'static,
    ) -> Self
    where
        Msg: Clone + 'static,
        T: 'static,
        K: std::hash::Hash,
        W: Widget<Msg> + 'static,
    {
        let rows = std::rc::Rc::new(crate::presence::PresenceRows::new(items, key, build));
        let source = rows.clone();
        let mut list = Self::builder(rows.len(), move |index| source.row(index));
        // The list knows where each of its rows is, by the key it builds it with: a row kept
        // alive out of view, or holding the focus, follows its item and goes when the item
        // has finished leaving (milestone 985).
        let finder = rows.clone();
        list.find_child_index = Some(Box::new(move |key: crate::ChildKey| {
            finder.index_of(key.as_u64())
        }));
        list.presence = Some(rows);
        list
    }

    /// How a row arrives, for a list made by [`ListView::presence`]; ignored otherwise.
    pub fn enter(self, transition: crate::Transition) -> Self {
        if let Some(rows) = &self.presence {
            rows.set_enter(transition);
        }
        self
    }

    /// How a row leaves, for a list made by [`ListView::presence`]; ignored otherwise.
    pub fn exit(self, transition: crate::Transition) -> Self {
        if let Some(rows) = &self.presence {
            rows.set_exit(transition);
        }
        self
    }

    /// How long each row that arrives with others waits after the one before it, in seconds,
    /// for a list made by [`ListView::presence`]: a staggered entrance. `0` by default.
    pub fn stagger(self, seconds: f32) -> Self {
        if let Some(rows) = &self.presence {
            rows.set_stagger(seconds);
        }
        self
    }

    /// Whether the rows there the first time a [`ListView::presence`] is built play their
    /// entrance. `false` by default.
    pub fn appear(self, appear: bool) -> Self {
        if let Some(rows) = &self.presence {
            rows.set_appear(appear);
        }
        self
    }

    /// The extent to count an item at before any has been measured, for a list made by
    /// [`ListView::builder`]. 56 unless told; a guess close to the real rows keeps the
    /// scrollbar from changing its mind as they are measured.
    pub fn estimated_extent(mut self, extent: f32) -> Self {
        if self.variable {
            self.item_extent = extent;
        }
        self
    }

    /// Keeps how far the list is scrolled across the end of the process (milestone 753):
    /// when the application has restoration on, the offset is kept under `id` and a process
    /// the system started again opens the list where it was. `id` must be unique within its
    /// scope — the page, or a [`restoration_scope`](crate::restoration_scope).
    ///
    /// The rows are built in a restoration scope of their own — below this id when the list
    /// has one — so a field in a row is given a `restoration_id` that is unique within its
    /// row. What a row with a key ([`Keyed`](crate::Keyed), [`keyed`](crate::keyed),
    /// [`Component::with_key`](crate::Component::with_key)) keeps follows its key, so it
    /// comes back to the same item when the data is in another order after the restart;
    /// what a row without a key keeps follows its index.
    pub fn restoration_id(mut self, id: &str) -> Self {
        let path = crate::restoration::path_here(id);
        self.rows_scope.set_parent(std::rc::Rc::from(path.clone()));
        self.restoration = Some(path);
        self
    }

    /// Which way the list runs: down the screen (the default) or across it.
    ///
    /// A row of cards, a strip of thumbnails, a shelf of covers — all of them are this
    /// list turned on its side, and all of them want the same virtualisation, since a
    /// shelf of two hundred covers is as much work as a column of two hundred rows.
    ///
    /// A list virtualises along **one** axis: it knows where item `n` starts because
    /// every item is the same extent in that one direction. [`Axis::Both`] has no
    /// meaning here and is read as vertical; a surface that scrolls both ways is
    /// [`crate::SingleChildScrollView`], which does not virtualise and does not need to.
    ///
    /// The extent given to [`ListView::new`] follows the axis — a height down, a width
    /// across — and so does [`ListView::reverse`], which is why it is the same builder
    /// rather than two.
    pub fn axis(mut self, axis: Axis) -> Self {
        self.axis = axis;
        self
    }

    /// Builds **from the far end**: item 0 sits at the end the axis finishes at — the
    /// bottom of a vertical list, the trailing edge of a horizontal one — item 1 before
    /// it, and the list starts resting there.
    ///
    /// The other half of a conversation, and the half [`crate::SingleChildScrollView::reverse`] cannot
    /// give you: a scroll can anchor its content to the end, but only a list decides
    /// which end an *index* is. With index 0 the newest message, adding one keeps every
    /// other item exactly where it was — the view does not jump, and nothing has to be
    /// renumbered.
    pub fn reverse(mut self) -> Self {
        self.reverse = true;
        self
    }

    /// Insets the content, **inside** the viewport: the padding scrolls with what it
    /// surrounds rather than shrinking the window onto it.
    ///
    /// That is the whole distinction, and it is the reference's: a scroll area padded at
    /// the bottom has that room *at the end of its content*, reachable only by scrolling
    /// to it, which is what a floating button hovering over the last row needs. Room
    /// taken out of the viewport instead would sit there permanently and the last row
    /// would still slide under the button.
    ///
    /// Along the cross axis it simply insets the content, which stays the width of the
    /// viewport less the two sides.
    ///
    /// A **reversed** list keeps the sides where they look: the bottom inset is at the
    /// bottom, which is also the end the items start from, so it is the one the first
    /// item clears.
    ///
    /// ```
    /// # use frus_widgets::{Container, ListView};
    /// ListView::<()>::new(200, 56.0, |_| Container::<()>::new()).padding(16.0);
    /// ```
    ///
    /// Given, it replaces the room kept for the system's bars ([`safe_area`](Self::safe_area)).
    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = Insets::uniform(padding);
        self.safe.given = true;
        self
    }

    /// The same, one side at a time.
    pub fn padding_each(mut self, top: f32, right: f32, bottom: f32, left: f32) -> Self {
        self.padding = Insets::new(top, right, bottom, left);
        self.safe.given = true;
        self
    }

    /// **Whether its ends keep clear of the system's bars** (milestone 860); on by default.
    ///
    /// The application draws under the status bar and the navigation bar, and a page's body
    /// is told they are there rather than kept out from under them. A list given no padding
    /// pads its two ends by what is covered along the axis it scrolls, inside the viewport:
    /// the content scrolls under the bar, and its end can be scrolled clear of it. Off, the
    /// end stays under the bar, for one that deals with the bars itself.
    pub fn safe_area(mut self, keep_clear: bool) -> Self {
        self.safe.enabled = keep_clear;
        self
    }

    /// Overrides how the list behaves at its edges and after a fling; see
    /// [`crate::scroll::SingleChildScrollView::physics`].
    pub fn physics(mut self, physics: ScrollPhysics) -> Self {
        self.physics = Some(physics);
        self
    }

    /// What a finger **dragging the list** does to the focus (milestone 750):
    /// [`KeyboardDismissBehavior::OnDrag`](crate::KeyboardDismissBehavior::OnDrag) lets the
    /// focused field, and the on-screen keyboard, go as soon as it starts scrolling;
    /// [`Manual`](crate::KeyboardDismissBehavior::Manual) keeps them. Unset, the
    /// [`ScrollBehavior`](crate::ScrollBehavior) in force decides — `Manual` unless told
    /// otherwise.
    pub fn keyboard_dismiss_behavior(mut self, behavior: crate::KeyboardDismissBehavior) -> Self {
        self.keyboard_dismiss = Some(behavior);
        self
    }

    /// **Whether this is the page's primary scroll view** — the reference's `primary`
    /// (milestone 655). A primary view is always scrollable unless [`physics`](Self::physics)
    /// says otherwise: a drag moves it, and bounces or glows at its edge, even when everything
    /// is in sight, so a page that fits still answers the finger as a page.
    ///
    /// Unset, a vertical list is primary and a horizontal one is not, as the reference's
    /// scroll views are when they are given no controller.
    pub fn primary(mut self, primary: bool) -> Self {
        self.primary = Some(primary);
        self
    }

    /// Sets the viewport width, in logical pixels.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Dimension::Length(width);
        self.sized.0 = true;
        self
    }

    /// Sets the viewport height, in logical pixels.
    pub fn height(mut self, height: f32) -> Self {
        self.height = Dimension::Length(height);
        self.sized.1 = true;
        self
    }

    /// Flex growth factor along the parent's main axis.
    pub fn flex(mut self, grow: f32) -> Self {
        self.flex_grow = grow;
        self
    }

    /// **Says where this list is** whenever it moves — a "back to top" button that
    /// appears once it has gone down, a "row 1 240 of 5 000", a load-more when the end
    /// comes into view.
    ///
    /// The list has to be reachable by name for a request to come back the other way:
    /// wrap it in `keyed(k, …)` and address `k`, exactly as a focus request does.
    ///
    /// A message per frame while it moves. For a list of five thousand rows that is a
    /// rebuild per frame of a fling, which is the honest cost of a view that reacts to
    /// the offset — and [`ListView::notify_every`] is how a list that only wants to know
    /// roughly where it is stops paying it.
    pub fn on_scroll<R: crate::callback::IntoMsg<Msg>>(
        mut self,
        on_scroll: impl Fn(crate::ScrollPosition) -> R + 'static,
    ) -> Self {
        self.on_scroll = Some(Box::new(crate::callback::handler1(on_scroll)));
        self
    }

    /// **Whether a row scrolled out of view keeps its state** by default (milestone 748).
    ///
    /// Only the rows in view are built. What the components of a row keep — a
    /// [`State`](crate::State), the hooks of a function component — is let go when the row
    /// leaves the view, and the row comes back new: the default, `false`, which is what a
    /// long list wants, since its memory then follows the rows in view rather than every
    /// row ever seen. With `true` every row keeps its state until it is removed from the
    /// list, as the children of a plain column would.
    ///
    /// Either way a row decides for itself: [`KeepAlive`](crate::KeepAlive) around it, or
    /// [`BuildContext::keep_alive`](crate::BuildContext::keep_alive) in a component inside
    /// it, asks for it to be kept; `KeepAlive::new(..).keep(false)` declines.
    ///
    /// A row is the row at its index unless it has a key: give the rows of a list whose
    /// items move ([`Keyed`](crate::Keyed), `keyed(..)`) a key, and a
    /// [`ListView::find_child_index`], so that a kept row is found where its item went.
    pub fn keep_alive(mut self, keep: bool) -> Self {
        self.keep_alive = keep;
        self
    }

    /// **Where a row with a key is now** (milestone 748): the index of the item with that
    /// key, or `None` when it has been removed.
    ///
    /// A row built with a key ([`Keyed`](crate::Keyed), `keyed(..)`,
    /// [`Component::with_key`](crate::Component::with_key)) is identified by its key rather
    /// than its index: its state, a selection in its text, what it holds, all follow it when
    /// items are inserted or removed before it. In view, the list finds it by building it.
    /// Out of view and kept alive, it asks this: the row is kept at the index found, and let
    /// go when it is `None`. Without it, a kept row out of view is assumed to be where it
    /// was, and is let go only when the list becomes shorter than that.
    ///
    /// ```
    /// use frus_widgets::{keyed, ChildKey, ListView, Text};
    ///
    /// let ids = vec!["mail-3".to_string(), "mail-8".to_string()];
    /// let rows = ids.clone();
    /// let inbox: ListView = ListView::builder(ids.len(), move |i| keyed(&rows[i], Text::new(rows[i].clone())))
    ///     .keep_alive(true)
    ///     .find_child_index(move |key: ChildKey| ids.iter().position(|id| key.is(id)));
    /// # let _ = inbox;
    /// ```
    ///
    /// A list made by [`ListView::presence`] needs none and ignores one: it knows where each
    /// row is, the leaving ones included.
    pub fn find_child_index(
        mut self,
        find: impl Fn(crate::ChildKey) -> Option<usize> + 'static,
    ) -> Self {
        // A list made by `presence` finds its rows itself, by the keys it builds them with,
        // which are not the items' own.
        if self.presence.is_none() {
            self.find_child_index = Some(Box::new(find));
        }
        self
    }

    /// **What item `index` says**, without building it (milestone 830): the words the page
    /// offers the browser for the rows not built.
    ///
    /// A list builds only the rows in view, so on the web the rest of its text is nowhere —
    /// find-in-page cannot reach it, a printed page stops where the window does, and a search
    /// engine never sees it. Told what each row says, the page has all of it: printing and the
    /// page's text for search engines take every row, and find-in-page (Ctrl+F) reaches the
    /// rows out of view, the list scrolling to the one found.
    ///
    /// Asked only on the web, and only when needed — when find-in-page is opened, the page
    /// printed, or its text taken for search engines — never once a frame: a list of ten
    /// thousand rows costs nothing until then. Elsewhere it is never asked.
    ///
    /// ```
    /// use frus_widgets::{ListView, Text};
    ///
    /// let names: Vec<String> = (0..10_000).map(|i| format!("Contact {i}")).collect();
    /// let words = names.clone();
    /// let list: ListView = ListView::new(names.len(), 56.0, move |i| Text::new(names[i].clone()))
    ///     .item_text(move |i| words[i].clone());
    /// # let _ = list;
    /// ```
    pub fn item_text(mut self, words: impl Fn(usize) -> String + 'static) -> Self {
        self.item_text = Some(std::rc::Rc::new(words));
        self
    }

    /// Whether assistive technology is told this is a **list** (milestone 848): on by
    /// default, a reader then enters it as a list, and every row is one of its items, which
    /// knows its place among all of them, built or not ("3 of 120").
    ///
    /// Off, the list is only an area that scrolls and its rows are read as whatever they
    /// are: for a list that is not one to the person reading it, a page laid out in rows.
    ///
    /// ```
    /// use frus_widgets::{ListView, Text};
    ///
    /// let page = ListView::<()>::new(3, 40.0, |i| Text::new(format!("Section {i}")))
    ///     .semantic_list(false);
    /// # let _ = page;
    /// ```
    pub fn semantic_list(mut self, list: bool) -> Self {
        self.semantic_list = list;
        self
    }

    /// **Takes the keys a desktop list does** (milestone 858): while a focus stop in one of its
    /// rows has the focus, Up and Down go to the same stop of the row before or after (Left
    /// and Right in a list that runs across), Home and End to the first and the last row,
    /// and Page Up and Page Down a window back or on — to rows that are not built yet as
    /// much as to those in view, the list scrolling the row the focus lands on into view.
    /// The keys stay in the list at its ends rather than wandering to whatever is beside it.
    ///
    /// Off by default: the arrows then move the focus by where things are on the screen, as
    /// anywhere else. A row that answers the keys itself ([`Widget::on_row_key`]) keeps
    /// them.
    ///
    /// ```
    /// use frus_widgets::{ListTile, ListView};
    ///
    /// #[derive(Clone)]
    /// enum Msg { Open(usize) }
    ///
    /// let inbox: ListView<Msg> = ListView::builder(10_000, |i| {
    ///     ListTile::new().title(format!("Message {i}")).on_tap(Msg::Open(i))
    /// })
    /// .keyboard_navigation(true);
    /// # let _ = inbox;
    /// ```
    pub fn keyboard_navigation(mut self, on: bool) -> Self {
        self.navigation = on;
        self
    }

    /// Reports no more often than every `px` of movement — and **always** reports where
    /// it comes to rest, however short the last step was.
    pub fn notify_every(mut self, px: f32) -> Self {
        self.grain = px.max(0.0);
        self
    }
}

impl<Msg> Widget<Msg> for ListView<Msg> {
    /// Registers the offset under its restoration id, if it has one (milestone 753).
    fn build_in(
        &self,
        id: crate::interaction::WidgetId,
        runtime: &crate::runtime::Runtime,
        theme: &crate::theme::Theme,
    ) {
        if let Some(rows) = &self.presence {
            rows.refresh(id, runtime, theme);
        }
        if let Some(path) = &self.restoration {
            runtime.restoration.register_scroll(path.clone(), id);
        }
        if let Some(generation) = self.to_start {
            runtime.list_to_start(id, generation);
        }
        self.build_themed(theme)
    }

    fn style(&self) -> Style {
        Style {
            width: self.width,
            height: self.height,
            flex_grow: self.flex_grow,
            ..Default::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<Msg>>] {
        &[]
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<Msg> {
        None
    }

    /// **All the room on offer** on an axis nobody sized, as the reference's takes
    /// (milestone 590) — unless it was told to grow, which says the same thing already.
    fn fill_axes(&self, _theme: &Theme) -> crate::widget::FillAxes {
        if self.flex_grow > 0.0 {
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

    fn virtual_list(&self, _viewport: frus_core::Size) -> Option<VirtualList<'_, Msg>> {
        Some(VirtualList {
            count: self.presence.as_ref().map_or(self.count, |rows| rows.len()),
            item_extent: self.item_extent,
            axis: self.axis,
            build: &*self.build,
            variable: self.variable,
            keep_alive: self.keep_alive,
            find_child_index: self.find_child_index.as_deref(),
            // A list whose rows come and go keeps the rows in view where they are, as the
            // reference's does: it lays out from the first row in view (milestone 984).
            hold_position: self.hold_position || self.presence.is_some(),
            row_keys: self.presence.as_ref().map(|rows| rows.keys()),
            item_text: self.item_text.as_ref(),
            navigation: self.navigation,
        })
    }

    /// A list whose items come and go keeps the leaving ones in the runtime, under its
    /// identity, as a [`PresenceList`](crate::PresenceList) does.
    fn switches(&self) -> bool {
        self.presence.is_some()
    }

    fn scroll_axis(&self) -> Axis {
        self.axis
    }

    fn scroll_physics(&self) -> Option<ScrollPhysics> {
        self.physics.or_else(|| {
            self.primary
                .unwrap_or(self.axis == Axis::Vertical)
                .then_some(ScrollPhysics::ALWAYS)
        })
    }

    fn keyboard_dismiss_behavior(&self) -> Option<crate::KeyboardDismissBehavior> {
        self.keyboard_dismiss
    }

    fn scroll_reverse(&self) -> bool {
        self.reverse
    }

    fn scroll_padding(&self) -> Insets {
        self.safe.padding(self.padding)
    }

    /// What is under it is told the bars at its ends were dealt with (milestone 860).
    fn media_override(&self, inherited: crate::MediaQuery) -> Option<crate::MediaQuery> {
        self.safe.surface(inherited, self.axis)
    }

    fn on_scroll(&self, position: crate::ScrollPosition) -> Option<Msg> {
        if let Some(filter) = &self.scroll_filter {
            return filter(position);
        }
        self.on_scroll.as_ref().map(|report| report(position))
    }

    fn scroll_grain(&self) -> f32 {
        self.grain
    }

    /// A list, holding its rows as its items (milestone 848).
    fn semantics(&self) -> Option<frus_core::SemanticsProperties> {
        self.semantic_list
            .then(|| frus_core::SemanticsProperties::new(frus_core::Role::List))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_ui, Container, Runtime, Size};
    use frus_core::{Color, Primitive};

    #[test]
    fn only_visible_items_are_built() {
        use std::cell::Cell;
        use std::rc::Rc;

        // Counts how many items the list builds.
        let built = Rc::new(Cell::new(0usize));
        let counter = built.clone();
        let list = ListView::<()>::new(5000, 40.0, move |_i| {
            counter.set(counter.get() + 1);
            Container::<()>::new()
                .width(180.0)
                .height(40.0)
                .color(Color::rgb(1.0, 0.0, 0.0))
        })
        .width(200.0)
        .height(200.0);

        let _ui = build_ui(
            &list,
            Size::new(200.0, 200.0),
            &Runtime::default(),
            &Theme::default(),
        );
        // Viewport 200 / item 40 = 5 visible (+ maybe 1 of margin) — never 5000.
        assert!(
            built.get() <= 8,
            "only the visible items are built: {}",
            built.get()
        );
        assert!(
            built.get() >= 5,
            "at least the visible window: {}",
            built.get()
        );
    }

    /// An item that sets no width **fills the list**, as the reference's does: a list
    /// hands its children a box rather than asking them how big they would like to be.
    ///
    /// Asked instead, a row hugs whatever is in it, and a list of coloured rows paints a
    /// column of chips down the left rather than rows across the list. A device showed
    /// exactly that in milestone 349.
    #[test]
    fn an_item_is_handed_the_list_s_width() {
        let list = ListView::<()>::new(20, 40.0, |i| {
            Container::<()>::new()
                .height(40.0)
                .color(Color::rgb(1.0, 0.0, 0.0))
                .child(crate::Text::new(format!("Row {i}")))
        })
        .width(200.0)
        .height(200.0);
        let ui = build_ui(
            &list,
            Size::new(200.0, 200.0),
            &Runtime::default(),
            &Theme::default(),
        );
        let row = ui
            .scene()
            .primitives()
            .iter()
            .find_map(|p| match p {
                Primitive::Rect { rect, color, .. } if color.r > 0.9 && color.g < 0.1 => {
                    Some(*rect)
                }
                _ => None,
            })
            .expect("a row is painted");
        assert_eq!(row.width, 200.0, "the row is as wide as the list: {row:?}");
    }

    /// Item 0 sits at the **bottom** of a reversed list, and item 1 above it — which is
    /// what lets index 0 be the newest message.
    #[test]
    fn a_reversed_list_builds_from_the_bottom() {
        let colour = |i: usize| {
            if i == 0 {
                Color::rgb(1.0, 0.0, 0.0)
            } else {
                Color::rgb(0.0, 0.0, 1.0)
            }
        };
        let list = ListView::<()>::new(3, 40.0, move |i| {
            Container::<()>::new().height(40.0).color(colour(i))
        })
        .reverse()
        .width(100.0)
        .height(200.0);
        let ui = build_ui(
            &list,
            Size::new(100.0, 200.0),
            &Runtime::default(),
            &Theme::default(),
        );
        let rects: Vec<Rect> = ui
            .scene()
            .primitives()
            .iter()
            .filter_map(|p| match p {
                Primitive::Rect { rect, color, .. } if color.b > 0.9 || color.r > 0.9 => {
                    Some(*rect)
                }
                _ => None,
            })
            .collect();
        let first = ui
            .scene()
            .primitives()
            .iter()
            .find_map(|p| match p {
                Primitive::Rect { rect, color, .. } if color.r > 0.9 && color.b < 0.1 => {
                    Some(*rect)
                }
                _ => None,
            })
            .expect("item 0 is painted");
        assert_eq!(
            first.y + first.height,
            200.0,
            "item 0 at the bottom: {first:?}"
        );
        assert_eq!(rects.len(), 3, "all three fit");
        // And item 1 is directly above it.
        let above = rects
            .iter()
            .filter(|r| r.y < first.y)
            .max_by(|a, b| a.y.total_cmp(&b.y))
            .expect("something above");
        assert_eq!(above.y + above.height, first.y);
    }

    /// Three items of 40 in a viewport of 200 do not fill it, and a reversed list puts
    /// them against the bottom rather than leaving them at the top.
    #[test]
    fn a_short_reversed_list_rests_at_the_bottom() {
        let plain = ListView::<()>::new(3, 40.0, |_| {
            Container::<()>::new()
                .height(40.0)
                .color(Color::rgb(1.0, 0.0, 0.0))
        })
        .width(100.0)
        .height(200.0);
        let top_of = |list: &ListView<()>| {
            let ui = build_ui(
                list,
                Size::new(100.0, 200.0),
                &Runtime::default(),
                &Theme::default(),
            );
            ui.scene()
                .primitives()
                .iter()
                .filter_map(|p| match p {
                    Primitive::Rect { rect, color, .. } if color.r > 0.9 => Some(rect.y),
                    _ => None,
                })
                .fold(f32::MAX, f32::min)
        };
        assert_eq!(top_of(&plain), 0.0);

        let reversed = ListView::<()>::new(3, 40.0, |_| {
            Container::<()>::new()
                .height(40.0)
                .color(Color::rgb(1.0, 0.0, 0.0))
        })
        .reverse()
        .width(100.0)
        .height(200.0);
        assert_eq!(top_of(&reversed), 80.0, "200 - 3 x 40");
    }

    #[test]
    fn scroll_max_covers_full_content() {
        let list = ListView::<()>::new(100, 40.0, |_i| Container::<()>::new().height(40.0))
            .width(200.0)
            .height(200.0);
        let ui = build_ui(
            &list,
            Size::new(200.0, 200.0),
            &Runtime::default(),
            &Theme::default(),
        );
        // Content = 100×40 = 4000; viewport 200 → max vertical scroll 3800.
        let maxes = ui.scrollable_maxes();
        assert_eq!(maxes.len(), 1);
        assert_eq!(maxes[0].2, 3800.0);
    }

    #[test]
    fn builds_a_scene() {
        let list = ListView::<()>::new(50, 30.0, |i| {
            Container::<()>::new().height(30.0).color(if i % 2 == 0 {
                Color::rgb(0.2, 0.2, 0.2)
            } else {
                Color::rgb(0.3, 0.3, 0.3)
            })
        })
        .width(200.0)
        .height(120.0);
        let ui = build_ui(
            &list,
            Size::new(200.0, 120.0),
            &Runtime::default(),
            &Theme::default(),
        );
        let rects = ui
            .scene()
            .primitives()
            .iter()
            .filter(|p| matches!(p, Primitive::Rect { .. }))
            .count();
        assert!(rects > 0);
    }
}

#[cfg(test)]
mod padding_tests {
    use super::*;
    use crate::{build_ui, Container, Runtime, Size};
    use frus_core::{Color, Primitive};

    const MARK: Color = Color::rgb(1.0, 0.0, 0.0);

    /// The rectangles the list painted for its items, in the order they came out.
    fn items(list: &ListView<()>, size: Size) -> Vec<Rect> {
        build_ui(list, size, &Runtime::default(), &Theme::default())
            .scene()
            .primitives()
            .iter()
            .filter_map(|p| match p {
                Primitive::Rect { rect, color, .. } if *color == MARK => Some(*rect),
                _ => None,
            })
            .collect()
    }

    fn list(count: usize) -> ListView<()> {
        ListView::<()>::new(count, 40.0, |_| {
            Container::<()>::new().height(40.0).color(MARK)
        })
        .width(100.0)
        .height(200.0)
    }

    /// The leading inset pushes item 0 in, and the sides inset every item.
    #[test]
    fn the_first_item_clears_the_leading_inset() {
        let plain = items(&list(5), Size::new(100.0, 200.0));
        assert_eq!((plain[0].y, plain[0].x, plain[0].width), (0.0, 0.0, 100.0));

        let padded = items(
            &list(5).padding_each(12.0, 8.0, 24.0, 8.0),
            Size::new(100.0, 200.0),
        );
        assert_eq!(padded[0].y, 12.0, "item 0 starts after the top inset");
        assert_eq!(padded[0].x, 8.0, "and inside the left one");
        assert_eq!(padded[0].width, 84.0, "the sides come off the width");
        assert_eq!(padded[1].y, 52.0, "the pitch is unchanged");
    }

    /// The room is **inside** the viewport and scrolls with the items, so it is added to
    /// what there is to scroll rather than taken out of the window.
    #[test]
    fn the_far_inset_is_reachable_rather_than_lost() {
        let bare = build_ui(
            &list(5),
            Size::new(100.0, 200.0),
            &Runtime::default(),
            &Theme::default(),
        );
        // 5 x 40 = 200 of content in a 200 viewport: nothing to scroll.
        assert_eq!(bare.scroll_regions()[0].max_y, 0.0);

        let padded = build_ui(
            &list(5).padding_each(12.0, 0.0, 24.0, 0.0),
            Size::new(100.0, 200.0),
            &Runtime::default(),
            &Theme::default(),
        );
        assert_eq!(
            padded.scroll_regions()[0].max_y,
            36.0,
            "both insets joined the content"
        );
    }

    /// A reversed list starts at the bottom, so the **bottom** inset is the one item 0
    /// clears — and it is still at the bottom, where it looks.
    #[test]
    fn a_reversed_list_clears_its_bottom_inset() {
        let padded = items(
            &list(3).reverse().padding_each(12.0, 0.0, 24.0, 0.0),
            Size::new(100.0, 200.0),
        );
        let first = padded
            .iter()
            .copied()
            .max_by(|a, b| a.y.total_cmp(&b.y))
            .expect("item 0 is painted");
        assert_eq!(
            first.y + first.height,
            176.0,
            "the bottom of item 0 sits one bottom inset above the viewport's"
        );
    }

    /// The window is still only what fits: a leading inset moves it, it does not widen it.
    #[test]
    fn the_padding_does_not_widen_the_window() {
        let built = items(&list(5000).padding(16.0), Size::new(100.0, 200.0));
        assert!(built.len() <= 8, "only the visible items: {}", built.len());
    }
}

/// A list turned on its side. Everything a vertical list does, across.
#[cfg(test)]
mod across_tests {
    use super::*;
    use crate::{build_ui, Container, Runtime, Size};
    use frus_core::{Color, Primitive, Rect};

    const MARK: Color = Color::rgb(0.0, 1.0, 0.0);

    /// The rectangles a horizontal list painted, in the order they came out.
    fn shelf(list: &ListView<()>, size: Size) -> Vec<Rect> {
        build_ui(list, size, &Runtime::default(), &Theme::default())
            .scene()
            .primitives()
            .iter()
            .filter_map(|p| match p {
                Primitive::Rect { rect, color, .. } if *color == MARK => Some(*rect),
                _ => None,
            })
            .collect()
    }

    /// A shelf of `count` cards, 50 wide, in a 200x100 viewport.
    fn shelf_of(count: usize) -> ListView<()> {
        ListView::<()>::new(count, 50.0, |_| Container::<()>::new().color(MARK))
            .axis(Axis::Horizontal)
            .width(200.0)
            .height(100.0)
    }

    /// Cards run **across**, each one item-extent wide, side by side from the left.
    #[test]
    fn the_items_run_across_rather_than_down() {
        let cards = shelf(&shelf_of(3), Size::new(200.0, 100.0));
        assert_eq!(cards.len(), 3);
        for (i, card) in cards.iter().enumerate() {
            assert_eq!(card.x, i as f32 * 50.0, "card {i} sits along the row");
            assert_eq!(card.y, 0.0, "and none of them moves down");
            assert_eq!(card.width, 50.0, "the extent is a width here");
        }
    }

    /// The **cross** axis is handed over whole, exactly as a vertical list hands over
    /// its width. A card whose height nobody set is as tall as the shelf, rather than
    /// hugging whatever is inside it -- which is milestone 351's finding, in the other
    /// direction.
    #[test]
    fn an_item_is_handed_the_shelf_s_height() {
        let cards = shelf(&shelf_of(2), Size::new(200.0, 100.0));
        assert_eq!(cards[0].height, 100.0);
    }

    /// **Virtualised**, which is the whole point of doing this here rather than in a
    /// `Flex` inside a scroll: a shelf of two hundred covers builds the four that show.
    #[test]
    fn only_the_visible_cards_are_built() {
        use std::cell::RefCell;
        use std::rc::Rc;

        let built = Rc::new(RefCell::new(Vec::new()));
        let seen = built.clone();
        let list = ListView::<()>::new(200, 50.0, move |i| {
            seen.borrow_mut().push(i);
            Container::<()>::new().color(MARK)
        })
        .axis(Axis::Horizontal)
        .width(200.0)
        .height(100.0);
        let _ = build_ui(
            &list,
            Size::new(200.0, 100.0),
            &Runtime::default(),
            &Theme::default(),
        );
        assert_eq!(
            *built.borrow(),
            vec![0, 1, 2, 3],
            "four fit, four are built"
        );
    }

    /// The scrollable it registers runs along **x**, and leaves **y** alone. Getting
    /// this the wrong way round is the bug that would let a shelf scroll vertically and
    /// not horizontally, which is worse than not scrolling at all.
    #[test]
    fn it_scrolls_along_x_and_not_along_y() {
        let ui = build_ui(
            &shelf_of(10),
            Size::new(200.0, 100.0),
            &Runtime::default(),
            &Theme::default(),
        );
        // Ten cards of 50 is 500, in a 200-wide window.
        let maxes = ui.scrollable_maxes();
        assert_eq!(maxes.len(), 1);
        assert_eq!(maxes[0].1, 300.0, "it scrolls along x");
        assert_eq!(maxes[0].2, 0.0, "and not along y");
    }

    /// Padding follows the axis: the leading inset pushes the first card along, and the
    /// cross insets take height off every card rather than width.
    #[test]
    fn the_insets_follow_the_axis() {
        let padded = shelf(
            &shelf_of(3).padding_each(10.0, 4.0, 6.0, 8.0),
            Size::new(200.0, 100.0),
        );
        assert_eq!(padded[0].x, 8.0, "the left inset leads");
        assert_eq!(padded[0].y, 10.0, "the top inset is a cross inset here");
        assert_eq!(
            padded[0].height,
            100.0 - 10.0 - 6.0,
            "top and bottom come off"
        );
        assert_eq!(padded[0].width, 50.0, "the extent is untouched by padding");
    }

    /// Reversed, a shelf starts at its **trailing** edge: card 0 sits at the right of
    /// the viewport, card 1 to its left. The same conversation a reversed column has
    /// with the bottom of the screen.
    #[test]
    fn a_reversed_shelf_starts_at_the_far_edge() {
        let cards = shelf(&shelf_of(3).reverse(), Size::new(200.0, 100.0));
        assert_eq!(
            cards[0].x + cards[0].width,
            200.0,
            "card 0 ends at the edge"
        );
        assert_eq!(cards[1].x + cards[1].width, 150.0, "card 1 is before it");
    }

    /// It actually **scrolls**. Everything above is layout at rest; this drives the
    /// offset the shell would set and watches the window move.
    ///
    /// A shelf that lays out correctly and does not move is the failure worth guarding
    /// against, because every assertion up to here would still pass.
    #[test]
    fn scrolling_it_moves_the_window_along_x() {
        let mut runtime = Runtime::default();
        runtime
            .scroll
            .insert(crate::interaction::WidgetId::ROOT, (120.0, 0.0));
        let list = shelf_of(10);
        let cards: Vec<Rect> =
            build_ui(&list, Size::new(200.0, 100.0), &runtime, &Theme::default())
                .scene()
                .primitives()
                .iter()
                .filter_map(|p| match p {
                    Primitive::Rect { rect, color, .. } if *color == MARK => Some(*rect),
                    _ => None,
                })
                .collect();
        // 120 in, at 50 a card: cards 2..=5 are the ones on screen, and card 2 starts
        // 20 px before the left edge.
        assert_eq!(cards.first().map(|c| c.x), Some(-20.0));
        assert!(
            cards.iter().all(|c| c.y == 0.0),
            "and nothing drifted down the cross axis"
        );
    }

    /// And a vertical list is untouched by any of it -- the default is what it was.
    #[test]
    fn a_list_that_says_nothing_still_runs_down() {
        let rows = shelf(
            &ListView::<()>::new(3, 50.0, |_| Container::<()>::new().color(MARK))
                .width(200.0)
                .height(100.0),
            Size::new(200.0, 100.0),
        );
        assert_eq!(rows[0].y, 0.0);
        assert_eq!(rows[1].y, 50.0, "the second is below, not beside");
        assert_eq!(rows[0].width, 200.0, "and the width is handed over whole");
    }
}

/// The page's primary scroll view (milestone 655).
#[cfg(test)]
mod primary_tests {
    use super::*;
    use crate::physics::UserScroll;
    use crate::{build_ui, Runtime, Size, Theme};

    /// Three rows of 20 in a list 200 tall: everything is in sight.
    fn short() -> ListView<()> {
        ListView::new(3, 20.0, |_| crate::Container::<()>::new().height(20.0))
            .width(200.0)
            .height(200.0)
    }

    /// The area the list registers, laid out alone in a box of 200.
    fn area(list: &ListView<()>) -> crate::ui::Scrollable {
        let ui = build_ui(
            list,
            Size::new(200.0, 200.0),
            &Runtime::default(),
            &Theme::default(),
        );
        ui.scroll_regions()[0]
    }

    /// **A vertical list is the page's scroll view**, as the reference's is without a
    /// controller: a drag moves it with everything in sight. A horizontal one is not.
    #[test]
    fn a_vertical_list_is_always_scrollable() {
        assert_eq!(
            Widget::<()>::scroll_physics(&short()),
            Some(ScrollPhysics::ALWAYS)
        );
        let page = area(&short());
        assert_eq!(page.physics.user(), UserScroll::Always);
        assert!(
            page.takes_user_scroll(true),
            "a drag along it, with nothing to scroll"
        );
        assert!(!page.takes_user_scroll(false), "not across it");

        let across = short().axis(Axis::Horizontal);
        assert_eq!(Widget::<()>::scroll_physics(&across), None);
        assert!(
            !area(&across).takes_user_scroll(false),
            "a short row takes no drag"
        );
    }

    /// **`primary` says otherwise either way**, and physics given are kept as given.
    #[test]
    fn primary_and_physics_say_otherwise() {
        let quiet = short().primary(false);
        assert_eq!(Widget::<()>::scroll_physics(&quiet), None);
        assert!(!area(&quiet).takes_user_scroll(true));

        let row = short().axis(Axis::Horizontal).primary(true);
        assert_eq!(
            Widget::<()>::scroll_physics(&row),
            Some(ScrollPhysics::ALWAYS)
        );

        let clamped = short().physics(ScrollPhysics::CLAMPING);
        assert_eq!(
            Widget::<()>::scroll_physics(&clamped),
            Some(ScrollPhysics::CLAMPING)
        );
        assert!(
            !area(&clamped).takes_user_scroll(true),
            "the physics given decide"
        );
        let never = short().primary(true).physics(ScrollPhysics::NEVER);
        assert_eq!(
            Widget::<()>::scroll_physics(&never),
            Some(ScrollPhysics::NEVER)
        );
    }
}

/// Rows that keep their state (milestone 748): by key when items move, and out of view when
/// a row or the list asks.
#[cfg(test)]
mod keep_tests {
    use super::*;
    use crate::interaction::WidgetId;
    use crate::{
        build_ui, component, keyed, BuildContext, ChildKey, KeepAlive, Runtime, Size, State,
        StateContext, StatefulWidget, Text,
    };
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::rc::Rc;

    /// What the rows report: for each row built, the label it shows and the number its state
    /// was made with; and the numbers of the states let go.
    #[derive(Default)]
    struct Log {
        made: Cell<u32>,
        built: RefCell<Vec<(String, u32)>>,
        disposed: RefCell<Vec<u32>>,
    }

    impl Log {
        fn next(&self) -> u32 {
            self.made.set(self.made.get() + 1);
            self.made.get()
        }

        /// The state each row built since the last call showed, by label.
        fn take(&self) -> HashMap<String, u32> {
            self.built.borrow_mut().drain(..).collect()
        }
    }

    /// A row whose hooks remember the number they were made with; `keep` is what it asks
    /// of its list with `BuildContext::keep_alive`, if anything.
    fn hook_row(log: &Rc<Log>, label: String, keep: Option<bool>) -> crate::Component {
        let log = log.clone();
        component(move |cx: &BuildContext| {
            let made = {
                let log = log.clone();
                cx.use_ref(move || log.next())
            };
            let number = made.get();
            {
                let log = log.clone();
                cx.use_effect((), move || move || log.disposed.borrow_mut().push(number));
            }
            if let Some(keep) = keep {
                cx.keep_alive(keep);
            }
            log.built.borrow_mut().push((label.clone(), number));
            Box::new(Text::new(label.clone()))
        })
    }

    /// A stateful row: its `State` is made with a number and says when it is disposed.
    struct Counter {
        label: String,
        log: Rc<Log>,
    }

    struct CounterState {
        number: u32,
        log: Rc<Log>,
    }

    impl StatefulWidget for Counter {
        type State = CounterState;
        fn create_state(&self) -> CounterState {
            CounterState {
                number: self.log.next(),
                log: self.log.clone(),
            }
        }
    }

    impl State for CounterState {
        type Widget = Counter;
        fn dispose(&mut self) {
            self.log.disposed.borrow_mut().push(self.number);
        }
        fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
            let label = cx.widget().label.clone();
            self.log
                .built
                .borrow_mut()
                .push((label.clone(), self.number));
            Box::new(Text::new(label))
        }
    }

    /// One rebuild of `list`, scrolled `offset` down, as the shell makes it: the states the
    /// build did not reach are let go once it is laid out.
    fn frame(runtime: &mut Runtime, list: &ListView, offset: f32) {
        runtime.scroll.insert(WidgetId::ROOT, (0.0, offset));
        runtime.states.begin_build();
        let _ui = build_ui(list, Size::new(200.0, 200.0), runtime, &Theme::default());
        runtime.states.end_frame();
    }

    type Items = Rc<RefCell<Vec<String>>>;

    /// Rows of 40 in a window of 200: five in view.
    fn rows(items: &Items, row: impl Fn(&str) -> Box<dyn Widget> + 'static) -> ListView {
        let shown = items.clone();
        let found = items.clone();
        ListView::new(items.borrow().len(), 40.0, move |i| row(&shown.borrow()[i]))
            .find_child_index(move |key: ChildKey| {
                found.borrow().iter().position(|item| key.is(item))
            })
            .width(200.0)
            .height(200.0)
    }

    fn labels(names: &[&str]) -> Items {
        Rc::new(RefCell::new(names.iter().map(|n| n.to_string()).collect()))
    }

    /// **An item inserted above a keyed row leaves the row its state**: each row's hooks are
    /// the ones it had, at its new index, and the new row starts afresh. Before, a row was
    /// its index, and every state below the insertion moved to the row after it.
    #[test]
    fn a_keyed_row_keeps_its_hooks_when_an_item_is_inserted_above() {
        let log = Rc::new(Log::default());
        let items = labels(&["ant", "bee", "cat"]);
        let mut runtime = Runtime::default();
        let make = |items: &Items| {
            let log = log.clone();
            rows(items, move |name| {
                Box::new(keyed(
                    name.to_string(),
                    hook_row(&log, name.to_string(), None),
                ))
            })
        };
        frame(&mut runtime, &make(&items), 0.0);
        let before = log.take();
        items.borrow_mut().insert(0, "eel".to_string());
        frame(&mut runtime, &make(&items), 0.0);
        let after = log.take();
        for name in ["ant", "bee", "cat"] {
            assert_eq!(after[name], before[name], "{name} kept its state");
        }
        assert!(!before.values().any(|n| *n == after["eel"]), "eel is new");
        assert!(log.disposed.borrow().is_empty(), "nothing was let go");
    }

    /// The same for a `StatefulWidget` keyed by its own key, and for one taken away: its
    /// state is disposed, and only its.
    #[test]
    fn a_keyed_stateful_row_follows_its_item_and_goes_with_it() {
        let log = Rc::new(Log::default());
        let items = labels(&["ant", "bee", "cat", "dog"]);
        let mut runtime = Runtime::default();
        let make = |items: &Items| {
            let log = log.clone();
            rows(items, move |name| {
                Box::new(
                    Counter {
                        label: name.to_string(),
                        log: log.clone(),
                    }
                    .into_widget()
                    .with_key(name.to_string()),
                )
            })
        };
        frame(&mut runtime, &make(&items), 0.0);
        let before = log.take();
        items.borrow_mut().remove(1);
        items.borrow_mut().insert(0, "eel".to_string());
        frame(&mut runtime, &make(&items), 0.0);
        let after = log.take();
        for name in ["ant", "cat", "dog"] {
            assert_eq!(after[name], before[name], "{name} kept its state");
        }
        assert_eq!(*log.disposed.borrow(), vec![before["bee"]], "bee's went");
    }

    /// Fifty rows named by their index.
    fn fifty() -> Items {
        Rc::new(RefCell::new((0..50).map(|i| format!("row {i}")).collect()))
    }

    /// Scrolls `list` from the top to far below and back, rebuilding at each; what the rows
    /// showed at the top, the first time and the second.
    fn away_and_back(
        runtime: &mut Runtime,
        log: &Log,
        list: &ListView,
    ) -> [HashMap<String, u32>; 2] {
        frame(runtime, list, 0.0);
        let first = log.take();
        frame(runtime, list, 1000.0);
        assert!(!log.take().contains_key("row 0"), "row 0 is not built");
        frame(runtime, list, 0.0);
        [first, log.take()]
    }

    /// **A row that asks to be kept alive keeps its state out of view**, and a row that does
    /// not is let go and comes back new. Before, every row came back new.
    #[test]
    fn a_row_that_asks_keeps_its_state_out_of_view() {
        let log = Rc::new(Log::default());
        let items = fifty();
        let mut runtime = Runtime::default();
        let maker = log.clone();
        let list = rows(&items, move |name| {
            let keep = (name == "row 0").then_some(true);
            Box::new(hook_row(&maker, name.to_string(), keep))
        });
        let [first, back] = away_and_back(&mut runtime, &log, &list);
        assert_eq!(back["row 0"], first["row 0"], "row 0 asked, and was kept");
        assert_ne!(back["row 1"], first["row 1"], "row 1 did not, and is new");
        let disposed = log.disposed.borrow();
        assert!(
            disposed.contains(&first["row 1"]),
            "row 1's state was let go"
        );
        assert!(!disposed.contains(&first["row 0"]), "row 0's was not");
    }

    /// **The list's default**: kept, every row keeps its state, but a row that declines with
    /// `KeepAlive::keep(false)` is let go; dropped (the default), a row wrapped in
    /// `KeepAlive` is kept.
    #[test]
    fn the_list_keeps_by_default_and_a_row_overrides_it() {
        let log = Rc::new(Log::default());
        let items = fifty();
        let mut runtime = Runtime::default();
        let maker = log.clone();
        let all = rows(&items, move |name| {
            let row = hook_row(&maker, name.to_string(), None);
            Box::new(KeepAlive::new(row).keep(name != "row 1"))
        })
        .keep_alive(true);
        let [first, back] = away_and_back(&mut runtime, &log, &all);
        assert_eq!(back["row 0"], first["row 0"], "kept by the list");
        assert_eq!(back["row 2"], first["row 2"], "kept by the list");
        assert_ne!(back["row 1"], first["row 1"], "row 1 declined");

        let log = Rc::new(Log::default());
        let mut runtime = Runtime::default();
        let maker = log.clone();
        let some = rows(&items, move |name| {
            let row = hook_row(&maker, name.to_string(), None);
            match name {
                "row 0" => Box::new(KeepAlive::new(row)),
                _ => Box::new(row),
            }
        });
        let [first, back] = away_and_back(&mut runtime, &log, &some);
        assert_eq!(back["row 0"], first["row 0"], "row 0 asked");
        assert_ne!(back["row 2"], first["row 2"], "row 2 did not");
    }

    /// **A kept row is found where its item went**: inserted above while the row is out of
    /// view, it comes back at its new index with its state; removed while out of view, its
    /// state is let go then rather than kept for ever.
    #[test]
    fn a_kept_row_out_of_view_follows_its_key() {
        let log = Rc::new(Log::default());
        let items = fifty();
        let mut runtime = Runtime::default();
        let make = |items: &Items| {
            let log = log.clone();
            rows(items, move |name| {
                Box::new(keyed(
                    name.to_string(),
                    hook_row(&log, name.to_string(), None),
                ))
            })
            .keep_alive(true)
        };
        frame(&mut runtime, &make(&items), 0.0);
        let first = log.take();
        frame(&mut runtime, &make(&items), 1000.0);
        items.borrow_mut().insert(0, "new".to_string());
        frame(&mut runtime, &make(&items), 1000.0);
        frame(&mut runtime, &make(&items), 0.0);
        let back = log.take();
        for i in 0..4 {
            let name = format!("row {i}");
            assert_eq!(back[&name], first[&name], "{name} kept its state");
        }
        assert!(log.disposed.borrow().is_empty());

        frame(&mut runtime, &make(&items), 1000.0);
        log.take();
        items.borrow_mut().retain(|name| name != "row 2");
        frame(&mut runtime, &make(&items), 1000.0);
        assert_eq!(
            *log.disposed.borrow(),
            vec![first["row 2"]],
            "the removed row's state went as soon as it was gone"
        );
    }

    /// A kept row holds the rows of a list inside it: an inner row's state stays while the
    /// outer row is out of view.
    /// **A list whose items come and go finds its kept rows by key** (milestone 985): a row
    /// removed while out of view keeps its state for as long as it is leaving, and lets it go
    /// once it has gone; the rows after it keep theirs, at their new places.
    #[test]
    fn a_presence_list_finds_its_kept_rows_by_key() {
        let log = Rc::new(Log::default());
        let mut runtime = Runtime::default();
        let make = |names: &[&str]| -> ListView {
            let maker = log.clone();
            ListView::presence(
                names.iter().map(|n| n.to_string()).collect::<Vec<_>>(),
                |name| name.clone(),
                move |name: &String| {
                    crate::Container::new()
                        .height(40.0)
                        .child(hook_row(&maker, name.clone(), None))
                },
            )
            .keep_alive(true)
            .width(200.0)
            .height(200.0)
        };
        let all = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];
        let without: Vec<&str> = all.iter().copied().filter(|n| *n != "b").collect();
        frame(&mut runtime, &make(&all), 0.0);
        let first = log.take();
        frame(&mut runtime, &make(&all), 1000.0);
        log.take();
        let list = make(&without);
        frame(&mut runtime, &list, 1000.0);
        assert!(log.disposed.borrow().is_empty(), "kept while it is leaving");
        runtime.advance_switchers(&list, 10.0);
        frame(&mut runtime, &list, 1000.0);
        frame(&mut runtime, &list, 1000.0);
        assert_eq!(
            *log.disposed.borrow(),
            vec![first["b"]],
            "the removed row's state went once it had gone"
        );
        log.take();
        frame(&mut runtime, &list, 0.0);
        let back = log.take();
        for name in ["a", "c", "d", "e"] {
            assert_eq!(back[name], first[name], "{name} kept its state");
        }
        assert_eq!(log.disposed.borrow().len(), 1);
    }

    #[test]
    fn a_kept_row_keeps_the_rows_of_a_list_inside_it() {
        let log = Rc::new(Log::default());
        let mut runtime = Runtime::default();
        let maker = log.clone();
        let list: ListView = ListView::new(50, 40.0, move |i| -> Box<dyn Widget> {
            if i == 0 {
                let maker = maker.clone();
                Box::new(KeepAlive::new(
                    ListView::new(3, 10.0, move |j| {
                        hook_row(&maker, format!("inner {j}"), None)
                    })
                    .keep_alive(true)
                    .height(40.0),
                ))
            } else {
                Box::new(Text::new(format!("row {i}")))
            }
        })
        .width(200.0)
        .height(200.0);
        frame(&mut runtime, &list, 0.0);
        let first = log.take();
        assert_eq!(first.len(), 3);
        frame(&mut runtime, &list, 1000.0);
        frame(&mut runtime, &list, 0.0);
        assert_eq!(log.take(), first, "the inner rows kept their state");
        assert!(log.disposed.borrow().is_empty());
    }
}

/// Lists that hold their position (milestone 815): rows arriving before the rows in view.
#[cfg(test)]
mod hold_tests {
    use super::*;
    use crate::interaction::WidgetId;
    use crate::{build_ui, keyed, ChildKey, Container, Runtime, Size};
    use std::rc::Rc;

    /// Rows of `heights`, keyed by name, newest first, built from the bottom.
    fn chat(rows: &Rc<Vec<(String, f32)>>, hold: bool) -> ListView<()> {
        let shown = rows.clone();
        let found = rows.clone();
        ListView::builder(rows.len(), move |i| {
            let (name, height) = &shown[i];
            keyed(
                name.clone(),
                Container::<()>::new()
                    .height(*height)
                    .child(crate::Text::new(name.clone())),
            )
        })
        .reverse()
        .hold_position(hold)
        .find_child_index(move |key: ChildKey| found.iter().position(|(n, _)| key.is(n)))
        .width(200.0)
        .height(200.0)
    }

    /// Lays `list` out once; every row drawn, by name, with where it is on the screen.
    fn frame(runtime: &Runtime, list: &ListView<()>) -> Vec<(String, f32)> {
        let ui = build_ui(list, Size::new(200.0, 200.0), runtime, &Theme::default());
        ui.scene()
            .primitives()
            .iter()
            .filter_map(|p| match p {
                frus_core::Primitive::Text { text, position, .. } => {
                    Some((text.clone(), position.y))
                }
                _ => None,
            })
            .collect()
    }

    fn rows(n: usize) -> Rc<Vec<(String, f32)>> {
        Rc::new((0..n).map(|i| (format!("row {i}"), 40.0)).collect())
    }

    fn with_new(rows: &Rc<Vec<(String, f32)>>, height: f32) -> Rc<Vec<(String, f32)>> {
        let mut more = vec![("new".to_string(), height)];
        more.extend(rows.iter().cloned());
        Rc::new(more)
    }

    /// Scrolled away from the start, a row of 70 arriving at it leaves **every row in view
    /// where it was on the screen** — which takes its measured height, not the 40 every
    /// other row has: counted at the guess, they would all move by 30.
    ///
    /// The offset itself moves by a little more than 70. The rows between the start and the
    /// view were never built, so they are counted at the mean of the rows measured, and the
    /// new row raises that mean; the offset follows them so that what is on the screen does
    /// not move. That is the promise, and what is checked.
    #[test]
    fn a_row_arriving_at_the_start_keeps_the_rows_in_view_in_place() {
        let before = rows(30);
        let mut runtime = Runtime::default();
        runtime.scroll.insert(WidgetId::ROOT, (0.0, 300.0));
        let at = settle(&mut runtime, &chat(&before, true));
        let shown = frame(&runtime, &chat(&before, true));
        runtime.apply_scroll_corrections();
        assert_eq!(runtime.scroll[&WidgetId::ROOT].1, at, "nothing moved yet");

        let now = frame(&runtime, &chat(&with_new(&before, 70.0), true));
        runtime.apply_scroll_corrections();
        let moved = runtime.scroll[&WidgetId::ROOT].1 - at;
        assert!(moved >= 70.0, "by at least what arrived: {moved}");
        let mut compared = 0;
        for (name, y) in &shown {
            if let Some((_, after)) = now.iter().find(|(n, _)| n == name) {
                assert!((after - y).abs() < 0.5, "{name} moved from {y} to {after}");
                compared += 1;
            }
        }
        assert!(
            compared >= 4,
            "the rows in view were compared: {shown:?} {now:?}"
        );
        // And the frame after keeps them there: the correction is not applied twice.
        let next = frame(&runtime, &chat(&with_new(&before, 70.0), true));
        for (name, y) in &now {
            if let Some((_, after)) = next.iter().find(|(n, _)| n == name) {
                assert!(
                    (after - y).abs() < 0.5,
                    "{name} moved again, {y} to {after}"
                );
            }
        }
    }

    /// Lays `list` out until its offset rests, and returns where. The rows are 40 and the
    /// list counts unmeasured ones at its estimate of 56, so the first frame corrects the
    /// offset by what the row at the top of the view really measured — an older behaviour
    /// of every list of any extent, and not what these tests are about.
    fn settle(runtime: &mut Runtime, list: &ListView<()>) -> f32 {
        frame(runtime, list);
        runtime.apply_scroll_corrections();
        frame(runtime, list);
        runtime.apply_scroll_corrections();
        runtime.scroll[&WidgetId::ROOT].1
    }

    /// Resting at the start, the new row is what comes into view: nothing moves.
    #[test]
    fn at_the_start_the_new_row_comes_into_view() {
        let before = rows(30);
        let mut runtime = Runtime::default();
        runtime.scroll.insert(WidgetId::ROOT, (0.0, 0.0));
        frame(&runtime, &chat(&before, true));
        frame(&runtime, &chat(&with_new(&before, 70.0), true));
        runtime.apply_scroll_corrections();
        assert_eq!(runtime.scroll[&WidgetId::ROOT].1, 0.0);
    }

    /// Without being asked, a list moves under the reader as it always did.
    #[test]
    fn a_list_not_asked_does_not_hold() {
        let before = rows(30);
        let mut runtime = Runtime::default();
        runtime.scroll.insert(WidgetId::ROOT, (0.0, 300.0));
        let at = settle(&mut runtime, &chat(&before, false));
        frame(&runtime, &chat(&with_new(&before, 70.0), false));
        runtime.apply_scroll_corrections();
        assert_eq!(runtime.scroll[&WidgetId::ROOT].1, at);
    }

    /// Rows removed before the ones in view move the offset back by what they were counted
    /// at: here two rows of 40.
    #[test]
    fn rows_removed_before_the_view_move_it_back() {
        let before = rows(32);
        let after: Rc<Vec<(String, f32)>> = Rc::new(before[2..].to_vec());
        let mut runtime = Runtime::default();
        runtime.scroll.insert(WidgetId::ROOT, (0.0, 300.0));
        frame(&runtime, &chat(&before, true));
        frame(&runtime, &chat(&before, true));
        runtime.apply_scroll_corrections();
        let at = runtime.scroll[&WidgetId::ROOT].1;
        frame(&runtime, &chat(&after, true));
        runtime.apply_scroll_corrections();
        assert_eq!(runtime.scroll[&WidgetId::ROOT].1, at - 80.0);
    }
}

#[cfg(test)]
mod separated_tests {
    use super::*;
    use crate::{build_ui, Runtime, Size, Text};

    /// The drawn texts of `list`, in top-to-bottom order (a tall viewport, so all are built).
    fn drawn(list: &ListView<()>) -> Vec<String> {
        let runtime = Runtime::default();
        let ui = build_ui(list, Size::new(300.0, 2000.0), &runtime, &Theme::default());
        let mut rows: Vec<(f32, String)> = ui
            .scene()
            .primitives()
            .iter()
            .filter_map(|p| match p {
                frus_core::Primitive::Text { text, position, .. } => {
                    Some((position.y, text.clone()))
                }
                _ => None,
            })
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|(_, t)| t).collect()
    }

    #[test]
    fn separated_interleaves_items_and_separators_with_none_at_the_ends() {
        // Separators are Texts too, so they show up in the scene and their order can be read.
        let list: ListView<()> = ListView::separated(
            3,
            |i| Text::new(format!("item {i}")),
            |i| Text::new(format!("sep {i}")),
        )
        .height(2000.0);
        assert_eq!(
            drawn(&list),
            vec!["item 0", "sep 0", "item 1", "sep 1", "item 2"],
            "three items with a separator between each pair, none before the first or after the last"
        );
    }

    #[test]
    fn separated_of_one_item_has_no_separator() {
        let list: ListView<()> =
            ListView::separated(1, |i| Text::new(format!("only {i}")), |_| Text::new("sep"))
                .height(2000.0);
        assert_eq!(drawn(&list), vec!["only 0"]);
    }

    #[test]
    fn separated_of_nothing_builds_nothing() {
        let list: ListView<()> =
            ListView::separated(0, |_| Text::new("x"), |_| Text::new("sep")).height(2000.0);
        assert!(drawn(&list).is_empty());
    }
}

/// [`ListView::presence`] (milestone 983): a lazy list whose items animate in and out.
#[cfg(test)]
mod presence_tests {
    use super::*;
    use crate::ui::{build_ui, Ui};
    use crate::{Container, Runtime};
    use frus_core::{Color, Point, Primitive, Size};
    use std::cell::RefCell;
    use std::rc::Rc;

    const SIZE: Size = Size::new(200.0, 200.0);

    fn color(n: u32) -> Color {
        Color::rgb((n % 97) as f32 / 97.0, 0.5, 1.0 - (n % 89) as f32 / 89.0)
    }

    fn list(items: &[u32]) -> ListView<i32> {
        ListView::presence(
            items.to_vec(),
            |n| *n,
            |n: &u32| {
                Container::new()
                    .height(20.0)
                    .color(color(*n))
                    .on_click(*n as i32)
            },
        )
        .width(200.0)
        .height(200.0)
    }

    /// Every filled rectangle, with the opacity it is drawn at through the layers above it.
    fn rects(ui: &Ui<i32>) -> Vec<(Rect, Color, f32)> {
        fn walk(primitives: &[Primitive], opacity: f32, out: &mut Vec<(Rect, Color, f32)>) {
            for primitive in primitives {
                match primitive {
                    Primitive::Rect { rect, color, .. } => out.push((*rect, *color, opacity)),
                    Primitive::Layer {
                        primitives,
                        opacity: layer,
                        ..
                    } => walk(primitives, opacity * layer, out),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(ui.scene().primitives(), 1.0, &mut out);
        out
    }

    fn y_of(ui: &Ui<i32>, n: u32) -> Option<f32> {
        rects(ui)
            .iter()
            .find(|(_, c, o)| *c == color(n) && *o > 0.0)
            .map(|(r, _, _)| r.y)
    }

    fn message_at(ui: &Ui<i32>, point: Point) -> Option<i32> {
        ui.hit(point).and_then(|id| ui.msg_for(id))
    }

    /// One turn of the loop: built, then the clocks stepped.
    fn step(rt: &mut Runtime, tree: &dyn Widget<i32>, dt: f32) -> Ui<i32> {
        let ui = build_ui(tree, SIZE, rt, &Theme::dark());
        rt.advance_switchers(tree, dt);
        ui
    }

    /// **An item removed leaves where it was**, the rows under it closing up as it folds
    /// away and taking no tap meanwhile; then it is gone and the row under it is in its place.
    #[test]
    fn a_removed_row_folds_away_where_it_was() {
        let mut rt = Runtime::default();
        let ui = step(&mut rt, &list(&[1, 2, 3]), 0.0);
        assert_eq!(y_of(&ui, 3), Some(40.0));
        step(&mut rt, &list(&[1, 3]), 0.0);
        step(&mut rt, &list(&[1, 3]), 0.1);
        let ui = step(&mut rt, &list(&[1, 3]), 0.0);
        let y2 = y_of(&ui, 2).expect("still there, leaving");
        let y3 = y_of(&ui, 3).unwrap();
        assert_eq!(y2, 20.0, "in its place");
        assert!(y3 > 20.0 && y3 < 40.0, "the row under it moving up: {y3}");
        assert_eq!(
            message_at(&ui, Point::new(10.0, 21.0)),
            None,
            "a leaving row takes no tap"
        );
        for _ in 0..10 {
            step(&mut rt, &list(&[1, 3]), 0.1);
        }
        let ui = step(&mut rt, &list(&[1, 3]), 0.0);
        assert_eq!(y_of(&ui, 2), None, "gone");
        assert_eq!(y_of(&ui, 3), Some(20.0));
        assert_eq!(message_at(&ui, Point::new(10.0, 25.0)), Some(3));
    }

    /// **An item added unfolds into place**, pushing the rows under it down as it grows.
    #[test]
    fn an_added_row_unfolds_into_place() {
        let mut rt = Runtime::default();
        step(&mut rt, &list(&[1, 3]), 0.0);
        step(&mut rt, &list(&[1, 2, 3]), 0.0);
        step(&mut rt, &list(&[1, 2, 3]), 0.05);
        let ui = step(&mut rt, &list(&[1, 2, 3]), 0.0);
        let y3 = y_of(&ui, 3).unwrap();
        assert!(y3 > 20.0 && y3 < 40.0, "pushed down as it grows: {y3}");
        for _ in 0..10 {
            step(&mut rt, &list(&[1, 2, 3]), 0.1);
        }
        let ui = step(&mut rt, &list(&[1, 2, 3]), 0.0);
        assert_eq!(y_of(&ui, 2), Some(20.0));
        assert_eq!(y_of(&ui, 3), Some(40.0));
    }

    /// **Only the rows in view are built**, however long the list, while one leaves.
    #[test]
    fn only_the_rows_in_view_are_built() {
        let built = Rc::new(RefCell::new(Vec::new()));
        let lazy = |items: &[u32]| {
            let built = built.clone();
            ListView::presence(
                items.to_vec(),
                |n| *n,
                move |n: &u32| {
                    built.borrow_mut().push(*n);
                    Container::<i32>::new().height(20.0).color(color(*n))
                },
            )
            .width(200.0)
            .height(200.0)
        };
        let all: Vec<u32> = (0..5000).collect();
        let mut rt = Runtime::default();
        step(&mut rt, &lazy(&all), 0.0);
        let without: Vec<u32> = all.iter().copied().filter(|n| *n != 3).collect();
        built.borrow_mut().clear();
        step(&mut rt, &lazy(&without), 0.05);
        let ui = step(&mut rt, &lazy(&without), 0.0);
        let seen = built.borrow().clone();
        assert!(seen.contains(&3), "the leaving row is built while in view");
        assert!(
            seen.iter().all(|n| *n < 20),
            "only rows near the window are built: {:?}",
            seen.iter().max()
        );
        assert!(y_of(&ui, 3).is_some());
    }

    /// One turn of the loop for a list scrolled away from its start: built, the offset it
    /// asked for applied, then the clocks stepped.
    fn scrolled(rt: &mut Runtime, tree: &dyn Widget<i32>, dt: f32) -> Ui<i32> {
        let ui = step(rt, tree, dt);
        rt.apply_scroll_corrections();
        ui
    }

    /// **A row going away above the window moves nothing in it** (milestone 984): the rows
    /// in view stay where they are while it folds away out of sight, and after it has gone.
    #[test]
    fn a_row_going_above_the_window_moves_nothing_in_view() {
        let all: Vec<u32> = (0..50).collect();
        let without: Vec<u32> = all.iter().copied().filter(|n| *n != 5).collect();
        let mut rt = Runtime::default();
        step(&mut rt, &list(&all), 0.0);
        rt.scroll
            .insert(crate::interaction::WidgetId::ROOT, (0.0, 300.0));
        let ui = scrolled(&mut rt, &list(&all), 0.0);
        let y = y_of(&ui, 20).expect("row 20 in view");
        assert_eq!(y, 100.0);
        for _ in 0..12 {
            let ui = scrolled(&mut rt, &list(&without), 0.05);
            assert_eq!(y_of(&ui, 20), Some(y), "row 20 stays put while row 5 folds");
        }
        let ui = scrolled(&mut rt, &list(&without), 0.0);
        assert_eq!(y_of(&ui, 20), Some(y), "and once it is gone");
        assert_eq!(rt.scroll[&crate::interaction::WidgetId::ROOT].1, 280.0);
    }

    /// **A row arriving above the window moves nothing in it either**, and when the reader
    /// scrolls back up it is there, at its full height.
    #[test]
    fn a_row_arriving_above_the_window_moves_nothing_in_view() {
        let all: Vec<u32> = (0..50).collect();
        let mut more = all.clone();
        more.insert(5, 1000);
        let mut rt = Runtime::default();
        step(&mut rt, &list(&all), 0.0);
        rt.scroll
            .insert(crate::interaction::WidgetId::ROOT, (0.0, 300.0));
        let ui = scrolled(&mut rt, &list(&all), 0.0);
        let y = y_of(&ui, 20).unwrap();
        for _ in 0..12 {
            let ui = scrolled(&mut rt, &list(&more), 0.05);
            assert_eq!(
                y_of(&ui, 20),
                Some(y),
                "row 20 stays put while row 1000 unfolds"
            );
        }
        assert_eq!(rt.scroll[&crate::interaction::WidgetId::ROOT].1, 320.0);
        rt.scroll
            .insert(crate::interaction::WidgetId::ROOT, (0.0, 0.0));
        let ui = scrolled(&mut rt, &list(&more), 0.0);
        assert_eq!(y_of(&ui, 1000), Some(100.0));
        assert_eq!(y_of(&ui, 5), Some(120.0));
    }

    /// **With the motion turned down**, a removed row goes at once.
    #[test]
    fn with_reduced_motion_a_row_goes_at_once() {
        let mut rt = Runtime::default();
        rt.still = true;
        step(&mut rt, &list(&[1, 2, 3]), 0.0);
        step(&mut rt, &list(&[1, 3]), 0.0);
        let ui = step(&mut rt, &list(&[1, 3]), 0.0);
        assert_eq!(y_of(&ui, 2), None);
        assert_eq!(y_of(&ui, 3), Some(20.0));
    }
}
