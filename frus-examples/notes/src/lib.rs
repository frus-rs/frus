//! `notes` — an application with more windows than one: each note opens in a window of its
//! own on the desktop.
//!
//! - Desktop: `frus run`
//! - Android: `frus run -d android` (one surface: a note opens in place of the list)
//!
//! What to look at:
//!
//! - `common/notebook.rs` — the notes and which are open, shared by every window; `windows()`
//!   turns the open notes into the windows the application wants, and the shell follows;
//! - `features/notes/pages/notespage.rs` — the main window's list;
//! - `features/notes/pages/notewindow.rs` — what a note's window shows;
//! - `features/notes/pages/ownedwindows.rs` — the Find dialog, the menu, and the modal
//!   dialog before every note is deleted: owned windows;
//! - `features/notes/widgets/note_editor.rs` — the editor both use.

use frus::{FrusApp, StatelessWidget};

use crate::common::notebook::{note_of_window, Notebook, CONFIRM_WINDOW, FIND_WINDOW, MENU_WINDOW};
use crate::features::notes::pages::{
    notespage::NotesPage,
    notewindow::NoteWindow,
    ownedwindows::{ConfirmDialog, FindDialog, MoreMenu},
};

pub mod common;
pub mod features;
pub mod models;

frus::main!({
    // One notebook: the main window, every note's window and the window list share it.
    let notebook = Notebook::new();
    let (main, listed, shown) = (notebook.clone(), notebook.clone(), notebook);
    FrusApp::from_fn(move |_| Box::new(NotesPage::new(main.clone()).into_widget()))
        .title("Notes")
        .window_size(480.0, 640.0)
        // Asked after every change: the windows to have open besides the main one.
        .windows(move || listed.windows())
        // Builds the window listed as `id`.
        .window_view(move |_, id| match id {
            FIND_WINDOW => Box::new(FindDialog::new(shown.clone()).into_widget()),
            MENU_WINDOW => Box::new(MoreMenu::new(shown.clone()).into_widget()),
            CONFIRM_WINDOW => Box::new(ConfirmDialog::new(shown.clone()).into_widget()),
            _ => match note_of_window(id) {
                Some(note) => Box::new(NoteWindow::new(shown.clone(), note).into_widget()),
                None => Box::new(frus::Column::new()),
            },
        })
});
