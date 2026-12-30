//! What a photo or a video looks like in its bubble.

use std::sync::atomic::Ordering;
use std::time::Duration;

use frus::{
    BoxFit, BuildContext, Center, CircularProgressIndicator, ClipRRect, Color, Container,
    GestureDetector, Icon, Icons, Image, ImageBytes, ImagePlaceholder, Positioned, Routes as _,
    Stack, StackFit, StatelessWidget, Text, Widget,
};
use messenger_protocol::Body;

use crate::common::routers::Route;
use crate::models::message::{length, Message};
use crate::models::messenger::Messenger;
use crate::services::api::Api;

/// The picture of a photo message, from the nearest place that has it.
pub fn picture(message: &Message, server: &str) -> Image {
    let Body::Photo { media, .. } = &message.body else {
        return Image::network("");
    };
    match message.local.as_ref().map(|l| (&l.bytes, &l.path)) {
        Some((Some(bytes), _)) => Image::bytes(bytes),
        Some((None, Some(path))) => Image::file(path),
        _ => Image::network(Api::media_url(server, media)),
    }
}

/// The size of a photo's place in the conversation: its own proportions, within reason.
pub fn place(width: u32, height: u32) -> (f32, f32) {
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (240.0 / width).min(300.0 / height);
    ((width * scale).max(90.0), (height * scale).max(90.0))
}

/// A photo or a video in a bubble: pressed, it opens on the whole screen.
pub struct Attachment {
    pub message: Message,
}

impl StatelessWidget for Attachment {
    fn build(&self, cx: &BuildContext) -> Box<dyn Widget> {
        let message = &self.message;
        let server = cx.select(|m: &Messenger| {
            let account = m.account.as_ref();
            account.map(|a| a.server.clone()).unwrap_or_default()
        });
        // Read once, and not at each build: a preview's bytes are in the message.
        let preview = cx.use_memo(message.id.clone(), || match &message.body {
            Body::Video { preview, .. } => preview
                .as_ref()
                .map(|p| (ImageBytes::from(p.jpeg.clone()), place(p.width, p.height))),
            _ => None,
        });
        let (width, height, content): (f32, f32, Box<dyn Widget>) = match &message.body {
            Body::Photo { width, height, .. } => {
                let (width, height) = place(*width, *height);
                let picture = picture(message, &server)
                    .size(width, height)
                    .fit(BoxFit::Cover)
                    .semantic_label("Photo")
                    .placeholder(cx.theme().scheme.surface_variant)
                    .error_placeholder(ImagePlaceholder::from(Icon::new(Icons::BROKEN_IMAGE)));
                (width, height, Box::new(picture))
            }
            Body::Video { seconds, .. } => {
                let (width, height) = preview.as_ref().as_ref().map_or((240.0, 150.0), |p| p.1);
                let picture = preview.as_ref().as_ref().map(|(jpeg, _)| {
                    Image::bytes(jpeg)
                        .size(width, height)
                        .fit(BoxFit::Cover)
                        .semantic_label("Video")
                });
                (width, height, Box::new(film(*seconds, picture)))
            }
            Body::Text { .. } | Body::Voice { .. } => return Box::new(Container::new()),
        };
        let mut stack = Stack::new()
            .fit(StackFit::Expand)
            .width(width)
            .height(height)
            .layer(content);
        // The model is told when a file starts and ends; in between only this looks at it.
        let id = message.id.clone();
        let uploading = cx.watch::<Messenger>().with(|m| m.uploading(&id));
        if let Some(gone) = uploading {
            let runtime = cx.use_state(|| 0u32);
            let shown = runtime.clone();
            let now = gone.clone();
            cx.use_interval(Duration::from_millis(200), move || {
                shown.set(now.load(Ordering::Relaxed));
            });
            let part = runtime.get() as f32 / 1000.0;
            // All gone, the server has still to answer.
            let wheel = CircularProgressIndicator::with_value((part < 1.0).then_some(part));
            stack = stack.layer(Positioned::fill(
                Container::new()
                    .color(Color::rgba(0.0, 0.0, 0.0, 0.4))
                    .child(Center::new(
                        wheel.color(Color::WHITE).semantics_label("Sending"),
                    )),
            ));
        }
        let (router, peer, id) = (cx.router(), message.peer.clone(), message.id.clone());
        Box::new(
            GestureDetector::new(ClipRRect::new(12.0).child(stack)).on_tap(move || {
                let (peer, id) = (peer.clone(), id.clone());
                router.push(Route::Media { peer, id }.location());
            }),
        )
    }
}

/// A video not opened yet, over what it looks like when that is known.
fn film(seconds: u32, preview: Option<Image>) -> Stack {
    let mut film = Stack::new()
        .fit(StackFit::Expand)
        .layer(Container::new().color(Color::rgb(0.09, 0.1, 0.12)));
    if let Some(preview) = preview {
        film = film
            .layer(preview)
            // What is written over it stays readable.
            .layer(Positioned::fill(
                Container::new().color(Color::rgba(0.0, 0.0, 0.0, 0.25)),
            ));
    }
    film = film.layer(Positioned::fill(Center::new(
        Icon::new(Icons::PLAY_CIRCLE).size(52.0).color(Color::WHITE),
    )));
    if seconds > 0 {
        film = film.layer(
            Positioned::new(Text::new(length(seconds)).size(12.0).color(Color::WHITE))
                .left(10.0)
                .bottom(8.0),
        );
    }
    film
}
