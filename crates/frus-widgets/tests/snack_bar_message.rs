// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! A snack bar's message goes on to the next line instead of past the edge (milestone 1041).

use frus_core::{Color, Primitive, Rect, Size};
use frus_widgets::{
    build_ui, Runtime, ScaffoldMessenger, SnackBar, SnackBarBehavior, SnackBarPosition, Theme,
};

const MARK: Color = Color {
    r: 0.5,
    g: 0.0,
    b: 1.0,
    a: 1.0,
};
const LONG: &str = "Notifications need an application that brings them, such as ntfy.";
const PAGE: Size = Size {
    width: 360.0,
    height: 300.0,
};

/// The bar, and the box its message is given.
fn laid(bar: SnackBar<()>, position: SnackBarPosition) -> (Rect, Rect) {
    let host = ScaffoldMessenger::new(position).toast(bar.background(MARK));
    let ui = build_ui(&host, PAGE, &Runtime::default(), &Theme::light());
    let primitives = ui.scene().primitives();
    let bar = primitives.iter().find_map(|p| match p {
        Primitive::Rect { rect, color, .. } if *color == MARK => Some(*rect),
        _ => None,
    });
    let text = primitives.iter().find_map(|p| match p {
        Primitive::Text {
            position,
            max_width,
            soft_wrap: true,
            ..
        } => Some(Rect::new(position.x, position.y, max_width.unwrap(), 0.0)),
        _ => None,
    });
    (bar.unwrap(), text.unwrap())
}

#[test]
fn a_long_message_wraps_and_the_bar_grows() {
    for behavior in [SnackBarBehavior::Fixed, SnackBarBehavior::Floating] {
        for position in [
            SnackBarPosition::BottomStart,
            SnackBarPosition::BottomCenter,
        ] {
            let (short, _) = laid(SnackBar::new("Saved").behavior(behavior), position);
            let (bar, text) = laid(SnackBar::new(LONG).behavior(behavior), position);
            let what = format!("{behavior:?} {position:?}: {bar:?}, {text:?}");
            assert!(bar.x >= 0.0 && bar.x + bar.width <= PAGE.width, "{what}");
            assert!(text.x + text.width <= bar.x + bar.width, "{what}");
            // Two lines or more, and it stands on the same edge.
            assert!(bar.height > short.height + 12.0, "{what}");
            let bottom = |r: Rect| r.y + r.height;
            assert!((bottom(bar) - bottom(short)).abs() < 1.0, "{what}");
            assert!(short.width < 200.0, "a short one keeps its own width");
        }
    }
}

#[test]
fn it_leaves_their_room_to_the_controls() {
    let bar = || SnackBar::new(LONG).behavior(SnackBarBehavior::Floating);
    let (_, alone) = laid(bar(), SnackBarPosition::BottomStart);
    let (bar, beside) = laid(
        bar().action("Undo", ()).close_icon(()),
        SnackBarPosition::BottomStart,
    );
    assert!(beside.width < alone.width - 80.0, "{alone:?} {beside:?}");
    assert!(bar.x + bar.width <= PAGE.width, "{bar:?}");
}
