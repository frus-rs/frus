// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Milestone 860: **Back closes the topmost overlay, and only that.**
//!
//! A menu, a dialog, a sheet, a drawer, a popup, a dropdown, a search view, a palette: while
//! one is open, the system's Back (Android's button or gesture, through the shell's handling
//! of the key), Escape on a desktop and the back swipe from the leading edge each close it,
//! and the page under it stays. The next Back leaves the page.
//!
//! Each overlay kind is opened here on a pushed page of a router, through the shell's frame
//! (`Driver`). On the phone, before milestone 860, one Back closed a context menu opened by a
//! long press **and** popped the page: the menu had been given no dismissal, so nothing stood
//! between Back and the router.

use frus_widgets::{
    component, AlertDialog, BottomSheet, BuildContext, Callback, Column, CommandPalette,
    CommandPaletteState, Container, ContextMenu, ContextMenuState, CupertinoActionSheet,
    CupertinoAlertDialog, Dialog, Drawer, DropdownButton, DropdownMenu, FabMenu, GoRoute, GoRouter,
    Icons, MenuAnchor, MenuBar, MenuItem, MenuPath, OpenContainer, OverlayPortal, PaletteCommand,
    Placement, Point, PopupMenuButton, SearchAnchor, SubmenuButton, Text, Widget,
};

use crate::app::testing::Driver;
use crate::FrusApp;

/// What every overlay here shows while it is open.
const INSIDE: &str = "Inside the overlay";

/// An overlay kind: built open or shut, with what closes it.
type Make = fn(bool, Callback) -> Box<dyn Widget>;

fn page() -> Container {
    Container::new()
        .width(200.0)
        .height(60.0)
        .child(Text::new("The page"))
}

fn nothing() -> Callback {
    Callback::new(|| {})
}

/// Every overlay kind the widgets offer, open or shut, closed by `close`.
fn kinds() -> Vec<(&'static str, Make)> {
    vec![
        ("Dialog", |open, close| {
            Box::new(
                Dialog::new(open)
                    .on_dismiss(close)
                    .child(Text::new(INSIDE))
                    .body(page()),
            )
        }),
        ("AlertDialog", |open, close| {
            Box::new(
                AlertDialog::new(open)
                    .title(INSIDE)
                    .on_dismiss(close)
                    .body(page()),
            )
        }),
        ("CupertinoAlertDialog", |open, close| {
            Box::new(
                CupertinoAlertDialog::new(open)
                    .title(INSIDE)
                    .on_dismiss(close)
                    .body(page()),
            )
        }),
        ("CupertinoActionSheet", |open, close| {
            Box::new(
                CupertinoActionSheet::new(open)
                    .title(INSIDE)
                    .on_dismiss(close)
                    .body(page()),
            )
        }),
        ("BottomSheet", |open, close| {
            Box::new(
                BottomSheet::new(open)
                    .sheet(Text::new(INSIDE))
                    .on_dismiss(close)
                    .body(page()),
            )
        }),
        ("Drawer", |open, close| {
            Box::new(
                Drawer::new(open)
                    .panel(Text::new(INSIDE))
                    .on_dismiss(close)
                    .body(page()),
            )
        }),
        ("PopupMenuButton", |open, close| {
            Box::new(PopupMenuButton::new(page(), open, close).item(INSIDE, nothing()))
        }),
        ("MenuAnchor", |open, close| {
            Box::new(MenuAnchor::new(page(), open, close).content(Text::new(INSIDE)))
        }),
        ("ContextMenu", |open, close| {
            let state = if open {
                ContextMenuState::open_at(Point::new(60.0, 120.0))
            } else {
                ContextMenuState::closed()
            };
            Box::new(
                ContextMenu::new(page(), &state, move |s: ContextMenuState| {
                    if !s.is_open() {
                        close.call();
                    }
                })
                .item(MenuItem::new(INSIDE, nothing())),
            )
        }),
        ("MenuBar", |open, close| {
            let path = if open {
                MenuPath::from_indices([0])
            } else {
                MenuPath::default()
            };
            Box::new(
                MenuBar::new(&path, move |p: MenuPath| {
                    if !p.is_open() {
                        close.call();
                    }
                })
                .menu(SubmenuButton::new("File").item(MenuItem::new(INSIDE, nothing()))),
            )
        }),
        ("DropdownButton", |open, close| {
            Box::new(DropdownButton::new("Pick", close).options(open, &[INSIDE], |_| {}))
        }),
        ("DropdownMenu", |open, close| {
            Box::new(DropdownMenu::new("", open, |_| {}, close).options(&[INSIDE], |_| {}))
        }),
        ("CommandPalette", |open, close| {
            let state = if open {
                CommandPaletteState::opened()
            } else {
                CommandPaletteState::closed()
            };
            Box::new(
                CommandPalette::new(page(), &state, move |s: CommandPaletteState| {
                    if !s.is_open() {
                        close.call();
                    }
                })
                .commands([PaletteCommand::new(INSIDE, nothing())]),
            )
        }),
        ("SearchAnchor", |open, close| {
            Box::new(
                SearchAnchor::new(open, "")
                    .suggestion(Text::new(INSIDE))
                    .on_close(close),
            )
        }),
        ("OpenContainer", |open, close| {
            Box::new(
                OpenContainer::new(open, Text::new("Closed"), Text::new(INSIDE)).on_close(close),
            )
        }),
        ("FabMenu", |open, close| {
            Box::new(FabMenu::new(open, close).item(Icons::ADD, INSIDE, nothing()))
        }),
        ("OverlayPortal", |open, close| {
            let portal = OverlayPortal::new(page());
            Box::new(if open {
                portal
                    .overlay(Text::new(INSIDE), Placement::Below)
                    .dismiss(close)
            } else {
                portal
            })
        }),
    ]
}

/// A router whose second page holds `make`'s overlay, open until it is closed.
fn driver(make: Make) -> (Driver<FrusApp>, GoRouter) {
    frus_widgets::__use_memory_prefs();
    let router = GoRouter::new(vec![
        GoRoute::new("/", |_, _| Text::new("Home")),
        GoRoute::new("/page", move |_, _| {
            component(move |cx: &BuildContext| {
                let open = cx.use_state(|| true);
                let shown = open.get();
                let close = Callback::new(move || open.set(false));
                Box::new(Column::new().child(make(shown, close))) as Box<dyn Widget>
            })
        }),
    ])
    .animate(false);
    let mut d = Driver::new(FrusApp::router(router.clone()), 800.0, 900.0);
    settle(&mut d);
    router.push("/page");
    settle(&mut d);
    (d, router)
}

fn settle(driver: &mut Driver<FrusApp>) {
    for _ in 0..40 {
        driver.frame(1.0 / 60.0);
    }
}

fn shows(driver: &Driver<FrusApp>, text: &str) -> bool {
    driver.texts().iter().any(|(shown, _)| shown == text)
}

/// **The system's Back closes the overlay and leaves the page**; the next Back leaves it.
#[test]
fn back_closes_the_topmost_overlay_and_keeps_the_page() {
    let mut failed = Vec::new();
    for (kind, make) in kinds() {
        let (mut d, router) = driver(make);
        assert!(shows(&d, INSIDE), "{kind}: open: {:?}", d.texts());
        d.back_key();
        settle(&mut d);
        let closed = !shows(&d, INSIDE);
        let stayed = router.location() == "/page";
        d.back_key();
        settle(&mut d);
        let left = router.location() == "/";
        if !(closed && stayed && left) {
            failed.push(format!(
                "{kind}: closed {closed}, page stayed {stayed}, then left {left}"
            ));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// **Escape closes the overlay and leaves the page**, as a desktop's does.
#[test]
fn escape_closes_the_topmost_overlay_and_keeps_the_page() {
    let mut failed = Vec::new();
    for (kind, make) in kinds() {
        let (mut d, router) = driver(make);
        d.escape();
        settle(&mut d);
        let closed = !shows(&d, INSIDE);
        let stayed = router.location() == "/page";
        if !(closed && stayed) {
            failed.push(format!("{kind}: closed {closed}, page stayed {stayed}"));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// **The back swipe does not take the page from under an open overlay**: a press on the
/// leading edge lands on the overlay's barrier, and the page stays.
#[test]
fn the_back_swipe_leaves_a_page_with_an_open_overlay() {
    let mut failed = Vec::new();
    for (kind, make) in kinds() {
        let (mut d, router) = driver(make);
        let y = 450.0;
        d.press(Point::new(4.0, y));
        for x in [40.0, 120.0, 300.0, 600.0] {
            d.frame(1.0 / 60.0);
            d.move_to(Point::new(x, y));
        }
        d.release(Point::new(600.0, y));
        settle(&mut d);
        if router.location() != "/page" {
            failed.push(format!("{kind}: the swipe took the page away"));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
