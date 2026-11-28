// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The keyboard in a virtualised list through the shell (milestone 858): a list of a thousand
//! tappable tiles, only the window's built, driven with the keys and the mouse as the
//! keyboard and the mouse send them.

use crate::app::testing::Driver;
use crate::{Application, Command};
use frus_widgets::{
    Button, Container, KeyStroke, ListTile, ListView, Point, ShortcutKey, Theme, Widget,
};

const W: f32 = 300.0;
const H: f32 = 280.0;
const ROWS: usize = 1_000;

#[derive(Clone, Debug, PartialEq)]
enum Msg {
    Open(usize),
}

struct Inbox {
    opened: Vec<usize>,
    /// Whether the list takes the keys a desktop list does.
    navigable: bool,
    /// Whether the rows are buttons rather than tiles.
    buttons: bool,
}

impl Application for Inbox {
    type Message = Msg;

    fn update(&mut self, msg: Msg) -> Command<Msg> {
        let Msg::Open(i) = msg;
        self.opened.push(i);
        Command::none()
    }

    fn view(&self, _theme: &Theme) -> Box<dyn Widget<Msg>> {
        let buttons = self.buttons;
        let list = ListView::builder(ROWS, move |i| -> Box<dyn Widget<Msg>> {
            if buttons {
                Box::new(Button::new(format!("Message {i:03}")).on_press(Msg::Open(i)))
            } else {
                Box::new(
                    ListTile::new()
                        .title(format!("Message {i:03}"))
                        .on_tap(Msg::Open(i)),
                )
            }
        })
        .keyboard_navigation(self.navigable);
        Box::new(Container::new().width(W).height(H).child(list))
    }
}

fn open(navigable: bool) -> Driver<Inbox> {
    open_with(navigable, false)
}

fn open_with(navigable: bool, buttons: bool) -> Driver<Inbox> {
    let mut d = Driver::new(
        Inbox {
            opened: Vec::new(),
            navigable,
            buttons,
        },
        W,
        H,
    );
    d.run(0.2);
    d
}

/// The rows the frame shows, by name, top to bottom.
fn shown(d: &Driver<Inbox>) -> Vec<String> {
    d.texts()
        .into_iter()
        .filter(|(t, r)| t.starts_with("Message") && r.y + r.height > 0.0 && r.y < H)
        .map(|(t, _)| t)
        .collect()
}

/// The words of the focused row, read off the frame: the text inside the focus stop's box.
fn focused(d: &Driver<Inbox>) -> Option<String> {
    let id = d.focused()?;
    let (ui, _) = d.frame_parts()?;
    let rect = ui.widget_rect(id)?;
    d.texts()
        .into_iter()
        .find(|(t, r)| {
            t.starts_with("Message")
                && r.y >= rect.y - 0.5
                && r.y + r.height <= rect.y + rect.height + 0.5
        })
        .map(|(t, _)| t)
}

fn press(d: &mut Driver<Inbox>, key: ShortcutKey) {
    d.key(KeyStroke::new(key));
    d.run(0.3);
}

fn click(d: &mut Driver<Inbox>, name: &str) {
    let (_, at) = d
        .texts()
        .into_iter()
        .find(|(t, _)| t == name)
        .unwrap_or_else(|| panic!("{name} on screen: {:?}", shown(d)));
    let point = Point::new(at.x + 4.0, at.y + at.height * 0.5);
    d.press_mouse(point);
    d.run(0.02);
    d.release_mouse(point);
    d.run(0.4);
}

/// Tab reaches a tappable tile in a list, and Enter opens it — a row of a virtualised list,
/// which the shell used to look for in the retained tree and never found.
#[test]
fn enter_activates_a_tile_in_a_lazy_list() {
    let mut d = open(false);
    press(&mut d, ShortcutKey::Tab);
    assert_eq!(
        focused(&d).as_deref(),
        Some("Message 000"),
        "Tab reached it"
    );
    press(&mut d, ShortcutKey::Enter);
    assert_eq!(d.app().opened, [0], "Enter opened it");
    press(&mut d, ShortcutKey::Space);
    assert_eq!(d.app().opened, [0, 0], "and Space");
}

/// The root cause, with a widget that always took the focus: a button in a row of a lazy
/// list is reached by Tab and answers Enter and Space.
#[test]
fn enter_activates_a_button_in_a_lazy_list() {
    let mut d = open_with(false, true);
    press(&mut d, ShortcutKey::Tab);
    assert_eq!(
        focused(&d).as_deref(),
        Some("Message 000"),
        "Tab reached it"
    );
    press(&mut d, ShortcutKey::Enter);
    assert_eq!(d.app().opened, [0], "Enter pressed it");
}

/// With the keys a desktop list takes, Down goes past the last row built into the rows
/// beyond, the list scrolling to each; PageDown goes a window on, End to the last of a
/// thousand, Home back, PageUp a window back.
#[test]
fn the_keys_of_a_desktop_list() {
    let mut d = open(true);
    click(&mut d, "Message 001");
    assert_eq!(d.app().opened, [1]);
    assert_eq!(focused(&d).as_deref(), Some("Message 001"));
    let window = shown(&d).len();
    for _ in 0..window + 3 {
        press(&mut d, ShortcutKey::Down);
    }
    let expected = format!("Message {:03}", 1 + window + 3);
    assert_eq!(focused(&d).as_deref(), Some(expected.as_str()));
    assert!(
        shown(&d).contains(&expected),
        "{expected} scrolled into view"
    );

    press(&mut d, ShortcutKey::End);
    assert_eq!(focused(&d).as_deref(), Some("Message 999"));
    press(&mut d, ShortcutKey::Enter);
    assert_eq!(
        d.app().opened,
        [1, 999],
        "Enter on a row reached by the keys"
    );

    press(&mut d, ShortcutKey::PageUp);
    let after_page_up = focused(&d).expect("a row has the focus");
    let n: usize = after_page_up[8..].parse().unwrap();
    assert!(
        (999 - window..999).contains(&n),
        "PageUp went back about a window: {after_page_up}, window {window}"
    );
    press(&mut d, ShortcutKey::Home);
    assert_eq!(focused(&d).as_deref(), Some("Message 000"));
    press(&mut d, ShortcutKey::PageDown);
    let after_page_down = focused(&d).expect("a row has the focus");
    let n: usize = after_page_down[8..].parse().unwrap();
    assert!(
        (1..=window).contains(&n),
        "PageDown went on about a window: {after_page_down}, window {window}"
    );
    // The keys stay in the list at its ends.
    press(&mut d, ShortcutKey::Home);
    press(&mut d, ShortcutKey::Up);
    assert_eq!(focused(&d).as_deref(), Some("Message 000"));
}

/// The focused row scrolled out of view with the wheel keeps the focus, and the keys go on
/// from it: Down goes to the row after it, which the list scrolls back to.
#[test]
fn a_focused_row_scrolled_away_still_takes_the_keys() {
    let mut d = open(true);
    click(&mut d, "Message 002");
    let middle = Point::new(W * 0.5, H * 0.5);
    d.move_mouse(middle);
    for _ in 0..10 {
        d.wheel(middle, -120.0);
        d.run(0.05);
    }
    d.run(0.5);
    assert!(
        !shown(&d).iter().any(|t| t == "Message 002"),
        "the wheel took it out of view: {:?}",
        shown(&d)
    );
    press(&mut d, ShortcutKey::Down);
    assert_eq!(focused(&d).as_deref(), Some("Message 003"));
    assert!(shown(&d).iter().any(|t| t == "Message 003"));
    press(&mut d, ShortcutKey::Enter);
    assert_eq!(d.app().opened, [2, 3]);
}
