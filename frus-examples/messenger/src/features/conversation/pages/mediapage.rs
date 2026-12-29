use frus::{
    AnnotatedRegion, AppBar, BoxFit, BuildContext, Center, CircularProgressIndicator, Color,
    InteractiveViewer, Positioned, SafeArea, Scaffold, Stack, StackFit, State, StateContext,
    StatefulWidget, StatelessWidget, SystemUiOverlayStyle, Text, VideoControls, VideoPlayer,
    VideoPlayerController, Widget,
};
use messenger_protocol::Body;

use crate::features::conversation::widgets::attachment::picture;
use crate::models::message::Message;
use crate::models::messenger::Messenger;
use crate::services::media;

/// A photo or a video on the whole screen.
#[derive(Clone)]
pub struct MediaPage {
    pub peer: String,
    pub id: String,
}

impl StatelessWidget for MediaPage {
    fn build(&self, cx: &BuildContext) -> Box<dyn Widget> {
        let (peer, id) = (self.peer.clone(), self.id.clone());
        let message = cx.select(move |m: &Messenger| m.message(&peer, &id));
        let server = cx.read::<Messenger>().with(|m| {
            let account = m.account.as_ref();
            account.map(|a| a.server.clone()).unwrap_or_default()
        });
        let body: Box<dyn Widget> = match message {
            Some(message) if matches!(message.body, Body::Photo { .. }) => Box::new(
                // In a stack that expands, the photo has the room's size and not its own.
                InteractiveViewer::new().child(
                    Stack::new()
                        .fit(StackFit::Expand)
                        .layer(picture(&message, &server).fit(BoxFit::Contain)),
                ),
            ),
            Some(message) if matches!(message.body, Body::Video { .. }) => {
                Box::new(Film { message }.into_widget())
            }
            _ => Box::new(Center::new(
                Text::new("This message is not here any more").color(Color::WHITE),
            )),
        };
        // The system's icons are read on black, whatever the theme is.
        Box::new(AnnotatedRegion::new(
            SystemUiOverlayStyle::for_background(Color::BLACK),
            Scaffold::new()
                .background(Color::BLACK)
                .app_bar(
                    AppBar::new()
                        .background(Color::BLACK)
                        .foreground(Color::WHITE),
                )
                .body(body),
        ))
    }
}

/// A video, fetched first, that plays as soon as it can.
#[derive(Clone)]
struct Film {
    message: Message,
}

#[derive(Default)]
struct FilmState {
    player: Option<VideoPlayerController>,
    error: Option<&'static str>,
}

impl StatefulWidget for Film {
    type State = FilmState;

    fn create_state(&self) -> FilmState {
        FilmState::default()
    }
}

impl State for FilmState {
    type Widget = Film;

    fn init_state(&mut self, cx: &StateContext<Self>) {
        let state = cx.handle();
        let message = cx.widget().message.clone();
        let Some(account) = cx.read::<Messenger>().with(|m| m.account.clone()) else {
            return;
        };
        state.clone().spawn(async move {
            let found = media::video(&message, &account).await;
            state.set_state(|s| match found {
                Ok(player) => {
                    // A failure shows in the picture's place.
                    drop(player.initialize());
                    player.play();
                    s.player = Some(player);
                }
                Err(_) => s.error = Some("This video could not be fetched"),
            });
        });
    }

    fn dispose(&mut self) {
        if let Some(player) = self.player.take() {
            player.dispose();
        }
    }

    fn build(&self, _cx: &StateContext<Self>) -> Box<dyn Widget> {
        match (&self.player, self.error) {
            (Some(player), _) => Box::new(
                Stack::new()
                    .fit(StackFit::Expand)
                    .layer(
                        VideoPlayer::new(player)
                            .background(Color::BLACK)
                            .into_widget(),
                    )
                    // The bar of the controls stays above the system's.
                    .layer(Positioned::fill(SafeArea::new(
                        VideoControls::new(player).into_widget(),
                    ))),
            ),
            (None, Some(error)) => Box::new(Center::new(Text::new(error).color(Color::WHITE))),
            (None, None) => Box::new(Center::new(
                CircularProgressIndicator::new()
                    .color(Color::WHITE)
                    .semantics_label("Fetching the video"),
            )),
        }
    }
}
