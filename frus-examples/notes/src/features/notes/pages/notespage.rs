//! The main window: every note, a button to make one, and each note's way into its window.

use frus::{
    Align, AppBar, BuildContext, Button, Callback, Column, FloatingActionButton, IconButton, Icons,
    ListTile, Padding, PopScope, Row, Scaffold, SingleChildScrollView, StatelessWidget, Text,
    Variant, Widget,
};

use crate::common::notebook::Notebook;
use crate::features::notes::widgets::note_editor::NoteEditor;

/// The page has no state of its own: what it shows is the notebook's, which the note windows
/// change too. It is a `StatelessWidget` built again whenever the notebook changes.
pub struct NotesPage {
    notebook: Notebook,
}

impl NotesPage {
    pub fn new(notebook: Notebook) -> Self {
        Self { notebook }
    }
}

impl StatelessWidget for NotesPage {
    fn build(&self, cx: &BuildContext) -> Box<dyn Widget> {
        // One surface (a phone, a browser): the open note takes the list's place.
        if let Some(id) = self.notebook.in_place() {
            return self.in_place(cx, id);
        }

        let theme = cx.theme();
        let new_note = {
            let notebook = self.notebook.clone();
            Callback::new(move || {
                notebook.new_note();
            })
        };

        let hint = match self.notebook.separate_windows() {
            true => {
                "Each note opens in a window of its own. Rename one there: the list and the \
                     window's title follow."
            }
            false => "A note opens in place of the list: this platform has one surface.",
        };
        let mut list = Column::new()
            .spacing(4.0)
            .cross_axis_alignment(Align::Stretch)
            .child(Padding::new(
                8.0,
                Text::new(hint).size(13.0).color(theme.muted).wrap(),
            ));
        for note in self.notebook.notes() {
            let open = self.notebook.is_open(note.id);
            let (opener, deleter, id) = (self.notebook.clone(), self.notebook.clone(), note.id);
            let label = match (open, self.notebook.separate_windows()) {
                (true, _) => "In its window",
                (false, true) => "Open in a window",
                (false, false) => "Open",
            };
            let actions = Row::new()
                .spacing(4.0)
                .child(
                    Button::new(label)
                        .variant(if open { Variant::Text } else { Variant::Tonal })
                        .enabled(!open)
                        .on_press(Callback::new(move || opener.open(id))),
                )
                .child(
                    IconButton::new(Icons::DELETE_OUTLINE)
                        .label("Delete")
                        .on_press(Callback::new(move || deleter.delete(id))),
                );
            let preview = match note.preview() {
                "" => "Empty".to_owned(),
                line => line.to_owned(),
            };
            list = list.child(
                ListTile::new()
                    .title(note.display_title())
                    .subtitle(preview)
                    .selected(open)
                    .trailing(actions),
            );
        }

        Scaffold::new()
            .background(theme.background)
            .app_bar(AppBar::new().title(Text::new("Notes")))
            .body(SingleChildScrollView::new().padding(8.0).child(list))
            .fab(
                FloatingActionButton::extended("New note")
                    .icon(Icons::ADD)
                    .on_press(new_note),
            )
            .build()
    }
}

impl NotesPage {
    /// The open note in place of the list, with a way back: the arrow, and the system's Back,
    /// which a `PopScope` turns into closing the note rather than leaving the application.
    fn in_place(&self, cx: &BuildContext, id: u32) -> Box<dyn Widget> {
        let back = {
            let notebook = self.notebook.clone();
            Callback::new(move || notebook.close(id))
        };
        let title = self
            .notebook
            .note(id)
            .map(|note| note.display_title().to_owned())
            .unwrap_or_default();
        let page = Scaffold::new()
            .background(cx.theme().background)
            .app_bar(
                AppBar::new()
                    .leading(
                        IconButton::new(Icons::ARROW_BACK)
                            .label("Back")
                            .on_press(back.clone()),
                    )
                    .title(Text::new(title)),
            )
            .body(Padding::new(
                16.0,
                NoteEditor::new(self.notebook.clone(), id).into_widget(),
            ))
            .build();
        Box::new(PopScope::new(page).can_pop(false).on_pop_invoked(back))
    }
}
