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
//!
//! The same goes for the **owned windows** (milestone 1021): the Find dialog, the menu, and
//! the modal dialog that asks before deleting every note are a flag or two in the book, and
//! `windows()` lists them with their kind.

use frus::{Callback, Platform, ValueNotifier, Window, WindowKind};

use crate::models::note::Note;

/// What a window's id starts with: `note-3` is note 3's window.
const WINDOW_PREFIX: &str = "note-";
/// The Find dialog's window: modeless, above the main window.
pub const FIND_WINDOW: &str = "find";
/// The main window's menu: a popup, a window of its own placed inside the main one.
pub const MENU_WINDOW: &str = "menu";
/// The modal dialog that asks before every note is deleted.
pub const CONFIRM_WINDOW: &str = "confirm";
/// The menu's width, in logical pixels.
pub const MENU_WIDTH: f32 = 280.0;
/// The menu's height: two rows and its border, in logical pixels.
pub const MENU_HEIGHT: f32 = 2.0 * 56.0 + 2.0;

#[derive(Clone, Debug, Default, PartialEq)]
struct Book {
    notes: Vec<Note>,
    /// The notes open, in the order they were opened.
    open: Vec<u32>,
    next_id: u32,
    /// What the Find dialog looks for; the list shows the notes that have it.
    query: String,
    /// Whether the Find dialog is open.
    finding: bool,
    /// Where the menu is open, from the main window's content corner.
    menu_at: Option<(f32, f32)>,
    /// Whether the dialog asking before deleting every note is open.
    confirming: bool,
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

    /// The notes the list shows: those whose title or text has what the Find dialog looks
    /// for, every note when it looks for nothing.
    pub fn shown_notes(&self) -> Vec<Note> {
        self.book.with(|book| {
            let query = book.query.to_lowercase();
            book.notes
                .iter()
                .filter(|note| {
                    query.is_empty()
                        || note.title.to_lowercase().contains(&query)
                        || note.body.to_lowercase().contains(&query)
                })
                .cloned()
                .collect()
        })
    }

    pub fn query(&self) -> String {
        self.book.with(|book| book.query.clone())
    }

    pub fn set_query(&self, query: &str) {
        self.book.update(|book| book.query = query.to_owned());
    }

    pub fn is_finding(&self) -> bool {
        self.book.with(|book| book.finding)
    }

    /// Opens the Find dialog.
    pub fn open_find(&self) {
        self.book.update(|book| book.finding = true);
    }

    /// Closes it, and the list shows every note again.
    pub fn close_find(&self) {
        self.book.update(|book| {
            book.finding = false;
            book.query.clear();
        });
    }

    /// Opens the menu at `(x, y)`, from the main window's content corner.
    pub fn open_menu(&self, x: f32, y: f32) {
        self.book.update(|book| book.menu_at = Some((x, y)));
    }

    pub fn close_menu(&self) {
        self.book.update(|book| book.menu_at = None);
    }

    pub fn is_menu_open(&self) -> bool {
        self.book.with(|book| book.menu_at.is_some())
    }

    /// The menu's "Delete every note…": the menu closes and the modal dialog asks.
    pub fn ask_delete_all(&self) {
        self.book.update(|book| {
            book.menu_at = None;
            book.confirming = true;
        });
    }

    pub fn is_confirming(&self) -> bool {
        self.book.with(|book| book.confirming)
    }

    /// The modal dialog's Cancel, or its close button.
    pub fn cancel_delete_all(&self) {
        self.book.update(|book| book.confirming = false);
    }

    /// The modal dialog's Delete: every note goes, and their windows with them.
    pub fn delete_all(&self) {
        self.book.update(|book| {
            book.notes.clear();
            book.open.clear();
            book.confirming = false;
        });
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
    /// the note. Then the owned ones that are open: the Find dialog, the menu, and the modal
    /// dialog asking before every note is deleted.
    pub fn windows(&self) -> Vec<Window<Callback>> {
        if !self.separate_windows {
            return Vec::new();
        }
        let mut windows = self.note_windows();
        let (finding, menu_at, confirming) = self
            .book
            .with(|book| (book.finding, book.menu_at, book.confirming));
        if finding {
            let notebook = self.clone();
            windows.push(
                Window::new(FIND_WINDOW, Callback::new(move || notebook.close_find()))
                    .title("Find")
                    .kind(WindowKind::Dialog)
                    .size(340.0, 150.0),
            );
        }
        if let Some((x, y)) = menu_at {
            // Losing the focus, Escape or a click elsewhere sends this: the menu closes.
            let notebook = self.clone();
            windows.push(
                Window::new(MENU_WINDOW, Callback::new(move || notebook.close_menu()))
                    .kind(WindowKind::Popup)
                    .position(x, y)
                    .size(MENU_WIDTH, MENU_HEIGHT),
            );
        }
        if confirming {
            let notebook = self.clone();
            windows.push(
                Window::new(
                    CONFIRM_WINDOW,
                    Callback::new(move || notebook.cancel_delete_all()),
                )
                .title("Delete every note?")
                .kind(WindowKind::Dialog)
                .modal(true)
                .size(380.0, 170.0),
            );
        }
        windows
    }

    /// One window per open note.
    fn note_windows(&self) -> Vec<Window<Callback>> {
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
