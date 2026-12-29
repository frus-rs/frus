use frus::{
    Align, AppBar, BuildContext, Column, Container, EmptyState, Expanded, IconButton, Icons,
    ListView, Routes as _, Scaffold, StatelessWidget, Text, Widget,
};

use crate::common::routers::Route;
use crate::features::conversations::widgets::conversation_tile::{ConversationTile, HEIGHT};
use crate::models::messenger::Messenger;
use crate::services::sync::Sync;

/// Everyone there is to write to, the latest conversations first.
#[derive(Clone)]
pub struct ConversationsPage;

impl StatelessWidget for ConversationsPage {
    fn build(&self, cx: &BuildContext) -> Box<dyn Widget> {
        let theme = cx.theme();
        let conversations = cx.select(Messenger::conversations);
        let connected = cx.select(|m: &Messenger| m.connected);
        let sync = cx
            .service::<Sync>()
            .expect("the application's root has one");
        let router = cx.router();

        let mut page = Column::new().cross_axis_alignment(Align::Stretch);
        if !connected {
            page = page.child(offline(cx));
        }
        let body: Box<dyn Widget> = if conversations.is_empty() {
            Box::new(
                EmptyState::new("Nobody yet")
                    .icon(Icons::FORUM)
                    .description("Whoever signs in on the same server appears here."),
            )
        } else {
            Box::new(ListView::new(conversations.len(), HEIGHT, move |i| {
                ConversationTile {
                    conversation: conversations[i].clone(),
                }
                .into_widget()
            }))
        };
        Scaffold::new()
            .background(theme.background)
            .app_bar(
                AppBar::new().title(Text::new("Messenger")).action(
                    IconButton::new(Icons::LOGOUT)
                        .label("Sign out")
                        .on_press(move || {
                            sync.sign_out();
                            router.go(Route::SignIn.location());
                        }),
                ),
            )
            .body(page.child(Expanded::new(body)))
            .build()
    }
}

/// What is shown while the server does not answer.
pub fn offline(cx: &BuildContext) -> Box<dyn Widget> {
    let theme = cx.theme();
    Box::new(
        Container::new()
            .color(theme.scheme.surface_container_high)
            .padding_each(6.0, 16.0, 6.0, 16.0)
            .child(
                Text::new("Connecting… What you write will be sent then.")
                    .size(13.0)
                    .color(theme.on_surface),
            ),
    )
}
