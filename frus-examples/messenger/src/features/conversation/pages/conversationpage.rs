use std::rc::Rc;

use frus::{
    host, Align, AppBar, AudioRecorder, CalendarDate, ChatComposer, ChatList, ChatListState,
    ChatMessage, Column, Expanded, IconButton, Icons, LinearProgressIndicator, MainAxisSize,
    MessageStatus, Permission, RecordConfig, Routes as _, Row, SafeArea, Scaffold, SnackBar, State,
    StateContext, StatefulWidget, StatelessWidget, Text, Widget,
};
use messenger_protocol::Body;

use crate::common::clock;
use crate::common::routers::Route;
use crate::features::conversation::widgets::{
    attachment::Attachment, recording_bar::RecordingBar, voice_note::VoiceNote,
};
use crate::features::conversations::pages::conversationspage::offline;
use crate::models::message::{Delivery, Message};
use crate::models::messenger::Messenger;
use crate::services::sync::{new_id, Sync};
use crate::services::{attach, media};

/// The messages exchanged with one person, and where the next one is written.
#[derive(Clone)]
pub struct ConversationPage {
    pub peer: String,
}

pub struct ConversationState {
    peer: String,
    sync: Option<Rc<Sync>>,
    draft: String,
    list: ChatListState,
    /// A voice message being recorded, and the name of its file.
    voice: Option<(String, AudioRecorder)>,
    /// How far the video being made smaller is.
    preparing: Option<f32>,
}

impl StatefulWidget for ConversationPage {
    type State = ConversationState;

    fn create_state(&self) -> ConversationState {
        ConversationState {
            peer: self.peer.clone(),
            sync: None,
            draft: String::new(),
            list: ChatListState::new(),
            voice: None,
            preparing: None,
        }
    }
}

/// How the framework's conversation shows a message.
fn shown(message: &Message, name: &str) -> ChatMessage {
    let text = match &message.body {
        Body::Text { text } => text.as_str(),
        _ => "",
    };
    let time = clock::local_seconds(message.at);
    if !message.outgoing {
        return ChatMessage::incoming(&message.id, &message.peer, text, time).author_name(name);
    }
    ChatMessage::outgoing(&message.id, text, time).status(match message.delivery {
        Delivery::Failed => MessageStatus::Failed,
        Delivery::Waiting => MessageStatus::Sending,
        Delivery::Sent => MessageStatus::Sent,
        Delivery::Delivered => MessageStatus::Delivered,
        Delivery::Read => MessageStatus::Read,
    })
}

impl ConversationState {
    fn sync(&self) -> &Sync {
        self.sync.as_ref().expect("set in `init_state`")
    }

    fn send(&mut self) {
        let text = self.draft.trim().to_owned();
        if !text.is_empty() {
            self.draft.clear();
            self.sync()
                .write(new_id(), &self.peer, Body::Text { text }, None);
            self.list = self.list.jump_to_newest();
        }
    }

    /// The composer, or the bar of the voice message being recorded.
    fn bottom(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let state = cx.handle();
        if let Some((id, recorder)) = &self.voice {
            let stop = |send: bool| {
                let (state, recorder, id) = (state.clone(), recorder.clone(), id.clone());
                let (sync, peer) = (self.sync().clone(), self.peer.clone());
                frus::Callback::new(move || {
                    let (state, recorder, id) = (state.clone(), recorder.clone(), id.clone());
                    let (sync, peer) = (sync.clone(), peer.clone());
                    frus::spawn_local(async move {
                        if !send {
                            recorder.cancel().await;
                        }
                        state.set_state(|s| s.voice = None);
                        if !send {
                            return;
                        }
                        let sent = match recorder.stop().await {
                            Ok(note) => attach::voice(&sync, &peer, id, &note).await,
                            Err(why) => {
                                frus::log::warn!("{why}");
                                Err("The recording failed")
                            }
                        };
                        say(sent);
                    });
                })
            };
            return Box::new(
                RecordingBar {
                    recorder: recorder.clone(),
                    on_cancel: stop(false),
                    on_send: stop(true),
                }
                .into_widget(),
            );
        }

        let (router, peer) = (cx.router(), self.peer.clone());
        let camera = IconButton::new(Icons::PHOTO_CAMERA)
            .label("Camera")
            .on_press(move || {
                let peer = peer.clone();
                router.push(Route::Camera { peer }.location());
            });
        let (sync, peer) = (self.sync().clone(), self.peer.clone());
        let page = state.clone();
        let pick = IconButton::new(Icons::ATTACH_FILE)
            .label("Photos and videos")
            .on_press(move || {
                let (sync, peer, page) = (sync.clone(), peer.clone(), page.clone());
                frus::spawn_local(async move {
                    let progress = |done| page.set_state(|s| s.preparing = done);
                    say(attach::picked(&sync, &peer, progress).await);
                });
            });
        let composer = ChatComposer::new(
            &self.draft,
            cx.handler(|s: &mut Self, draft: String| {
                if !draft.is_empty() {
                    s.sync().typing(&s.peer);
                }
                s.draft = draft;
            }),
        )
        .on_send(cx.callback(Self::send))
        .attachment(Row::new().child(pick).child(camera));
        let mut row = Row::new()
            .cross_axis_alignment(Align::Center)
            .child(Expanded::new(composer));
        if self.draft.trim().is_empty() {
            let record = move || {
                let state = state.clone();
                frus::spawn_local(async move {
                    match record().await {
                        Ok(voice) => state.set_state(|s| s.voice = Some(voice)),
                        Err(why) => say(Err(why)),
                    }
                });
            };
            row = row.child(
                IconButton::new(Icons::MIC)
                    .label("Record a voice message")
                    .on_press(record),
            );
        }
        let Some(done) = self.preparing else {
            return Box::new(row);
        };
        Box::new(
            Column::new()
                .main_axis_size(MainAxisSize::Min)
                .child(LinearProgressIndicator::new(done).semantics_label("Preparing the video"))
                .child(row),
        )
    }
}

/// Starts recording a voice message.
async fn record() -> Result<(String, AudioRecorder), &'static str> {
    if !Permission::Microphone.request().await.is_granted() {
        return Err("The microphone was not allowed");
    }
    let id = new_id();
    let recorder = AudioRecorder::new();
    // Plenty for speech, and light to send.
    let config = RecordConfig {
        sample_rate: 16_000,
        channels: 1,
        bit_rate: 32_000,
    };
    let path = media::folder()
        .unwrap_or_default()
        .join(format!("{id}.m4a"));
    match recorder.start_with(path, config).await {
        Ok(()) => Ok((id, recorder)),
        Err(why) => {
            frus::log::warn!("{why}");
            Err("The microphone could not be opened")
        }
    }
}

fn say(result: Result<(), &'static str>) {
    if let Err(why) = result {
        host::show_snack_bar(SnackBar::new(why));
    }
}

impl State for ConversationState {
    type Widget = ConversationPage;

    fn init_state(&mut self, cx: &StateContext<Self>) {
        let sync = cx
            .service::<Sync>()
            .expect("the application's root has one");
        // After this build: it changes the model the page is about to read.
        let (opening, peer) = (sync.clone(), self.peer.clone());
        frus::spawn_local(async move { opening.open(&peer) });
        self.sync = Some(sync);
    }

    fn dispose(&mut self) {
        let (sync, peer) = (self.sync().clone(), self.peer.clone());
        let voice = self.voice.take();
        frus::spawn_local(async move {
            sync.close(&peer);
            if let Some((_, recorder)) = voice {
                recorder.cancel().await;
            }
        });
    }

    fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let theme = cx.theme();
        let peer = self.peer.clone();
        let (talk, name, typing, connected) = cx.select(move |m: &Messenger| {
            let talk = m.talk(&peer);
            (talk, m.name(&peer), m.is_typing(&peer), m.connected)
        });
        let messages: Vec<ChatMessage> = talk.iter().map(|m| shown(m, &name)).collect();

        let list = ChatList::new(
            messages,
            &self.list,
            cx.handler(|s: &mut Self, list: ChatListState| s.list = list),
        )
        .show_names(false)
        .today(CalendarDate::from_days(clock::today()))
        .show_avatars(false)
        .typing(typing.then(|| name.clone()))
        .on_retry(cx.handler(|s: &mut Self, id: String| s.sync().retry(&s.peer, &id)))
        .attachment(move |shown| {
            let message = talk.iter().find(|m| m.id == shown.id)?.clone();
            Some(match message.body {
                Body::Text { .. } => return None,
                Body::Voice { .. } => VoiceNote { message }.into_widget(),
                Body::Photo { .. } | Body::Video { .. } => Attachment { message }.into_widget(),
            })
        });

        let mut page = Column::new().cross_axis_alignment(Align::Stretch);
        if !connected {
            page = page.child(offline(cx));
        }
        Scaffold::new()
            .background(theme.background)
            .app_bar(AppBar::new().title(Text::new(name)))
            .body(
                page.child(Expanded::new(list))
                    .child(SafeArea::new(self.bottom(cx))),
            )
            .build()
    }
}
