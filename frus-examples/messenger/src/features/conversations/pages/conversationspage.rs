use frus::{
    Align, AppBar, BuildContext, Column, Container, EmptyState, Expanded, IconButton, Icons,
    ListView, Routes as _, Scaffold, SimpleDialog, SimpleDialogOption, StatelessWidget, Text,
    Widget,
};

use crate::common::routers::Route;
use crate::features::conversations::widgets::conversation_tile::{ConversationTile, HEIGHT};
use crate::models::messenger::Messenger;
use crate::services::alerts::{AlertState, Alerts};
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
        let alerts = cx
            .service::<Alerts>()
            .expect("the application's root has one");
        let state = cx.select(AlertState::clone);
        let mut bar = AppBar::new().title(Text::new("Messenger"));
        if let Some(bell) = bell(&state, &alerts) {
            bar = bar.action(bell);
        }
        let bar = bar.action(IconButton::new(Icons::LOGOUT).label("Sign out").on_press(
            move || {
                sync.sign_out();
                router.go(Route::SignIn.location());
            },
        ));
        let page = Scaffold::new()
            .background(theme.background)
            .app_bar(bar)
            .body(page.child(Expanded::new(body)));
        Box::new(who_brings_them(&state, &alerts).body(page))
    }
}

/// Turns notifications on and off, where there can be some.
fn bell(state: &AlertState, alerts: &Alerts) -> Option<IconButton> {
    let alerts = alerts.clone();
    match state {
        AlertState::Unavailable => None,
        AlertState::On => Some(
            IconButton::new(Icons::NOTIFICATIONS_ON)
                .label("Turn off notifications")
                .on_press(move || alerts.turn_off()),
        ),
        AlertState::Asking => {
            Some(IconButton::new(Icons::NOTIFICATIONS_OFF).label("Turning on notifications"))
        }
        AlertState::Off | AlertState::Choose(_) => Some(
            IconButton::new(Icons::NOTIFICATIONS_OFF)
                .label("Turn on notifications")
                .on_press(move || alerts.turn_on(None)),
        ),
    }
}

/// Asks which application brings notifications, when several could.
fn who_brings_them(state: &AlertState, alerts: &Alerts) -> SimpleDialog {
    let services = match state {
        AlertState::Choose(services) => services.as_slice(),
        _ => &[],
    };
    let cancel = alerts.clone();
    let dialog = SimpleDialog::new(!services.is_empty())
        .title("Receive notifications through")
        .on_dismiss(move || cancel.cancel());
    services.iter().fold(dialog, |dialog, service| {
        let (alerts, id) = (alerts.clone(), service.id.clone());
        dialog.option(
            SimpleDialogOption::with_child(Text::new(service.name.clone()))
                .on_press(move || alerts.turn_on(Some(id.clone())))
                .build(),
        )
    })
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
