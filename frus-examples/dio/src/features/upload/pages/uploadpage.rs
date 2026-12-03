//! The upload demo: a multipart `FormData` POST, its progress printed as it is sent.

use frus::{
    Align, AppBar, Button, Card, Column, FontWeight, Icon, Icons, LinearProgressIndicator,
    Scaffold, SingleChildScrollView, State, StateContext, StatefulWidget, Text, TextField, Widget,
};

use crate::common::api;
use crate::common::shared::back_button;
use crate::features::upload::states::uploadstate::{UploadState, UploadStatus};
use crate::models::upload::UploadResponse;

/// The upload page.
pub struct UploadPage;

impl StatefulWidget for UploadPage {
    type State = UploadState;

    fn create_state(&self) -> UploadState {
        UploadState::new()
    }
}

impl State for UploadState {
    type Widget = UploadPage;

    fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let theme = cx.theme();
        let busy = self.busy();

        let field = TextField::new(self.note.as_str())
            .label("Note")
            .rows(3)
            .enabled(!busy)
            .on_input(cx.handler(UploadState::set_note));

        let hint = Text::new(
            "Upload sends a multipart body: a text field named \"note\", and the same text \
             as a file named note.txt. Send progress is printed to the console.",
        )
        .size(12.0)
        .color(theme.muted);

        let upload = if busy {
            Button::new("Uploading…").enabled(false)
        } else {
            Button::new("Upload")
                .icon(Icon::new(Icons::CLOUD_UPLOAD))
                .on_press(cx.async_callback(|state| async move {
                    let Some(note) = state.read(UploadState::to_send) else {
                        return;
                    };
                    state.set_state(|s| s.status = UploadStatus::Uploading);
                    // The uploaded file's content is the note itself, so the echoed
                    // response shows something recognisable.
                    let content = format!("{note}\n").into_bytes();
                    let answer = api::upload(&note, "note.txt", content).await;
                    state.set_state(|s| s.finish(answer));
                }))
        };

        let result: Box<dyn Widget> = match &self.status {
            UploadStatus::Idle => Box::new(
                Text::new("The server echoes back the form fields and files it received.")
                    .color(theme.muted),
            ),
            UploadStatus::Uploading => Box::new(
                Column::new()
                    .cross_axis_alignment(Align::Start)
                    .spacing(8.0)
                    .child(LinearProgressIndicator::indeterminate())
                    .child(Text::new("Sending the multipart body…").color(theme.muted)),
            ),
            UploadStatus::Failed(error) => Box::new(
                Text::new(format!("{}. {}", error.title(), error.message())).color(theme.error),
            ),
            UploadStatus::Done(response) => Box::new(result_card(cx, response)),
        };

        let content = Column::new()
            .cross_axis_alignment(Align::Start)
            .spacing(16.0)
            .child(field)
            .child(hint)
            .child(upload)
            .child(result);

        Scaffold::new()
            .background(theme.background)
            .app_bar(
                AppBar::new()
                    .leading(back_button(cx))
                    .title(Text::new("Upload")),
            )
            .body(
                SingleChildScrollView::new()
                    .padding_each(16.0, 16.0, 32.0, 16.0)
                    .child(content),
            )
            .build()
    }
}

/// The echoed multipart body.
fn result_card(cx: &StateContext<UploadState>, response: &UploadResponse) -> Card {
    let theme = cx.theme();

    let mut column = Column::new()
        .cross_axis_alignment(Align::Start)
        .spacing(10.0)
        .child(
            Text::new("The server received:")
                .weight(FontWeight::SemiBold)
                .color(theme.primary),
        );

    for (name, value) in &response.form {
        column = column.child(labelled(cx, &format!("form field \"{name}\""), value));
    }
    for (name, value) in &response.files {
        column = column.child(labelled(cx, &format!("file \"{name}\""), value.trim_end()));
    }
    column = column.child(labelled(cx, "Address reached", &response.url));

    Card::new().child(column)
}

/// A label above its value.
fn labelled(cx: &StateContext<UploadState>, label: &str, value: &str) -> Column {
    let theme = cx.theme();
    Column::new()
        .cross_axis_alignment(Align::Start)
        .spacing(2.0)
        .child(
            Text::new(label.to_string())
                .size(12.0)
                .weight(FontWeight::SemiBold)
                .color(theme.muted),
        )
        .child(Text::new(value.to_string()))
}
