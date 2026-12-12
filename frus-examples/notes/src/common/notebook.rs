//! The notebook: the notes, and which of them are open.
//!
//! One `Notebook` is made when the application starts and handed to the main window, to every
//! note's window, and to `FrusApp::windows`. Cloning it gives another handle on the **same**
//! notebook.
//!
//! **The open windows are state like any other.** `windows()` turns the list of open notes into
//! the windows the application wants; the shell asks for it after every change and opens,
//! closes or retitles windows to match. Nothing here opens a window by hand: opening a note
//! adds it to the list, and a window's close button takes it out.

use frus::{Callback, Platform, ValueNotifier, Window};

use crate::models::note::Note;

/// What a window's id starts with: `note-3` is note 3's window.
const WINDOW_PREFIX: &str = "note-";

#[derive(Clone, Debug, Default, PartialEq)]
struct Book {
    notes: Vec<Note>,
    /// The notes open, in the order they were opened.
    open: Vec<u32>,
    next_id: u32,
}

#[derive(Clone)]
pub struct Notebook {
    /// Every change goes through `update`, which asks for a rebuild: every window shows the
    /// change on its next frame.
    book: ValueNotifier<Book>,
    /// Whether a note opens in a window of its own (the desktops) or in place of the list (a
    /// phone, a browser: one surface).
    separate_windows: bool,
}

impl Notebook {
    /// The notebook the application starts with: three notes, and windows where the
    /// platform has them.
    // Not `Default`: it looks at the platform, which a default should not.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let desktop = !Platform::is_web()
            && (Platform::is_windows() || Platform::is_macos() || Platform::is_linux());
        let notebook = Self::with_windows(desktop);
        notebook.add_note("Groceries", "Rice\nTomatoes\nGinger");
        notebook.add_note(
            "Ideas",
            "Open a note, then type its title: the window's title follows.",
        );
        notebook.add_note("Reading", "");
        notebook
    }

    /// An empty notebook. `separate_windows` says whether notes open in windows of their own.
    pub fn with_windows(separate_windows: bool) -> Self {
        Notebook {
            book: ValueNotifier::new(Book {
                next_id: 1,
                ..Book::default()
            }),
            separate_windows,
        }
    }

    pub fn separate_windows(&self) -> bool {
        self.separate_windows
    }

    pub fn notes(&self) -> Vec<Note> {
        self.book.with(|book| book.notes.clone())
    }

    pub fn note(&self, id: u32) -> Option<Note> {
        self.book
            .with(|book| book.notes.iter().find(|note| note.id == id).cloned())
    }

    /// Adds a note and answers its id.
    pub fn add_note(&self, title: &str, body: &str) -> u32 {
        let mut id = 0;
        self.book.update(|book| {
            id = book.next_id;
            book.next_id += 1;
            book.notes.push(Note {
                id,
                title: title.to_owned(),
                body: body.to_owned(),
            });
        });
        id
    }

    /// Adds an empty note and opens it: what "New note" does.
    pub fn new_note(&self) -> u32 {
        let id = self.add_note("", "");
        self.open(id);
        id
    }

    pub fn rename(&self, id: u32, title: &str) {
        self.edit(id, |note| note.title = title.to_owned());
    }

    pub fn write(&self, id: u32, body: &str) {
        self.edit(id, |note| note.body = body.to_owned());
    }

    fn edit(&self, id: u32, change: impl FnOnce(&mut Note)) {
        self.book.update(|book| {
            if let Some(note) = book.notes.iter_mut().find(|note| note.id == id) {
                change(note);
            }
        });
    }

    /// Deletes a note. Its window, if open, closes: it is no longer listed.
    pub fn delete(&self, id: u32) {
        self.book.update(|book| {
            book.notes.retain(|note| note.id != id);
            book.open.retain(|open| *open != id);
        });
    }

    /// Opens a note. Opening one already open does not open it twice.
    pub fn open(&self, id: u32) {
        if self.note(id).is_none() || self.is_open(id) {
            return;
        }
        self.book.update(|book| book.open.push(id));
    }

    pub fn close(&self, id: u32) {
        self.book
            .update(|book| book.open.retain(|open| *open != id));
    }

    pub fn is_open(&self, id: u32) -> bool {
        self.book.with(|book| book.open.contains(&id))
    }

    /// The notes open, in the order they were opened.
    pub fn open_notes(&self) -> Vec<u32> {
        self.book.with(|book| book.open.clone())
    }

    /// Where there is one surface, the note shown in place of the list: the last opened.
    pub fn in_place(&self) -> Option<u32> {
        match self.separate_windows {
            true => None,
            false => self.open_notes().last().copied(),
        }
    }

    /// **The windows the application wants open besides its main one**: one per open note,
    /// titled with the note's title, so a rename retitles the window. Its close button closes
    /// the note.
    pub fn windows(&self) -> Vec<Window<Callback>> {
        if !self.separate_windows {
            return Vec::new();
        }
        self.open_notes()
            .into_iter()
            .filter_map(|id| self.note(id))
            .map(|note| {
                let (notebook, id) = (self.clone(), note.id);
                Window::new(window_id(id), Callback::new(move || notebook.close(id)))
                    .title(note.display_title().to_owned())
                    .size(420.0, 480.0)
                    .min_size(320.0, 280.0)
            })
            .collect()
    }
}

/// The id of note `id`'s window.
pub fn window_id(id: u32) -> String {
    format!("{WINDOW_PREFIX}{id}")
}

/// The note a window shows, from its id.
pub fn note_of_window(window: &str) -> Option<u32> {
    window.strip_prefix(WINDOW_PREFIX)?.parse().ok()
}
