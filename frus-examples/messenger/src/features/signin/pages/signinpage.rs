use frus::{
    Align, Button, Center, Column, Container, Icon, Icons, KeyboardType, Routes as _, Scaffold,
    SingleChildScrollView, State, StateContext, StatefulWidget, Text, TextField, Widget,
};

use crate::common::routers::Route;
use crate::services::api::{server_address, ApiError};
use crate::services::sync::Sync;

/// A name and a server: there is no password.
#[derive(Clone)]
pub struct SignInPage;

pub struct SignInState {
    name: String,
    server: String,
    asking: bool,
    error: Option<&'static str>,
}

impl StatefulWidget for SignInPage {
    type State = SignInState;

    fn create_state(&self) -> SignInState {
        SignInState {
            name: String::new(),
            server: "127.0.0.1".into(),
            asking: false,
            error: None,
        }
    }
}

impl State for SignInState {
    type Widget = SignInPage;

    fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let theme = cx.theme();
        let (state, router) = (cx.handle(), cx.router());
        let sync = cx
            .service::<Sync>()
            .expect("the application's root has one");
        let sign_in = cx.callback(move |s: &mut SignInState| {
            s.error = None;
            let Some(server) = server_address(&s.server) else {
                s.error = Some("This is not an address");
                return;
            };
            let name = s.name.trim().to_owned();
            if name.is_empty() || s.asking {
                return;
            }
            s.asking = true;
            let (state, router, sync) = (state.clone(), router.clone(), sync.clone());
            frus::spawn_local(async move {
                let answer = sync.sign_in(server, name).await;
                state.set_state(|s| {
                    s.asking = false;
                    s.error = match answer {
                        Ok(()) => None,
                        Err(ApiError::Offline) => Some("The server does not answer"),
                        Err(_) => Some("The server refuses this name"),
                    };
                });
                if answer.is_ok() {
                    router.go(Route::Conversations.location());
                }
            });
        });

        let mut form = Column::new()
            .spacing(16.0)
            .cross_axis_alignment(Align::Stretch)
            .child(Center::new(
                Icon::new(Icons::FORUM).size(56.0).color(theme.primary),
            ))
            .child(Center::new(Text::new("Messenger").size(26.0)))
            .child(
                TextField::new(self.name.as_str())
                    .label("Your name")
                    .on_input(cx.handler(|s: &mut SignInState, name: String| s.name = name))
                    .on_submit(sign_in.clone()),
            )
            .child(
                TextField::new(self.server.as_str())
                    .label("Server")
                    .helper("The address the server printed when it started")
                    .keyboard_type(KeyboardType::Url)
                    .on_input(cx.handler(|s: &mut SignInState, server: String| s.server = server))
                    .on_submit(sign_in.clone()),
            )
            .child(
                Button::new(if self.asking {
                    "Signing in…"
                } else {
                    "Sign in"
                })
                .enabled(!self.asking && !self.name.trim().is_empty())
                .on_press(sign_in),
            );
        if let Some(error) = self.error {
            form = form.child(Text::new(error).color(theme.error));
        }
        Scaffold::new()
            .background(theme.background)
            .body(Center::new(
                SingleChildScrollView::new()
                    .padding(24.0)
                    .child(Container::new().max_width(420.0).child(form)),
            ))
            .build()
    }
}
