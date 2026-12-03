//! The echo demo: a GET with a query parameter, decoded into a struct.

use frus::{
    Align, AppBar, Button, Card, Column, FontWeight, Icon, Icons, Scaffold, SingleChildScrollView,
    State, StateContext, StatefulWidget, Text, TextField, Widget,
};

use crate::common::api;
use crate::common::shared::back_button;
use crate::features::echo::states::echostate::{EchoState, EchoStatus};
use crate::models::echo::EchoResponse;

/// The echo page.
pub struct EchoPage;

impl StatefulWidget for EchoPage {
    type State = EchoState;

    fn create_state(&self) -> EchoState {
        EchoState::new()
    }
}

impl State for EchoState {
    type Widget = EchoPage;

    fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let theme = cx.theme();
        let busy = self.busy();

        let field = TextField::new(self.query.as_str())
            .label("Query (sent as ?q=…)")
            .enabled(!busy)
            .on_input(cx.handler(EchoState::set_query));

        let send = if busy {
            Button::new("Sending…").enabled(false)
        } else {
            // A request the user starts, written as what happens in order. The handler runs
            // on the interface's thread and waits for the server without holding it.
            Button::new("Send request")
                .icon(Icon::new(Icons::SEND))
                .on_press(cx.async_callback(|state| async move {
                    let Some(query) = state.read(EchoState::to_send) else {
                        return;
                    };
                    state.set_state(|s| s.status = EchoStatus::Loading);
                    let answer = api::echo(&query).await;
                    state.set_state(|s| s.finish(answer));
                }))
        };

        let result: Box<dyn Widget> = match &self.status {
            EchoStatus::Idle => Box::new(
                Text::new("Send the request; the server echoes it back, with the headers it saw.")
                    .color(theme.muted),
            ),
            EchoStatus::Loading => {
                Box::new(Text::new("Waiting for the server…").color(theme.muted))
            }
            EchoStatus::Failed(error) => Box::new(
                Text::new(format!("{}. {}", error.title(), error.message())).color(theme.error),
            ),
            EchoStatus::Loaded(echo) => Box::new(result_card(cx, echo)),
        };

        let content = Column::new()
            .cross_axis_alignment(Align::Start)
            .spacing(16.0)
            .child(field)
            .child(send)
            .child(result);

        Scaffold::new()
            .background(theme.background)
            .app_bar(
                AppBar::new()
                    .leading(back_button(cx))
                    .title(Text::new("Echo")),
            )
            .body(
                SingleChildScrollView::new()
                    .padding_each(16.0, 16.0, 32.0, 16.0)
                    .child(content),
            )
            .build()
    }
}

/// The echoed request, laid out. The `Authorization` line is the proof the auth
/// interceptor ran — no page sets that header.
fn result_card(cx: &StateContext<EchoState>, echo: &EchoResponse) -> Card {
    let theme = cx.theme();

    let mut column = Column::new()
        .cross_axis_alignment(Align::Start)
        .spacing(10.0)
        .child(labelled(cx, "Address reached", &echo.url))
        .child(labelled(
            cx,
            "Authorization (added by the interceptor)",
            echo.authorization().unwrap_or("— none —"),
        ))
        .child(labelled(cx, "Seen from", &echo.origin));

    if echo.args.is_empty() {
        column = column.child(Text::new("No query parameters.").color(theme.muted));
    } else {
        for (name, value) in &echo.args {
            column = column.child(labelled(cx, name, value));
        }
    }

    Card::new().child(column)
}

/// A label above its value.
fn labelled(cx: &StateContext<EchoState>, label: &str, value: &str) -> Column {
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
