//! The editor of one note: its title and its body. Used by a note's window and, on a phone or
//! in a browser, in place of the list.

use frus::{Align, BuildContext, Column, Expanded, StatelessWidget, TextField, Widget};

use crate::common::notebook::Notebook;

pub struct NoteEditor {
    notebook: Notebook,
    id: u32,
}

impl NoteEditor {
    pub fn new(notebook: Notebook, id: u32) -> Self {
        Self { notebook, id }
    }
}

impl StatelessWidget for NoteEditor {
    fn build(&self, _cx: &BuildContext) -> Box<dyn Widget> {
        // A note deleted while its editor is on screen: nothing left to edit.
        let Some(note) = self.notebook.note(self.id) else {
            return Box::new(Column::new());
        };
        // Each keystroke goes to the notebook, which asks for a rebuild: the list in the main
        // window and this window's title follow as the person types.
        let (renamer, writer, id) = (self.notebook.clone(), self.notebook.clone(), self.id);
        let title = TextField::new(note.title.clone())
            .label("Title")
            .placeholder("Untitled")
            .autofocus(note.title.is_empty())
            .on_input(move |text: String| renamer.rename(id, &text));
        let body = TextField::new(note.body.clone())
            .label("Note")
            .multiline()
            .min_lines(8)
            .on_input(move |text: String| writer.write(id, &text));
        Box::new(
            Column::new()
                .spacing(12.0)
                .cross_axis_alignment(Align::Stretch)
                .child(title)
                .child(Expanded::new(body)),
        )
    }
}
