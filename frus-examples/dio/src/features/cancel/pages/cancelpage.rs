//! The cancel demo: a slow request a button calls off with a `CancelToken`.

use frus::dio::CancelToken;
use frus::{
    Align, AppBar, Button, Card, CircularProgressIndicator, Column, Icon, Icons, Row, Scaffold,
    SingleChildScrollView, State, StateContext, StatefulWidget, Text, Variant, Widget,
};

use crate::common::api;
use crate::common::api::ApiError;
use crate::common::shared::back_button;
use crate::features::cancel::states::cancelstate::{CancelState, CancelStatus};
use crate::models::echo::EchoResponse;

/// The cancel page.
pub struct CancelPage;

impl StatefulWidget for CancelPage {
    type State = CancelState;

    fn create_state(&self) -> CancelState {
        CancelState::new()
    }
}

impl State for CancelState {
    type Widget = CancelPage;

    fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let theme = cx.theme();

        let explain = Text::new(
            "Start a request the server holds for 5 seconds, then cancel it before it \
             answers. A cancelled request fails with a cancel error — no answer is waited \
             for.",
        )
        .color(theme.muted);

        let action: Box<dyn Widget> = if self.running() {
            Box::new(
                Column::new()
                    .cross_axis_alignment(Align::Start)
                    .spacing(12.0)
                    .child(
                        Row::new()
                            .spacing(12.0)
                            .cross_axis_alignment(Align::Center)
                            .child(CircularProgressIndicator::new().size(20.0))
                            .child(Text::new("Waiting for the server…").color(theme.muted)),
                    )
                    .child(
                        Button::new("Cancel")
                            .icon(Icon::new(Icons::CANCEL))
                            .variant(Variant::Tonal)
                            .on_press(cx.callback(CancelState::cancel)),
                    ),
            )
        } else {
            Box::new(
                Button::new("Start slow request")
                    .icon(Icon::new(Icons::TIMER))
                    .on_press(cx.async_callback(|state| async move {
                        let token = CancelToken::new();
                        state.set_state(|s| s.begin(token.clone()));
                        let answer = api::delayed(5, &token).await;
                        state.set_state(|s| s.finish(answer));
                    })),
            )
        };

        let mut content = Column::new()
            .cross_axis_alignment(Align::Start)
            .spacing(16.0)
            .child(explain)
            .child(action);

        content = match &self.status {
            CancelStatus::Done(echo) => content.child(done_card(cx, echo)),
            CancelStatus::Failed(ApiError::Cancelled) => content.child(result_card(
                cx,
                "Request cancelled.",
                "No answer was waited for.",
                theme.primary,
            )),
            CancelStatus::Failed(error) => content.child(result_card(
                cx,
                error.title(),
                "The request didn't complete.",
                theme.error,
            )),
            CancelStatus::Idle | CancelStatus::Running => content,
        };

        Scaffold::new()
            .background(theme.background)
            .app_bar(
                AppBar::new()
                    .leading(back_button(cx))
                    .title(Text::new("Cancel")),
            )
            .body(
                SingleChildScrollView::new()
                    .padding_each(16.0, 16.0, 32.0, 16.0)
                    .child(content),
            )
            .build()
    }
}

/// Shown when the request beat the Cancel button.
fn done_card(cx: &StateContext<CancelState>, echo: &EchoResponse) -> Card {
    let theme = cx.theme();
    result_card(
        cx,
        "Finished before you cancelled.",
        &echo.url,
        theme.primary,
    )
}

/// A titled result card. A card (rather than a bare text) so the outcome stands out, and
/// because it lays out reliably as the last child of the scrolling column.
fn result_card(
    cx: &StateContext<CancelState>,
    title: &str,
    detail: &str,
    accent: frus::Color,
) -> Card {
    let theme = cx.theme();
    Card::new().child(
        Column::new()
            .cross_axis_alignment(Align::Start)
            .spacing(6.0)
            .child(
                Text::new(title.to_string())
                    .weight(frus::FontWeight::SemiBold)
                    .color(accent),
            )
            .child(Text::new(detail.to_string()).color(theme.muted)),
    )
}
