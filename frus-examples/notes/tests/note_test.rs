//! Tests for `notes::models::note`.

use notes::models::note::Note;

fn note(title: &str, body: &str) -> Note {
    Note {
        id: 1,
        title: title.to_owned(),
        body: body.to_owned(),
    }
}

#[test]
fn a_note_without_a_title_is_untitled() {
    assert_eq!(note("", "").display_title(), "Untitled");
    assert_eq!(note("   ", "").display_title(), "Untitled");
    assert_eq!(note(" Groceries ", "").display_title(), "Groceries");
}

#[test]
fn the_preview_is_the_first_line() {
    assert_eq!(note("", "Rice\nTomatoes").preview(), "Rice");
    assert_eq!(note("", "").preview(), "");
}
