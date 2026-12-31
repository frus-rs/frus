// SPDX-License-Identifier: MIT OR Apache-2.0
//! **What lies under an open overlay takes nothing that lands on the overlay** (milestone 861).
//!
//! A dialog's scrim, a drawer's, the window-wide barrier round a menu: the frame records each as
//! a cover over the pages, and every point query the shell routes the pointer through — the
//! wheel, a finger's drag, a long press, a hover — must leave out what was registered behind
//! it. What the overlay's own content registers is on it, and keeps working.

use crate::{
    build_ui, Container, Dialog, Flex, GestureDetector, HoverRegion, InteractiveViewer,
    OverlayPortal, PanAxis, Placement, Point, Rect, Runtime, Scene, SingleChildScrollView, Size,
    Status, Theme, Ui, Widget,
};
use frus_layout::{Dimension, Style};

const WINDOW: Size = Size::new(400.0, 800.0);
/// On the scrim, far from the dialog's panel, over the page.
const ON_SCRIM: Point = Point::new(20.0, 20.0);
/// The middle of the window: inside the dialog's panel.
const ON_PANEL: Point = Point::new(200.0, 400.0);

/// A box that registers itself in every registry a widget can reach from the generic walk: a
/// long press, a drag (a slider's), a drag source, a drop target, a reorderable, a raw pointer
/// listener, a hover region and a pan.
struct Probe {
    width: f32,
    height: f32,
}

fn probe(width: f32, height: f32) -> Probe {
    Probe { width, height }
}

impl Widget<u8> for Probe {
    fn style(&self) -> Style {
        Style {
            width: Dimension::Length(self.width),
            height: Dimension::Length(self.height),
            flex_shrink: 0.0,
            ..Style::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<u8>>] {
        &[]
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<u8> {
        None
    }

    fn on_long_press(&self) -> Option<u8> {
        Some(7)
    }

    fn draggable(&self) -> bool {
        true
    }

    fn drag_payload(&self) -> Option<u64> {
        Some(1)
    }

    fn drop_zone(&self) -> bool {
        true
    }

    fn reorder_index(&self) -> Option<usize> {
        Some(0)
    }

    fn pointer_listener(&self) -> bool {
        true
    }

    fn hover_region(&self) -> Option<HoverRegion> {
        Some(HoverRegion::default())
    }

    fn pan_axis(&self) -> Option<PanAxis> {
        Some(PanAxis::Free)
    }
}

/// A page that scrolls, the whole window of it, with a probe filling its content.
fn page() -> SingleChildScrollView<u8> {
    SingleChildScrollView::new()
        .width(WINDOW.width)
        .height(WINDOW.height)
        .child(probe(WINDOW.width, 2000.0))
}

/// What the dialog holds: a short list that scrolls, with a probe in it.
fn panel() -> SingleChildScrollView<u8> {
    SingleChildScrollView::new()
        .width(200.0)
        .height(100.0)
        .child(probe(200.0, 1000.0))
}

fn ui_of(root: &dyn Widget<u8>) -> Ui<u8> {
    build_ui(root, WINDOW, &Runtime::default(), &Theme::default())
}

/// The page, with a dialog over it when `open`; one that a press on the scrim closes when
/// `dismissible`.
fn dialog_over_page(open: bool, dismissible: bool) -> Ui<u8> {
    let dialog = Dialog::new(open).child(panel());
    let dialog = if dismissible {
        dialog.on_dismiss(9u8)
    } else {
        dialog
    };
    ui_of(&dialog.body(page()))
}

/// Every point query the shell routes the pointer through, and whether it answered at `at`.
fn answers(ui: &Ui<u8>, at: Point) -> Vec<(&'static str, bool)> {
    vec![
        ("scroll_hit", ui.scroll_hit(at).is_some()),
        ("scroll_chain", ui.scroll_chain(at).next().is_some()),
        ("long_press_at", ui.long_press_at(at).is_some()),
        (
            "long_press_target_at",
            ui.long_press_target_at(at).is_some(),
        ),
        ("draggable_at", ui.draggable_at(at).is_some()),
        ("drag_source_at", ui.drag_source_at(at).is_some()),
        ("drop_zone_at", ui.drop_zone_at(at).is_some()),
        ("reorderable_at", ui.reorderable_at(at).is_some()),
        ("reorderables_at", ui.reorderables_at(at).next().is_some()),
        (
            "pointer_listeners_at",
            !ui.pointer_listeners_at(at).is_empty(),
        ),
        (
            "wheel_listeners_at",
            !ui.wheel_listeners_at(at, |_| false).is_empty(),
        ),
        ("hover_regions_at", !ui.hover_regions_at(at).is_empty()),
        ("pan_at", ui.pan_at(at).is_some()),
    ]
}

fn leaking(ui: &Ui<u8>, at: Point) -> Vec<&'static str> {
    answers(ui, at)
        .into_iter()
        .filter_map(|(name, answered)| answered.then_some(name))
        .collect()
}

fn missing(ui: &Ui<u8>, at: Point) -> Vec<&'static str> {
    answers(ui, at)
        .into_iter()
        .filter_map(|(name, answered)| (!answered).then_some(name))
        .collect()
}

/// The fixture works: with no dialog, every query finds the page under the scrim's point.
#[test]
fn with_the_dialog_closed_the_page_answers_everywhere() {
    let ui = dialog_over_page(false, true);
    assert_eq!(missing(&ui, ON_SCRIM), Vec::<&str>::new());
    assert_eq!(missing(&ui, ON_PANEL), Vec::<&str>::new());
}

/// **The bug**: the wheel over a dialog's scrim scrolled the page behind it, and a finger
/// dragged it, held it, hovered it.
#[test]
fn an_open_dialog_keeps_the_page_behind_its_scrim_still() {
    let ui = dialog_over_page(true, true);
    assert_eq!(
        leaking(&ui, ON_SCRIM),
        Vec::<&str>::new(),
        "the page under the scrim answered"
    );
}

/// What the dialog holds is on the cover, not behind it: its own list scrolls, and the
/// innermost thing under the point is the dialog's, not the page's.
#[test]
fn what_the_dialog_holds_keeps_working() {
    let ui = dialog_over_page(true, true);
    assert_eq!(missing(&ui, ON_PANEL), Vec::<&str>::new());
    let area = ui.scroll_hit(ON_PANEL).expect("the dialog's list");
    assert!(
        area.viewport.width <= 200.0 + 0.5,
        "the dialog's own list, not the page: {:?}",
        area.viewport
    );
    assert_eq!(
        ui.scroll_chain(ON_PANEL).count(),
        1,
        "the page behind the panel is not in the chain either"
    );
}

/// A dialog that must be answered — no message on its scrim — covers the window all the same:
/// a press there reaches nothing behind it, and the point queries find nothing either.
#[test]
fn a_dialog_that_must_be_answered_covers_the_window_too() {
    let ui = dialog_over_page(true, false);
    assert_eq!(leaking(&ui, ON_SCRIM), Vec::<&str>::new());
    assert_eq!(missing(&ui, ON_PANEL), Vec::<&str>::new());
    assert!(
        ui.over_overlay(ON_SCRIM),
        "the scrim is the overlay's, not the page's"
    );
    assert_eq!(
        ui.top_dismiss(),
        None,
        "and Escape still has nothing to send"
    );
}

/// A button under the scrim of a dialog with no dismissal stays out of reach of a press.
#[test]
fn a_press_on_the_scrim_of_a_dialog_that_must_be_answered_reaches_nothing() {
    let button =
        || GestureDetector::new(Container::<u8>::new().width(400.0).height(800.0)).on_tap(3u8);
    for (open, reachable) in [(false, true), (true, false)] {
        let ui = ui_of(&Dialog::new(open).child(panel()).body(button()));
        let message = ui.hit(ON_SCRIM).and_then(|id| ui.msg_for(id));
        assert_eq!(
            message.is_some(),
            reachable,
            "open: {open}, the page's button answered: {message:?}"
        );
    }
}

/// A drawer whose scrim does not close it holds the page still as well (the scaffold's
/// `drawer_barrier_dismissible(false)`).
#[test]
fn a_drawer_that_refuses_to_close_on_its_scrim_still_covers_the_page() {
    let tree = crate::MediaQuery::new(WINDOW).scope(|| {
        crate::Scaffold::<u8>::new()
            .drawer_barrier_dismissible(false)
            .drawer(Container::new().width(200.0).height(100.0), true, 4u8)
            .body(GestureDetector::new(Container::new().width(400.0).height(800.0)).on_tap(3u8))
            .build()
    });
    let ui = ui_of(tree.as_ref());
    // Far from the panel, on the scrim, over the page's button.
    let on_scrim = Point::new(380.0, 400.0);
    assert_eq!(ui.hit(on_scrim).and_then(|id| ui.msg_for(id)), None);
    assert!(ui.hit(on_scrim).is_some(), "the scrim takes the press");
}

/// The wheel zooms an interactive viewer: not one under a dialog's scrim.
#[test]
fn an_interactive_viewer_behind_a_dialog_neither_zooms_nor_pans() {
    let viewer = || {
        InteractiveViewer::<u8>::new()
            .width(WINDOW.width)
            .height(WINDOW.height)
            .child(Container::new().width(400.0).height(800.0))
    };
    let closed = ui_of(&Dialog::new(false).child(panel()).body(viewer()));
    assert!(
        closed.interactive_at(ON_SCRIM).is_some(),
        "the fixture works"
    );
    let open = ui_of(&Dialog::new(true).child(panel()).body(viewer()));
    assert!(open.interactive_at(ON_SCRIM).is_none());
}

/// A row that swipes away does not, under a dialog's scrim.
#[test]
fn a_dismissible_row_behind_a_dialog_does_not_swipe() {
    // A dismissible is a stack, laid out as a leaf: it is given its height.
    let row = || {
        Flex::<u8>::column().width(WINDOW.width).child(
            crate::dismiss::Dismissible::<u8>::new(Container::new().height(WINDOW.height))
                .height(WINDOW.height)
                .on_dismiss(5u8),
        )
    };
    let closed = ui_of(&Dialog::new(false).child(panel()).body(row()));
    assert!(
        closed.dismissable_at(ON_SCRIM).is_some(),
        "the fixture works"
    );
    let open = ui_of(&Dialog::new(true).child(panel()).body(row()));
    assert!(open.dismissable_at(ON_SCRIM).is_none());
}

/// An anchored menu: a trigger with a panel below it that traps the focus, as every menu of
/// the library does, and that a press outside closes.
struct TrapMenu {
    anchor: Vec<Box<dyn Widget<u8>>>,
    panel: Box<dyn Widget<u8>>,
    traps: bool,
}

fn trap_menu(traps: bool) -> TrapMenu {
    TrapMenu {
        anchor: vec![Box::new(Container::new().width(100.0).height(40.0))],
        panel: Box::new(
            Container::new()
                .width(150.0)
                .height(100.0)
                .child(probe(150.0, 100.0)),
        ),
        traps,
    }
}

impl Widget<u8> for TrapMenu {
    fn style(&self) -> Style {
        Style {
            flex_direction: frus_layout::FlexDirection::Column,
            ..Style::default()
        }
    }

    fn children(&self) -> &[Box<dyn Widget<u8>>] {
        &self.anchor
    }

    fn paint(&self, _bounds: Rect, _status: Status, _theme: &Theme, _scene: &mut Scene) {}

    fn on_click(&self) -> Option<u8> {
        None
    }

    fn overlay(&self) -> Option<(&dyn Widget<u8>, Placement)> {
        Some((self.panel.as_ref(), Placement::Below))
    }

    fn overlay_dismiss(&self) -> Option<u8> {
        Some(9)
    }

    fn overlay_traps_focus(&self) -> bool {
        self.traps
    }
}

/// A page with `over` at its top and a long list under it.
fn under(over: impl Widget<u8> + 'static) -> Flex<u8> {
    Flex::<u8>::column().child(over).child(
        SingleChildScrollView::new()
            .width(WINDOW.width)
            .height(WINDOW.height - 40.0)
            .child(probe(WINDOW.width, 2000.0)),
    )
}

/// Far from the menu, over the page's list.
const FAR: Point = Point::new(300.0, 600.0);

/// An anchored menu's window-wide barrier keeps the page behind it still, as the reference's
/// popup route does; its own rows answer. The pointer still hovers what is behind the barrier:
/// in a menu bar, coming onto another word switches menus.
#[test]
fn an_anchored_menu_blocks_the_page_under_its_barrier() {
    let on_menu = Point::new(50.0, 80.0);
    let ui = ui_of(&under(trap_menu(true)));
    assert_eq!(leaking(&ui, FAR), vec!["hover_regions_at"]);
    assert!(
        ui.long_press_at(on_menu).is_some(),
        "the menu's own content"
    );
    assert_eq!(ui.page_holds(), 1, "a menu holds the page");
}

/// A popover — a panel that a press outside closes, and that does not trap the focus — only
/// takes that press: the page behind its barrier still scrolls, drags and hovers. Its own box
/// covers what is under it.
#[test]
fn a_popover_takes_the_press_that_closes_it_and_nothing_else() {
    let ui = ui_of(&under(trap_menu(false)));
    assert_eq!(
        missing(&ui, FAR),
        Vec::<&str>::new(),
        "the page still answers"
    );
    assert_eq!(
        ui.hit(FAR).and_then(|id| ui.msg_for(id)),
        Some(9),
        "a press outside it closes it"
    );
    assert!(
        ui.scroll_hit(Point::new(50.0, 80.0)).is_none(),
        "its box covers the page"
    );
    assert_eq!(ui.page_holds(), 0);
    // A portal with a dismissal is one as well.
    let portal = OverlayPortal::new(Container::<u8>::new().width(100.0).height(40.0))
        .overlay(
            Container::new().width(150.0).height(100.0),
            Placement::Below,
        )
        .dismiss(9u8);
    assert_eq!(missing(&ui_of(&under(portal)), FAR), Vec::<&str>::new());
}

/// A persistent rich tooltip, which a press outside closes, leaves the page scrolling under it.
#[test]
fn a_persistent_rich_tooltip_leaves_the_page_scrolling() {
    let tip = crate::RichTooltip::<u8>::new(Container::new().width(100.0).height(40.0))
        .text("Held open")
        .persistent(true, 9u8);
    let ui = ui_of(&under(tip));
    assert_eq!(missing(&ui, FAR), Vec::<&str>::new());
    assert_eq!(
        ui.hit(FAR).and_then(|id| ui.msg_for(id)),
        Some(9),
        "a press outside closes it"
    );
}

/// A drawer that closes under a swipe keeps its own drag detector, registered in the page's
/// walk before its scrim: the pointer on its panel or its scrim finds it.
#[test]
fn a_drawer_that_closes_under_a_swipe_keeps_its_drag() {
    let drawer = crate::Drawer::<u8>::new(true)
        .on_dismiss(4u8)
        .drag_to_dismiss(true)
        .panel(Container::new().width(200.0).height(100.0))
        .body(page());
    let ui = ui_of(&drawer);
    for at in [Point::new(100.0, 400.0), Point::new(380.0, 400.0)] {
        assert!(ui.pan_at(at).is_some(), "the drawer's drag at {at:?}");
        assert!(
            ui.scroll_hit(at).is_none(),
            "and the page behind it is held"
        );
    }
    assert_eq!(ui.page_holds(), 1);
}

/// A tooltip blocks nothing: the page under it, and everywhere else, still answers.
#[test]
fn a_tooltip_blocks_nothing() {
    let root = Flex::<u8>::column().child(OverlayPortal::new(page()).overlay(
        Container::new().width(100.0).height(30.0),
        Placement::Tooltip,
    ));
    let ui = ui_of(&root);
    assert_eq!(missing(&ui, ON_SCRIM), Vec::<&str>::new());
    assert_eq!(missing(&ui, ON_PANEL), Vec::<&str>::new());
}

/// A dialog over a dialog: the lower one's list is behind the upper one's scrim.
///
/// The overlay declared deeper in the tree is painted last, on top: here the dialog that is
/// the other's page.
#[test]
fn a_dialog_over_a_dialog_holds_the_lower_one_still() {
    let upper = Dialog::<u8>::new(true)
        .child(Container::new().width(100.0).height(4.0))
        .on_dismiss(2u8)
        .body(page());
    let lower = Dialog::<u8>::new(true)
        .child(panel())
        .on_dismiss(1u8)
        .body(upper);
    let alone = ui_of(
        &Dialog::<u8>::new(true)
            .child(panel())
            .on_dismiss(1u8)
            .body(page()),
    );
    // Near the top-left corner of the lower dialog's list, clear of the upper dialog's thin
    // panel in the middle of the window.
    let on_lower_list = Point::new(105.0, 353.0);
    let list = alone
        .scroll_hit(on_lower_list)
        .expect("the fixture: the list is there");
    assert!(list.viewport.width <= 200.5, "{:?}", list.viewport);
    let ui = ui_of(&lower);
    assert!(
        ui.scroll_hit(on_lower_list).is_none(),
        "the lower dialog's list scrolled under the upper scrim"
    );
    assert_eq!(leaking(&ui, ON_SCRIM), Vec::<&str>::new());
}
