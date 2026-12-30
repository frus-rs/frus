// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Widgets that take the room they are given take it under a parent with no size of its own
//! (milestone 1048): the application's root is one, and so is a column.

use frus_core::{Color, Primitive, TextureId};
use frus_widgets::{
    build_ui, AspectRatio, Carousel, Column, Container, DraggableScrollableSheet, Expanded,
    Navigator, OverflowBox, OverlayPortal, Row, Runtime, Sidebar, SingleChildScrollView, Size,
    SizedBox, Texture, Theme, Widget,
};

const RED: Color = Color::rgb(1.0, 0.0, 0.0);

/// The box of what is painted red when `page` is what the application shows, in a window of
/// 400×300.
fn shown(page: impl Widget<()> + 'static) -> [f32; 4] {
    // What the application puts around its pages.
    let root = OverlayPortal::new(page);
    let ui = build_ui(
        &root,
        Size::new(400.0, 300.0),
        &Runtime::default(),
        &Theme::default(),
    );
    red(ui.scene().primitives()).expect("something red")
}

/// The first red box, in a layer of its own (a carousel's items) or not.
fn red(primitives: &[Primitive]) -> Option<[f32; 4]> {
    primitives.iter().find_map(|p| match p {
        Primitive::Rect { rect, color, .. } if *color == RED => {
            Some([rect.x, rect.y, rect.width, rect.height])
        }
        Primitive::Layer { primitives, .. } => red(primitives),
        _ => None,
    })
}

/// What a video and a camera preview are.
fn texture() -> Texture {
    Texture::new(TextureId::from_u64(u64::MAX)).background(RED)
}

fn header() -> Container<()> {
    Container::new().width(400.0).height(50.0)
}

const WINDOW: [f32; 4] = [0.0, 0.0, 400.0, 300.0];

#[test]
fn a_texture_alone_is_the_whole_page() {
    assert_eq!(shown(texture()), WINDOW);
    assert_eq!(shown(OverlayPortal::new(texture())), WINDOW);
    assert_eq!(shown(Column::new().child(texture())), WINDOW);
    assert_eq!(
        shown(Container::new().padding(10.0).child(texture())),
        [10.0, 10.0, 380.0, 280.0]
    );
}

#[test]
fn a_texture_takes_the_room_only_where_it_was_given_no_size() {
    assert_eq!(shown(texture().width(100.0)), [0.0, 0.0, 100.0, 300.0]);
    assert_eq!(shown(texture().height(80.0)), [0.0, 0.0, 400.0, 80.0]);
    assert_eq!(
        shown(SizedBox::new(texture()).width(200.0).height(100.0)),
        [0.0, 0.0, 200.0, 100.0]
    );
    let below = Column::new()
        .child(header())
        .child(Expanded::new(texture()));
    assert_eq!(shown(below), [0.0, 50.0, 400.0, 250.0]);
    let beside = Row::new()
        .child(Container::new().width(100.0).height(60.0))
        .child(Expanded::new(texture()));
    assert_eq!(shown(beside), [100.0, 0.0, 300.0, 300.0]);
    let scrolled = Column::new().child(header()).child(texture().height(70.0));
    assert_eq!(
        shown(SingleChildScrollView::new().child(scrolled)),
        [0.0, 50.0, 400.0, 70.0]
    );
}

#[test]
fn a_ratio_is_kept_across_the_whole_width() {
    let film = || AspectRatio::new(2.0).child(texture());
    assert_eq!(shown(film()), [0.0, 0.0, 400.0, 200.0]);
    assert_eq!(shown(Column::new().child(film())), [0.0, 0.0, 400.0, 200.0]);
    assert_eq!(
        shown(SizedBox::new(film()).width(100.0)),
        [0.0, 0.0, 100.0, 50.0]
    );
}

#[test]
fn a_page_that_frames_another_takes_the_room_too() {
    let page = || Container::new().color(RED).flex(1.0);
    assert_eq!(shown(Navigator::new(0, page()).expand()), WINDOW);
    let sidebar = Sidebar::new(0, |_| ()).body(page());
    assert_eq!(shown(sidebar), WINDOW);
    // Half the window, from its bottom edge.
    let sheet = DraggableScrollableSheet::new(Container::new().color(RED).height(500.0));
    assert_eq!(shown(sheet)[1], 150.0);
    // About the middle of the window.
    let square = Container::new().color(RED).width(50.0).height(50.0);
    assert_eq!(shown(OverflowBox::new(square)), [175.0, 125.0, 50.0, 50.0]);
    let carousel = Carousel::uncontained(1, 120.0, |_| texture());
    assert_eq!(shown(carousel)[2], 112.0, "an item, less its margins");
}
