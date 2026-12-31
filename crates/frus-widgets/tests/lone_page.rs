// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Widgets that take the room they are given take it under a parent with no size of its own
//! (milestone 1048): the application's root is one, and so is a column.

use frus_core::{Color, Primitive, TextureId};
use frus_widgets::{
    build_deferred, build_ui, Align, AspectRatio, BuildContext, Callback, Carousel, Column,
    Component, Container, DraggableScrollableSheet, Expanded, Navigator, OverflowBox,
    OverlayPortal, Positioned, Row, Runtime, Sidebar, SingleChildScrollView, Size, SizedBox, Stack,
    StackFit, StatelessWidget, Texture, Theme, Widget,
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

/// Beside others in a line, it takes what they leave, first or last (milestone 1050): it was
/// as long as the line, and ran past its end.
#[test]
fn a_texture_beside_others_takes_what_they_leave() {
    let after = Column::new().child(header()).child(texture());
    assert_eq!(shown(after), [0.0, 50.0, 400.0, 250.0]);
    let between = Column::new()
        .child(header())
        .child(texture())
        .child(header());
    assert_eq!(shown(between), [0.0, 50.0, 400.0, 200.0]);
    let two = Column::new()
        .spacing(20.0)
        .child(texture())
        .child(texture());
    assert_eq!(shown(two), [0.0, 0.0, 400.0, 140.0]);
    let aside = Container::new().width(100.0).height(60.0);
    let row = Row::new().child(aside).child(texture());
    assert_eq!(shown(row), [100.0, 0.0, 300.0, 300.0]);
    // A size it was given stands.
    let sized = Column::new().child(header()).child(texture().height(70.0));
    assert_eq!(shown(sized), [0.0, 50.0, 400.0, 70.0]);
}

/// So does what holds one and has no size of its own.
#[test]
fn what_holds_a_texture_takes_what_is_left_too() {
    let beside = |page: Box<dyn Widget<()>>| shown(Column::new().child(header()).child(page));
    let padded = Container::new().padding(10.0).child(texture());
    assert_eq!(beside(Box::new(padded)), [10.0, 60.0, 380.0, 230.0]);
    let nested = Column::new().child(header()).child(texture());
    assert_eq!(beside(Box::new(nested)), [0.0, 100.0, 400.0, 200.0]);
    let aside = Container::new().width(100.0).height(60.0);
    let row = Row::new().child(aside).child(Expanded::new(texture()));
    assert_eq!(beside(Box::new(row)), [100.0, 50.0, 300.0, 250.0]);
    // A box with a size, or a ratio, keeps it.
    let boxed = Container::new().height(80.0).child(texture());
    assert_eq!(beside(Box::new(boxed)), [0.0, 50.0, 400.0, 80.0]);
    let film = AspectRatio::new(4.0).child(texture());
    assert_eq!(beside(Box::new(film)), [0.0, 50.0, 400.0, 100.0]);
}

/// The boxes painted red that `page` shows once scrolled through, from its top.
fn scrolled<Msg: Clone + 'static>(
    page: impl Widget<Msg> + 'static,
    runtime: &Runtime,
) -> Vec<[f32; 4]> {
    let root = OverlayPortal::new(SingleChildScrollView::new().child(page));
    let (window, theme) = (Size::new(400.0, 300.0), Theme::default());
    build_deferred(&root, &theme, runtime);
    let ui = build_ui(&root, window, runtime, &theme);
    let boxes = ui.scene().primitives().iter().filter_map(|p| match p {
        Primitive::Rect { rect, color, .. } if *color == RED && rect.height > 0.0 => {
            Some([rect.x, rect.y, rect.width, rect.height])
        }
        _ => None,
    });
    boxes.collect()
}

/// Where there is no end to the line, it is as high as its picture is wide (milestone 1051), at
/// 16:9 before the first one. Without that it had no height, and was not seen.
#[test]
fn a_texture_in_a_scrolled_column_keeps_its_proportions() {
    let runtime = Runtime::default();
    let end = || Container::new().color(RED).height(30.0);
    let post = |page: Box<dyn Widget<()>>| Column::new().child(header()).child(page).child(end());
    let film = [0.0, 50.0, 400.0, 225.0];
    assert_eq!(
        scrolled(post(Box::new(texture())), &runtime),
        [film, [0.0, 275.0, 400.0, 30.0]]
    );
    // A list of posts, a video under its controls.
    let stack = Stack::new().layer(texture());
    let list = Column::new()
        .child(post(Box::new(stack)))
        .child(post(Box::new(
            Container::new().padding(8.0).child(texture()),
        )));
    let shown = scrolled(list, &runtime);
    assert_eq!(shown[0], film);
    assert_eq!(shown[1][1], 275.0);
    assert_eq!(shown[2], [8.0, 363.0, 384.0, 216.0]);
    assert_eq!(
        scrolled::<()>(texture(), &runtime),
        [[0.0, 0.0, 400.0, 225.0]]
    );
    let boxed = SizedBox::<()>::new(texture()).width(160.0);
    assert_eq!(scrolled(boxed, &runtime)[0][2..], [160.0, 90.0]);
}

/// The first picture gives its own, from one frame to the next of the same page.
#[test]
fn the_first_frame_of_a_texture_gives_its_proportions() {
    struct Film(TextureId);
    impl StatelessWidget for Film {
        fn build(&self, _: &BuildContext) -> Box<dyn Widget> {
            Box::new(Texture::new(self.0).background(RED))
        }
    }
    let frames = frus_core::textures().create();
    let runtime = Runtime::default();
    let id = frames.id();
    let page = || {
        let header = Container::<Callback>::new().height(50.0);
        Column::new()
            .child(header)
            .child(Component::stateless(Film(id)))
    };
    assert_eq!(scrolled(page(), &runtime)[0][3], 225.0);
    frames.push_rgba(2, 1, &[0; 8]).unwrap();
    assert_eq!(scrolled(page(), &runtime)[0][3], 200.0);
    frames.push_rgba(1, 2, &[0; 8]).unwrap();
    assert_eq!(scrolled(page(), &runtime)[0][3], 800.0);
}

/// Beside others in a row, a box with a ratio takes the width they leave, and no more than the
/// height of the row allows (milestone 1051): it took the whole width, and ran past the end.
#[test]
fn a_ratio_in_a_row_fits_the_room_left() {
    let film = |ratio: f32| AspectRatio::new(ratio).child(texture());
    let aside = || Container::new().width(100.0).height(60.0);
    let place = |row: Row<()>| shown(row.cross_axis_alignment(Align::Start));
    let wide = Row::new().child(aside()).child(film(2.0));
    assert_eq!(place(wide), [100.0, 0.0, 300.0, 150.0]);
    let high = Row::new().child(aside()).child(film(2.0));
    let high = SizedBox::new(high).height(60.0);
    assert_eq!(shown(high), [100.0, 0.0, 120.0, 60.0]);
    let two = Row::new().child(film(2.0)).child(film(2.0));
    assert_eq!(place(two), [0.0, 0.0, 200.0, 100.0]);
    // In a line of its own, and in a card.
    let row = || Row::new().child(aside()).child(film(2.0));
    let below = Column::new().child(header()).child(row());
    assert_eq!(shown(below), [100.0, 50.0, 300.0, 150.0]);
    let card = Column::new().child(film(2.0)).child(aside());
    let cards = Row::new().child(aside()).child(card);
    assert_eq!(place(cards), [100.0, 0.0, 300.0, 150.0]);
    let list = Column::new().child(header()).child(row());
    let found = scrolled(list, &Runtime::default());
    assert_eq!(found, [[100.0, 50.0, 300.0, 150.0]]);
}

/// A stack is as big as its largest layer, and a video's size is the room (milestone 1050).
#[test]
fn a_stack_over_a_texture_takes_the_room() {
    let button = || {
        let square = Container::new().width(40.0).height(40.0);
        Positioned::new(square).right(0.0).bottom(0.0)
    };
    for fit in [StackFit::Loose, StackFit::Passthrough, StackFit::Expand] {
        let film = || Stack::new().fit(fit).layer(texture()).layer(button());
        assert_eq!(shown(film()), WINDOW, "{fit:?}");
        assert_eq!(shown(Column::new().child(film())), WINDOW, "{fit:?}");
    }
    let film = || Stack::new().layer(texture()).layer(button());
    let below = Column::new().child(header()).child(film());
    assert_eq!(shown(below), [0.0, 50.0, 400.0, 250.0]);
    let pinned = Stack::new().layer(Positioned::fill(texture()));
    let below = Column::new().child(header()).child(pinned);
    assert_eq!(shown(below), [0.0, 50.0, 400.0, 250.0]);
    let inside = Stack::new().layer(Container::new().padding(10.0).child(film()));
    assert_eq!(shown(inside), [10.0, 10.0, 380.0, 280.0]);
    let sized = Stack::new().width(200.0).height(100.0).layer(texture());
    assert_eq!(
        shown(Column::new().child(header()).child(sized)),
        [100.0, 50.0, 200.0, 100.0]
    );
    // A layer with a size of its own is all that such a stack is.
    let badge = Container::new().color(RED).width(30.0).height(20.0);
    let small = Column::new()
        .child(header())
        .child(Stack::new().layer(badge));
    assert_eq!(shown(small)[2..], [30.0, 20.0]);
}

/// With none but pinned layers, a stack in a page that scrolls is as high as they need
/// (milestone 1053). It had no height there, and nothing of it was seen.
#[test]
fn a_stack_of_pinned_layers_has_a_height_in_a_scrolled_page() {
    let runtime = Runtime::default();
    let square = |size: f32| Container::new().color(RED).width(size).height(size);
    let end = || Container::new().color(RED).height(30.0);
    let in_page = |stack: Stack<()>| {
        let page = Column::new().child(header()).child(stack).child(end());
        scrolled(page, &runtime)
    };
    // From the top, from the bottom, and across from both sides.
    let shown = in_page(
        Stack::new()
            .layer(Positioned::new(square(40.0)).top(10.0).left(5.0))
            .layer(Positioned::new(square(60.0)).bottom(20.0).right(0.0)),
    );
    assert_eq!(shown[0], [5.0, 60.0, 40.0, 40.0]);
    assert_eq!(shown[1], [340.0, 50.0, 60.0, 60.0]);
    assert_eq!(shown[2], [0.0, 130.0, 400.0, 30.0]);
    // Between two edges a layer is as high as it is alone; a height of its own is kept.
    let inset = in_page(Stack::new().layer(Positioned::new(texture()).inset(8.0)));
    assert_eq!(inset[0], [8.0, 58.0, 384.0, 216.0]);
    assert_eq!(inset[1][1], 50.0 + 216.0 + 16.0);
    let bar = Container::new().color(RED);
    let bar = Positioned::new(bar)
        .left(0.0)
        .right(0.0)
        .top(4.0)
        .height(24.0);
    let bar = in_page(Stack::new().layer(bar));
    assert_eq!(bar[0], [0.0, 54.0, 400.0, 24.0]);
    assert_eq!(bar[1][1], 78.0);
    // From one frame to the next, it follows its pins; and an empty one is nothing.
    let lower = in_page(Stack::new().layer(Positioned::new(square(40.0)).top(90.0)));
    assert_eq!(lower[1][1], 180.0);
    assert_eq!(in_page(Stack::new()), [[0.0, 50.0, 400.0, 30.0]]);
    // An unpinned layer is still what sizes it.
    let both = Stack::new()
        .layer(square(30.0))
        .layer(Positioned::new(square(10.0)).top(100.0));
    assert_eq!(in_page(both).last().unwrap()[1], 80.0);
}
