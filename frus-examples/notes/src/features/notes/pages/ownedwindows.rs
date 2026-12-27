//! What the owned windows show (milestone 1021): the Find dialog, the main window's menu, and
//! the modal dialog that asks before every note is deleted.
//!
//! Each is an ordinary page: what makes it a dialog, a popup or modal is how
//! `Notebook::windows` lists it.

use frus::{
    Align, BuildContext, Button, Callback, Column, Container, Icon, Icons, ListTile, Padding, Row,
    StatelessWidget, Text, TextField, Variant, Widget,
};

use crate::common::notebook::Notebook;

/// The Find dialog: modeless, so the list behind it can still be used while it filters it.
pub struct FindDialog {
    notebook: Notebook,
}

impl FindDialog {
    pub fn new(notebook: Notebook) -> Self {
        Self { notebook }
    }
}

impl StatelessWidget for FindDialog {
    fn build(&self, cx: &BuildContext) -> Box<dyn Widget> {
        let (finder, closer) = (self.notebook.clone(), self.notebook.clone());
        let shown = self.notebook.shown_notes().len();
        let field = TextField::new(self.notebook.query())
            .label("Find in the notes")
            .autofocus(true)
            .on_input(move |text: String| finder.set_query(&text));
        let footer = Row::new()
            .spacing(8.0)
            .child(
                Text::new(format!("{shown} shown"))
                    .size(13.0)
                    .color(cx.theme().muted),
            )
            .child(frus::Spacer::new())
            .child(
                Button::new("Done")
                    .variant(Variant::Text)
                    .on_press(Callback::new(move || closer.close_find())),
            );
        Box::new(
            Container::new()
                .child(Padding::new(
                    16.0,
                    Column::new()
                        .spacing(8.0)
                        .cross_axis_alignment(Align::Stretch)
                        .child(field)
                        .child(footer),
                ))
                .color(cx.theme().background),
        )
    }
}

/// The main window's menu: a popup placed under the bar's menu button, inside the main
/// window. It closes when it loses the focus, on Escape, or by a row.
pub struct MoreMenu {
    notebook: Notebook,
}

impl MoreMenu {
    pub fn new(notebook: Notebook) -> Self {
        Self { notebook }
    }
}

impl StatelessWidget for MoreMenu {
    fn build(&self, cx: &BuildContext) -> Box<dyn Widget> {
        let (adder, asker) = (self.notebook.clone(), self.notebook.clone());
        let new_note = ListTile::new()
            .leading(Icon::new(Icons::ADD))
            .title("New note")
            .on_tap(Callback::new(move || {
                adder.close_menu();
                adder.new_note();
            }));
        let delete_all = ListTile::new()
            .leading(Icon::new(Icons::DELETE_SWEEP))
            .title("Delete every note…")
            .enabled(!self.notebook.notes().is_empty())
            .on_tap(Callback::new(move || asker.ask_delete_all()));
        Box::new(
            Container::new()
                .child(
                    Column::new()
                        .cross_axis_alignment(Align::Stretch)
                        .child(new_note)
                        .child(delete_all),
                )
                .color(cx.theme().surface)
                .border(1.0, cx.theme().outline_variant),
        )
    }
}

/// The modal dialog: while it is open the main window takes no input, and a click on it
/// brings the dialog back to the front.
pub struct ConfirmDialog {
    notebook: Notebook,
}

impl ConfirmDialog {
    pub fn new(notebook: Notebook) -> Self {
        Self { notebook }
    }
}

impl StatelessWidget for ConfirmDialog {
    fn build(&self, cx: &BuildContext) -> Box<dyn Widget> {
        let (canceller, deleter) = (self.notebook.clone(), self.notebook.clone());
        let count = self.notebook.notes().len();
        let buttons = Row::new()
            .spacing(8.0)
            .child(frus::Spacer::new())
            .child(
                Button::new("Cancel")
                    .variant(Variant::Text)
                    .on_press(Callback::new(move || canceller.cancel_delete_all())),
            )
            .child(Button::new("Delete").on_press(Callback::new(move || deleter.delete_all())));
        Box::new(
            Container::new()
                .child(Padding::new(
                    16.0,
                    Column::new()
                        .spacing(16.0)
                        .cross_axis_alignment(Align::Stretch)
                        .child(
                            Text::new(format!(
                                "{count} note(s) and their windows will go. This cannot be undone."
                            ))
                            .wrap(),
                        )
                        .child(buttons),
                ))
                .color(cx.theme().background),
        )
    }
}
