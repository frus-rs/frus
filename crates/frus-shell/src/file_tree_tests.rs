// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! A large file tree through the shell (milestone 855): its rows built as they scroll into
//! view, the keys moving the focus between rows that are not built yet, and clicks with Shift
//! or the platform's own modifier building a selection — the keys and the clicks as the
//! keyboard and the mouse send them.

use std::collections::HashSet;

use crate::app::testing::Driver;
use crate::{Application, Command};
use frus_widgets::{
    Container, FileNode, FileTree, KeyStroke, Point, Role, ShortcutKey, Theme, Widget,
};

const W: f32 = 400.0;
const H: f32 = 300.0;
/// Folders of files under the root, each holding `FILES`.
const FOLDERS: u64 = 20;
const FILES: u64 = 500;

#[derive(Clone, Debug)]
enum Msg {
    Toggle(u64, bool),
    Selected(Vec<u64>),
    Open(u64),
    Move(u64, Option<u64>),
}

/// A project of 20 folders of 500 files each, every folder open: 10,020 rows.
struct Explorer {
    open: HashSet<u64>,
    selection: Vec<u64>,
    /// The rows activated, by Enter or a double click (milestone 858).
    opened: Vec<u64>,
    /// The rows dragged into folders (milestone 858).
    moved: Vec<(u64, Option<u64>)>,
}

fn folder_id(f: u64) -> u64 {
    f * 1_000
}

fn file_id(f: u64, i: u64) -> u64 {
    f * 1_000 + i + 1
}

impl Application for Explorer {
    type Message = Msg;

    fn update(&mut self, msg: Msg) -> Command<Msg> {
        match msg {
            Msg::Toggle(id, true) => {
                self.open.insert(id);
            }
            Msg::Toggle(id, false) => {
                self.open.remove(&id);
            }
            Msg::Selected(ids) => self.selection = ids,
            Msg::Open(id) => self.opened.push(id),
            Msg::Move(id, into) => self.moved.push((id, into)),
        }
        Command::none()
    }

    fn view(&self, _theme: &Theme) -> Box<dyn Widget<Msg>> {
        let nodes = (0..FOLDERS).map(|f| {
            FileNode::folder(
                folder_id(f),
                format!("folder {f:02}"),
                (0..FILES)
                    .map(move |i| FileNode::file(file_id(f, i), format!("f{f:02} file {i:03}"))),
            )
        });
        Box::new(
            Container::new().width(W).height(H).child(
                FileTree::new(nodes)
                    .expanded(self.open.iter().copied())
                    .multi_select(true)
                    .selection(self.selection.iter().copied())
                    .on_toggle(Msg::Toggle)
                    .on_selection_change(Msg::Selected)
                    .on_activate(Msg::Open)
                    .on_move(Msg::Move)
                    .label("Project"),
            ),
        )
    }
}

fn open() -> Driver<Explorer> {
    open_with((0..FOLDERS).map(folder_id).collect())
}

fn open_with(open: HashSet<u64>) -> Driver<Explorer> {
    let mut d = Driver::new(
        Explorer {
            open,
            selection: Vec::new(),
            opened: Vec::new(),
            moved: Vec::new(),
        },
        W,
        H,
    );
    d.run(0.2);
    d
}

/// The rows the frame shows, by name, top to bottom.
fn shown(d: &Driver<Explorer>) -> Vec<String> {
    d.texts()
        .into_iter()
        .filter(|(t, r)| {
            (t.starts_with("folder") || t.contains("file")) && r.y + r.height > 0.0 && r.y < H
        })
        .map(|(t, _)| t)
        .collect()
}

/// The name of the row with the focus, read from what the frame tells a screen reader.
fn focused(d: &Driver<Explorer>) -> Option<String> {
    let id = d.focused()?;
    let (ui, _) = d.frame_parts()?;
    ui.semantics()
        .iter()
        .find(|(node, _, s)| *node == id && s.role == Role::TreeItem)
        .and_then(|(_, _, s)| s.label.clone())
}

fn press(d: &mut Driver<Explorer>, key: KeyStroke) {
    d.key(key);
    d.run(0.6);
}

fn click(d: &mut Driver<Explorer>, name: &str) {
    let (_, at) = d
        .texts()
        .into_iter()
        .find(|(t, _)| t == name)
        .unwrap_or_else(|| panic!("{name} on screen: {:?}", shown(d)));
    let point = Point::new(at.x + 4.0, at.y + at.height * 0.5);
    d.press_mouse(point);
    d.run(0.02);
    d.release_mouse(point);
    d.run(0.3);
}

/// A click focuses a row, and the keys go on from it: Down to the next row, End to the last
/// of ten thousand — not built until the tree scrolled to it — and Home back to the top;
/// Left goes up to the folder, Left again closes it.
#[test]
fn the_keys_move_the_focus_through_ten_thousand_rows() {
    let mut d = open();
    let rows = shown(&d);
    assert!(
        rows.len() < 20,
        "only the window's rows are built: {rows:?}"
    );
    click(&mut d, "f00 file 001");
    assert_eq!(focused(&d).as_deref(), Some("f00 file 001"));
    assert_eq!(d.app().selection, [file_id(0, 1)]);

    press(&mut d, KeyStroke::new(ShortcutKey::Down));
    assert_eq!(focused(&d).as_deref(), Some("f00 file 002"));

    press(&mut d, KeyStroke::new(ShortcutKey::End));
    assert_eq!(focused(&d).as_deref(), Some("f19 file 499"));
    assert!(
        shown(&d).iter().any(|t| t == "f19 file 499"),
        "the last row scrolled into view: {:?}",
        shown(&d)
    );

    press(&mut d, KeyStroke::new(ShortcutKey::Left));
    assert_eq!(focused(&d).as_deref(), Some("folder 19"));
    press(&mut d, KeyStroke::new(ShortcutKey::Left));
    assert!(!d.app().open.contains(&folder_id(19)), "Left closed it");

    press(&mut d, KeyStroke::new(ShortcutKey::Home));
    assert_eq!(focused(&d).as_deref(), Some("folder 00"));
    assert!(shown(&d).iter().any(|t| t == "folder 00"));

    // A letter goes to the next row whose name starts with it.
    press(&mut d, KeyStroke::new(ShortcutKey::Char('f')));
    assert_eq!(focused(&d).as_deref(), Some("f00 file 000"));
}

/// Shift and the platform's own modifier with a click, as an explorer has them: Ctrl adds a
/// row to the selection, Shift selects the range from the row clicked last.
#[test]
fn clicks_with_modifiers_select_several_rows() {
    let mut d = open();
    click(&mut d, "f00 file 001");
    d.hold_modifiers(true, false, false, false);
    click(&mut d, "f00 file 003");
    assert_eq!(d.app().selection, [file_id(0, 1), file_id(0, 3)]);
    d.hold_modifiers(false, true, false, false);
    click(&mut d, "f00 file 005");
    assert_eq!(
        d.app().selection,
        (3..=5).map(|i| file_id(0, i)).collect::<Vec<_>>(),
        "the range from the row Ctrl-clicked last"
    );
    d.hold_modifiers(false, false, false, false);
    // Shift with the arrows extends it.
    press(&mut d, KeyStroke::new(ShortcutKey::Down).shift());
    assert_eq!(
        d.app().selection,
        (3..=6).map(|i| file_id(0, i)).collect::<Vec<_>>()
    );
}

fn point_of(d: &Driver<Explorer>, name: &str) -> Point {
    let (_, at) = d
        .texts()
        .into_iter()
        .find(|(t, _)| t == name)
        .unwrap_or_else(|| panic!("{name} on screen: {:?}", shown(d)));
    Point::new(at.x + 4.0, at.y + at.height * 0.5)
}

/// A double click opens a file, as in an explorer: the first click selects it at once,
/// the second activates it (milestone 858). Two clicks far apart in time are two clicks.
#[test]
fn a_double_click_opens_a_file() {
    let mut d = open();
    let at = point_of(&d, "f00 file 001");
    for _ in 0..2 {
        d.press_mouse(at);
        d.run(0.02);
        d.release_mouse(at);
        d.run(0.05);
    }
    d.run(0.3);
    assert_eq!(
        d.app().selection,
        [file_id(0, 1)],
        "the first click selected it"
    );
    assert_eq!(d.app().opened, [file_id(0, 1)], "the second opened it");
    // Slow clicks: no double click.
    click(&mut d, "f00 file 002");
    d.run(0.5);
    click(&mut d, "f00 file 002");
    assert_eq!(d.app().opened, [file_id(0, 1)]);
}

/// Page Down and Page Up move the focus a window of rows, less one, through rows not built
/// yet (milestone 858).
#[test]
fn page_down_and_page_up_move_a_window() {
    let mut d = open();
    click(&mut d, "f00 file 001");
    // A 300 px window of 28 px rows holds ten: Page Down goes nine rows on.
    press(&mut d, KeyStroke::new(ShortcutKey::PageDown));
    assert_eq!(focused(&d).as_deref(), Some("f00 file 010"));
    press(&mut d, KeyStroke::new(ShortcutKey::PageDown));
    assert_eq!(focused(&d).as_deref(), Some("f00 file 019"));
    assert!(shown(&d).iter().any(|t| t == "f00 file 019"));
    press(&mut d, KeyStroke::new(ShortcutKey::PageUp));
    assert_eq!(focused(&d).as_deref(), Some("f00 file 010"));
    // With Shift, the range from the row clicked is selected.
    press(&mut d, KeyStroke::new(ShortcutKey::PageDown).shift());
    assert_eq!(
        d.app().selection,
        (1..=19).map(|i| file_id(0, i)).collect::<Vec<_>>()
    );
}

/// `*` opens every closed folder beside the row (milestone 858).
#[test]
fn star_opens_the_sibling_folders() {
    let mut d = open_with(HashSet::new());
    click(&mut d, "folder 03");
    let row = d.focused().expect("the click focused the row");
    press(&mut d, KeyStroke::new(ShortcutKey::Char('*')).shift());
    assert_eq!(d.app().open.len(), FOLDERS as usize, "every folder opened");
    // Its row moved 1,500 rows down, out of view: it keeps the focus, and its keys.
    assert_eq!(d.focused(), Some(row), "the focus stays");
    press(&mut d, KeyStroke::new(ShortcutKey::Down));
    assert_eq!(focused(&d).as_deref(), Some("f03 file 000"));
}

/// The focused row scrolled out of view by the wheel keeps the focus and its keys: Down
/// goes to the row after it, and the tree scrolls back to it (milestone 858).
#[test]
fn a_focused_row_scrolled_away_keeps_its_keys() {
    let mut d = open();
    click(&mut d, "f00 file 001");
    let row = d.focused().expect("the click focused the row");
    let middle = Point::new(W * 0.5, H * 0.5);
    d.move_mouse(middle);
    for _ in 0..20 {
        d.wheel(middle, -120.0);
        d.run(0.05);
    }
    d.run(0.5);
    assert!(
        !shown(&d).iter().any(|t| t == "f00 file 001"),
        "the wheel took it away: {:?}",
        shown(&d)
    );
    assert_eq!(d.focused(), Some(row), "it kept the focus");
    press(&mut d, KeyStroke::new(ShortcutKey::Down));
    assert_eq!(focused(&d).as_deref(), Some("f00 file 002"));
    assert!(
        shown(&d).iter().any(|t| t == "f00 file 002"),
        "{:?}",
        shown(&d)
    );
    press(&mut d, KeyStroke::new(ShortcutKey::Enter));
    assert_eq!(d.app().opened, [file_id(0, 2)]);
}

/// Carries the mouse from `from` to `to` with the button down, a few steps at a time.
fn carry(d: &mut Driver<Explorer>, from: Point, to: Point) {
    d.move_mouse(from);
    d.press_mouse(from);
    d.run(0.02);
    for step in 1..=8 {
        let t = step as f32 / 8.0;
        d.move_mouse(Point::new(
            from.x + (to.x - from.x) * t,
            from.y + (to.y - from.y) * t,
        ));
        d.run(0.02);
    }
}

/// A row dragged onto a folder is moved into it, with the folder outlined on the way; a
/// folder cannot go into itself (milestone 858).
#[test]
fn a_row_dragged_onto_a_folder_moves_into_it() {
    let mut d = open_with(HashSet::new());
    let from = point_of(&d, "folder 01");
    let to = point_of(&d, "folder 03");
    carry(&mut d, from, to);
    assert!(d.drag_over().is_some(), "the folder under it is the target");
    d.release_mouse(to);
    d.run(0.3);
    assert_eq!(d.app().moved, [(folder_id(1), Some(folder_id(3)))]);
    assert!(d.app().selection.is_empty() || d.app().selection == [folder_id(1)]);

    // Onto itself: nothing is offered and nothing moves.
    let at = point_of(&d, "folder 02");
    carry(&mut d, at, Point::new(at.x + 30.0, at.y + 2.0));
    assert!(d.drag_over().is_none(), "a folder does not take itself");
    d.release_mouse(Point::new(at.x + 30.0, at.y + 2.0));
    d.run(0.3);
    assert_eq!(d.app().moved.len(), 1);
}

/// Held near the bottom edge, the tree scrolls under a dragged row, so it can be dropped on
/// a folder that was out of view and not built (milestone 858).
#[test]
fn a_dragged_row_scrolls_the_tree_to_a_far_folder() {
    let mut d = open_with([folder_id(0)].into_iter().collect());
    let from = point_of(&d, "f00 file 001");
    let edge = Point::new(from.x, H - 3.0);
    carry(&mut d, from, edge);
    let mut reached = false;
    for _ in 0..600 {
        d.move_mouse(edge);
        d.run(0.05);
        if shown(&d).iter().any(|t| t == "folder 01") {
            reached = true;
            break;
        }
    }
    assert!(reached, "the tree scrolled to folder 01: {:?}", shown(&d));
    // Onto it, following it while the tree comes to rest.
    for _ in 0..6 {
        let to = point_of(&d, "folder 01");
        d.move_mouse(to);
        d.run(0.05);
    }
    let to = point_of(&d, "folder 01");
    d.release_mouse(to);
    d.run(0.3);
    assert_eq!(d.app().moved, [(file_id(0, 1), Some(folder_id(1)))]);
}
