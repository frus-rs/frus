use std::cell::RefCell;

use frus::{
    host, Align, AudioPlayer, Color, Column, IconButton, Icons, LinearProgressIndicator,
    MainAxisSize, Row, SnackBar, State, StateContext, StatefulWidget, Text, Widget,
};
use messenger_protocol::Body;

use crate::models::message::{length, Message};
use crate::models::messenger::Messenger;
use crate::services::media;

thread_local! {
    /// The one that plays: starting another stops it.
    static PLAYING: RefCell<Option<AudioPlayer>> = const { RefCell::new(None) };
}

/// A voice message: pressed, it is fetched the first time, and plays.
#[derive(Clone)]
pub struct VoiceNote {
    pub message: Message,
}

#[derive(Default)]
pub struct VoiceNoteState {
    player: Option<AudioPlayer>,
    fetching: bool,
}

impl StatefulWidget for VoiceNote {
    type State = VoiceNoteState;

    fn create_state(&self) -> VoiceNoteState {
        VoiceNoteState::default()
    }
}

fn play(player: &AudioPlayer) {
    let before = PLAYING.with(|playing| playing.replace(Some(player.clone())));
    if let Some(before) = before {
        before.pause();
    }
    player.play();
}

impl State for VoiceNoteState {
    type Widget = VoiceNote;

    fn dispose(&mut self) {
        // It goes on being heard while the conversation is scrolled away from it.
        self.player = None;
    }

    fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let theme = cx.theme();
        let message = cx.widget().message.clone();
        let Body::Voice { seconds, .. } = message.body else {
            return Box::new(Text::new(""));
        };
        let ink: Color = match message.outgoing {
            true => theme.on_primary,
            false => theme.on_surface,
        };
        let value = self.player.as_ref().map(AudioPlayer::value);
        let playing = value.as_ref().is_some_and(|v| v.is_playing);
        let (progress, time) = match &value {
            Some(v) if v.is_initialized && !v.is_completed => {
                (v.progress(), v.position.as_secs() as u32)
            }
            _ => (0.0, seconds),
        };

        let state = cx.handle();
        let account = cx.read::<Messenger>().with(|m| m.account.clone());
        let press = cx.callback(move |s: &mut VoiceNoteState| {
            match &s.player {
                Some(player) if player.is_playing() => return player.pause(),
                Some(player) => return play(player),
                None => {}
            }
            let (Some(account), false) = (account.clone(), s.fetching) else {
                return;
            };
            s.fetching = true;
            let (state, message) = (state.clone(), message.clone());
            state.clone().spawn(async move {
                let found = media::voice(&message, &account).await;
                state.set_state(|s| {
                    s.fetching = false;
                    match found {
                        Ok(player) => {
                            play(&player);
                            s.player = Some(player);
                        }
                        Err(_) => host::show_snack_bar(SnackBar::new(
                            "This voice message could not be fetched",
                        )),
                    }
                });
            });
        });
        Box::new(
            Row::new()
                .spacing(6.0)
                .cross_axis_alignment(Align::Center)
                .child(
                    IconButton::new(match playing {
                        true => Icons::PAUSE,
                        false => Icons::PLAY_ARROW,
                    })
                    .label(if playing { "Pause" } else { "Play" })
                    .icon_color(ink)
                    .on_press(press),
                )
                .child(
                    Column::new()
                        .spacing(6.0)
                        .main_axis_size(MainAxisSize::Min)
                        .cross_axis_alignment(Align::Start)
                        .child(
                            LinearProgressIndicator::new(progress)
                                .width(150.0)
                                .color(ink)
                                .track_color(Color::rgba(ink.r, ink.g, ink.b, 0.3)),
                        )
                        .child(Text::new(length(time)).size(12.0).color(ink)),
                ),
        )
    }
}
