//! What a note's own window shows: the editor, and a button that closes the window.

use frus::{
    Align, BuildContext, Button, Callback, Column, Expanded, Padding, Row, Scaffold,
    StatelessWidget, Variant, Widget,
};

use crate::common::notebook::Notebook;
use crate::features::notes::widgets::note_editor::NoteEditor;

pub struct NoteWindow {
    notebook: Notebook,
    id: u32,
}

impl NoteWindow {
    pub fn new(notebook: Notebook, id: u32) -> Self {
        Self { notebook, id }
    }
}

impl StatelessWidget for NoteWindow {
    fn build(&self, cx: &BuildContext) -> Box<dyn Widget> {
        // Closing is the same as the window's own close button: the note leaves the open
        // list, and the shell closes the window no longer listed.
        let close = {
            let (notebook, id) = (self.notebook.clone(), self.id);
            Callback::new(move || notebook.close(id))
        };
        let delete = {
            let (notebook, id) = (self.notebook.clone(), self.id);
            Callback::new(move || notebook.delete(id))
        };
        let buttons = Row::new()
            .spacing(8.0)
            .child(Expanded::new(Row::new()))
            .child(
                Button::new("Delete")
                    .variant(Variant::Text)
                    .on_press(delete),
            )
            .child(Button::new("Close").variant(Variant::Tonal).on_press(close));
        let content = Column::new()
            .spacing(16.0)
            .cross_axis_alignment(Align::Stretch)
            .child(Expanded::new(
                NoteEditor::new(self.notebook.clone(), self.id).into_widget(),
            ))
            .child(buttons);
        Scaffold::new()
            .background(cx.theme().background)
            .body(Padding::new(16.0, content))
            .build()
    }
}
