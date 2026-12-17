//! Tests for `notes::common::notebook`: the windows follow the state, with no window opened.

use notes::common::notebook::{note_of_window, window_id, Notebook};

fn titles(notebook: &Notebook) -> Vec<(String, Option<String>)> {
    notebook
        .windows()
        .iter()
        .map(|window| {
            (
                window.id().to_owned(),
                window.title_text().map(str::to_owned),
            )
        })
        .collect()
}

#[test]
fn an_open_note_is_a_window_titled_with_the_note() {
    let notebook = Notebook::with_windows(true);
    let groceries = notebook.add_note("Groceries", "Rice");
    let ideas = notebook.add_note("", "");
    assert!(notebook.windows().is_empty(), "nothing open, no window");

    notebook.open(groceries);
    notebook.open(ideas);
    assert_eq!(
        titles(&notebook),
        vec![
            ("note-1".to_owned(), Some("Groceries".to_owned())),
            ("note-2".to_owned(), Some("Untitled".to_owned())),
        ]
    );
}

#[test]
fn opening_twice_opens_one_window() {
    let notebook = Notebook::with_windows(true);
    let id = notebook.add_note("Groceries", "");
    notebook.open(id);
    notebook.open(id);
    assert_eq!(notebook.windows().len(), 1);
}

#[test]
fn renaming_retitles_the_window() {
    let notebook = Notebook::with_windows(true);
    let id = notebook.add_note("Groceries", "");
    notebook.open(id);
    notebook.rename(id, "Market");
    assert_eq!(titles(&notebook)[0].1.as_deref(), Some("Market"));
}

#[test]
fn closing_or_deleting_takes_the_window_away() {
    let notebook = Notebook::with_windows(true);
    let (a, b) = (notebook.add_note("A", ""), notebook.add_note("B", ""));
    notebook.open(a);
    notebook.open(b);

    notebook.close(a);
    assert_eq!(notebook.open_notes(), vec![b]);
    notebook.delete(b);
    assert!(notebook.windows().is_empty());
    assert!(notebook.note(b).is_none());
}

#[test]
fn a_window_s_close_button_closes_its_note() {
    let notebook = Notebook::with_windows(true);
    let id = notebook.add_note("Groceries", "");
    notebook.open(id);
    let windows = notebook.windows();
    windows[0].close_message().call();
    assert!(!notebook.is_open(id));
}

#[test]
fn a_new_note_opens_at_once() {
    let notebook = Notebook::with_windows(true);
    let id = notebook.new_note();
    assert!(notebook.is_open(id));
}

#[test]
fn with_one_surface_the_note_opens_in_place() {
    let notebook = Notebook::with_windows(false);
    let (a, b) = (notebook.add_note("A", ""), notebook.add_note("B", ""));
    notebook.open(a);
    notebook.open(b);
    assert!(
        notebook.windows().is_empty(),
        "no window where there is one surface"
    );
    assert_eq!(notebook.in_place(), Some(b), "the last opened is shown");
    notebook.close(b);
    assert_eq!(notebook.in_place(), Some(a));
}

#[test]
fn window_ids_name_their_note() {
    assert_eq!(window_id(7), "note-7");
    assert_eq!(note_of_window("note-7"), Some(7));
    assert_eq!(note_of_window("settings"), None);
    assert_eq!(note_of_window("note-x"), None);
}

#[test]
fn ids_are_never_reused() {
    let notebook = Notebook::with_windows(true);
    let first = notebook.add_note("A", "");
    notebook.delete(first);
    let second = notebook.add_note("B", "");
    assert_ne!(
        first, second,
        "a window must not start showing another note"
    );
}
