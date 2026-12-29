// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The status bar's icons are read on the app bar's own colour (milestone 1039): the clock over
//! a black bar is light in a light theme.

use frus_core::{Color, Point, Size};
use frus_widgets::{
    build_ui, AnnotatedRegion, AppBar, Brightness, Container, Runtime, Scaffold,
    SystemUiOverlayStyle, Text, Theme,
};

fn icons(bar: AppBar<()>) -> Option<Brightness> {
    let ui = build_ui(
        &Scaffold::new()
            .size(400.0, 200.0)
            .app_bar(bar)
            .body(Text::new("Body")),
        Size::new(400.0, 200.0),
        &Runtime::default(),
        &Theme::light(),
    );
    let style = ui.system_ui_style(Point::new(200.0, 0.5), Point::new(200.0, 199.5));
    assert_eq!(style.status_bar_color, None, "its colour is the bar's own");
    style.status_bar_icons
}

fn bar() -> AppBar<()> {
    AppBar::new().title(Text::new("Title"))
}

#[test]
fn they_are_read_on_an_opaque_bar() {
    assert_eq!(
        icons(bar().background(Color::BLACK)),
        Some(Brightness::Light)
    );
    assert_eq!(
        icons(bar().background(Color::WHITE)),
        Some(Brightness::Dark)
    );
}

#[test]
fn a_bar_that_shows_what_is_under_it_says_nothing() {
    assert_eq!(icons(bar()), None);
    let clear = Color::rgba(0.0, 0.0, 0.0, 0.5);
    assert_eq!(icons(bar().background(clear)), None);
}

#[test]
fn a_region_in_the_bar_has_the_last_word() {
    let dark = SystemUiOverlayStyle::NONE.status_bar_icons(Brightness::Dark);
    let picture = AnnotatedRegion::new(dark, Container::new().width(400.0).height(64.0));
    let bar = AppBar::new()
        .background(Color::BLACK)
        .flexible_space(picture);
    assert_eq!(icons(bar), Some(Brightness::Dark));
}

/// Saying something of a subtree does not move it: a child as wide as its parent stays so.
#[test]
fn what_only_speaks_of_its_child_has_its_box() {
    use frus_widgets::{DeviceOrientation, PreferredOrientations, SensitiveContent, Widget};
    let child = || {
        Container::<()>::new()
            .width_fraction(1.0)
            .height(50.0)
            .margin(10.0)
            .padding(5.0)
            .color(Color::BLACK)
    };
    let boxes = |root: &dyn Widget<()>| {
        let ui = build_ui(
            root,
            Size::new(400.0, 200.0),
            &Runtime::default(),
            &Theme::light(),
        );
        let boxes: Vec<_> = ui
            .scene()
            .primitives()
            .iter()
            .filter_map(|p| match p {
                frus_core::Primitive::Rect { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();
        boxes
    };
    let in_a_column = |widget: Box<dyn Widget<()>>| {
        let column = frus_widgets::Flex::column().width(400.0).child(widget);
        boxes(&column)
    };
    let alone = in_a_column(Box::new(child()));
    assert!(alone.iter().any(|r| r.width > 300.0), "{alone:?}");
    let region = AnnotatedRegion::new(SystemUiOverlayStyle::NONE, child());
    assert_eq!(in_a_column(Box::new(region)), alone);
    let upright = PreferredOrientations::new([DeviceOrientation::PortraitUp], child());
    assert_eq!(in_a_column(Box::new(upright)), alone);
    assert_eq!(in_a_column(Box::new(SensitiveContent::new(child()))), alone);
}
