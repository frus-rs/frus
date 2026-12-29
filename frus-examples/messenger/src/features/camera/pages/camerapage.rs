use std::rc::Rc;
use std::time::Duration;

use frus::{
    available_cameras, host, Align, AnnotatedRegion, BoxFit, Button, CameraController,
    CameraDescription, CameraError, CameraLensDirection, CameraPreview, Center,
    CircularProgressIndicator, Color, Column, Container, Expanded, Icon, IconButton, Icons, Image,
    ImageBytes, Justify, MainAxisSize, Positioned, ResolutionPreset, Row, SafeArea, Scaffold,
    SnackBar, Stack, StackFit, State, StateContext, StatefulWidget, StatelessWidget,
    SystemUiOverlayStyle, Text, Variant, VideoControls, VideoPlayer, VideoPlayerController,
    VideoRecordConfig, VideoRecording, Widget,
};

use crate::models::message::length;
use crate::services::sync::{new_id, Sync};
use crate::services::{attach, media};

/// Under a white glyph over the preview, for a scene as light as it is.
const SHADE: Color = Color::rgba(0.0, 0.0, 0.0, 0.4);

/// Takes a photo or films a video for `peer`, and shows it before it goes.
#[derive(Clone)]
pub struct CameraPage {
    pub peer: String,
}

/// What was taken, on the screen for the person to decide.
#[derive(Clone)]
enum Shot {
    Photo(ImageBytes),
    Video {
        id: String,
        video: Rc<VideoRecording>,
        player: VideoPlayerController,
    },
}

#[derive(Default)]
pub struct CameraState {
    cameras: Vec<CameraDescription>,
    camera: Option<CameraController>,
    error: Option<String>,
    /// Between a press and its effect: a second press does nothing.
    busy: bool,
    /// The name of the video being filmed.
    filming: Option<String>,
    shot: Option<Shot>,
}

impl StatefulWidget for CameraPage {
    type State = CameraState;

    fn create_state(&self) -> CameraState {
        CameraState::default()
    }
}

/// Opens the back camera, or the one there is.
async fn open() -> Result<(Vec<CameraDescription>, CameraController), CameraError> {
    let cameras = available_cameras().await?;
    let back = cameras
        .iter()
        .find(|c| c.lens_direction == CameraLensDirection::Back);
    let first = back.or(cameras.first()).cloned();
    let camera = CameraController::new(first.ok_or(CameraError::NotFound)?, ResolutionPreset::High);
    camera.initialize().await?;
    Ok((cameras, camera))
}

impl CameraState {
    /// Runs `work` with the camera, one at a time, and says what went wrong.
    fn with_camera<F>(
        &mut self,
        cx: &frus::StateHandle<Self>,
        work: impl FnOnce(CameraController) -> F,
    ) where
        F: std::future::Future<Output = Result<Box<dyn FnOnce(&mut Self)>, CameraError>> + 'static,
    {
        let (Some(camera), false) = (self.camera.clone(), self.busy) else {
            return;
        };
        self.busy = true;
        let state = cx.clone();
        let work = work(camera);
        cx.spawn(async move {
            let done = work.await;
            state.set_state(|s| {
                s.busy = false;
                match done {
                    Ok(change) => change(s),
                    Err(why) => {
                        s.filming = None;
                        host::show_snack_bar(SnackBar::new(why.to_string()));
                    }
                }
            });
        });
    }

    fn take_picture(&mut self, cx: &frus::StateHandle<Self>) {
        self.with_camera(cx, |camera| async move {
            let picture = camera.take_picture().await?;
            let photo = ImageBytes::from(picture.bytes);
            Ok(Box::new(move |s: &mut Self| s.shot = Some(Shot::Photo(photo))) as Box<_>)
        });
    }

    fn film(&mut self, cx: &frus::StateHandle<Self>) {
        if let Some(id) = self.filming.clone() {
            return self.with_camera(cx, |camera| async move {
                let video = camera.stop_video_recording().await?;
                let player = video.player();
                // Opened now, so that its first picture is there; a failure shows in its place.
                drop(player.initialize());
                Ok(Box::new(move |s: &mut Self| {
                    s.filming = None;
                    s.shot = Some(Shot::Video {
                        id,
                        player,
                        video: Rc::new(video),
                    });
                }) as Box<_>)
            });
        }
        let id = new_id();
        self.with_camera(cx, |camera| async move {
            let config = VideoRecordConfig {
                bit_rate: Some(2_500_000),
                path: media::folder().map(|folder| folder.join(format!("{id}.mp4"))),
                ..VideoRecordConfig::default()
            };
            camera.start_video_recording_with(config).await?;
            Ok(Box::new(move |s: &mut Self| s.filming = Some(id)) as Box<_>)
        });
    }

    /// The other camera; the recording goes on.
    fn turn(&mut self, cx: &frus::StateHandle<Self>) {
        let Some(now) = self.camera.as_ref().map(|c| c.description()) else {
            return;
        };
        let at = self.cameras.iter().position(|c| *c == now).unwrap_or(0);
        let next = self.cameras[(at + 1) % self.cameras.len()].clone();
        self.with_camera(cx, |camera| async move {
            camera.set_description(next).await?;
            Ok(Box::new(|_: &mut Self| {}) as Box<_>)
        });
    }

    /// Back to the camera: what was taken goes away, with its file.
    fn again(&mut self) {
        if let Some(Shot::Video { video, player, .. }) = self.shot.take() {
            player.dispose();
            if let Some(path) = video.path() {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    /// What was taken, and what to do with it.
    fn review(&self, shot: &Shot, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let seen: Box<dyn Widget> = match shot {
            // In a stack that expands, the photo has the room's size and not its own.
            Shot::Photo(photo) => Box::new(
                Stack::new().fit(StackFit::Expand).layer(
                    Image::bytes(photo)
                        .fit(BoxFit::Contain)
                        .semantic_label("Your photo"),
                ),
            ),
            Shot::Video { player, .. } => Box::new(
                Stack::new()
                    .fit(StackFit::Expand)
                    .layer(
                        VideoPlayer::new(player)
                            .background(Color::BLACK)
                            .into_widget(),
                    )
                    .layer(Positioned::fill(VideoControls::new(player).into_widget())),
            ),
        };
        let sync = cx
            .service::<Sync>()
            .expect("the application's root has one");
        let (router, peer, shot) = (cx.router(), cx.widget().peer.clone(), shot.clone());
        let send = cx.callback(move |s: &mut Self| {
            if std::mem::replace(&mut s.busy, true) {
                return;
            }
            let (sync, router) = (sync.clone(), router.clone());
            let (peer, shot) = (peer.clone(), shot.clone());
            frus::spawn_local(async move {
                let sent = match &shot {
                    Shot::Photo(photo) => attach::photo(&sync, &peer, photo, "image/jpeg").await,
                    Shot::Video { id, video, player } => {
                        player.dispose();
                        attach::video(&sync, &peer, id.clone(), video).await
                    }
                };
                if let Err(why) = sent {
                    host::show_snack_bar(SnackBar::new(why));
                }
                router.pop();
            });
        });
        Box::new(
            Column::new()
                .child(Expanded::new(seen))
                .child(SafeArea::new(
                    Container::new().padding(16.0).child(
                        Row::new()
                            .main_axis_alignment(Justify::SpaceBetween)
                            .child(
                                Button::new("Again")
                                    .variant(Variant::Tonal)
                                    .on_press(cx.callback(Self::again)),
                            )
                            .child(Button::new("Send").on_press(send)),
                    ),
                )),
        )
    }

    /// The buttons over the preview.
    fn controls(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let white = |icon, label: &str| {
            IconButton::new(icon)
                .label(label)
                .size(56.0)
                .icon_size(30.0)
                .color(SHADE)
                .icon_color(Color::WHITE)
        };
        let on = |act: fn(&mut Self, &frus::StateHandle<Self>)| {
            let state = cx.handle();
            cx.callback(move |s: &mut Self| act(s, &state))
        };
        let filming = self.filming.is_some();
        let mut row = Row::new()
            .main_axis_alignment(Justify::SpaceEvenly)
            .cross_axis_alignment(Align::Center)
            .child(white(Icons::PHOTO_CAMERA, "Take a photo").on_press(on(Self::take_picture)))
            .child(match filming {
                true => white(Icons::STOP, "Stop filming")
                    .color(cx.theme().error)
                    .on_press(on(Self::film)),
                false => white(Icons::VIDEOCAM, "Film a video").on_press(on(Self::film)),
            });
        if self.cameras.len() > 1 {
            let other = white(Icons::FLIP_CAMERA_ANDROID, "The other camera");
            row = row.child(other.on_press(on(Self::turn)));
        }
        Box::new(SafeArea::new(Container::new().padding(16.0).child(row)))
    }
}

impl State for CameraState {
    type Widget = CameraPage;

    fn init_state(&mut self, cx: &StateContext<Self>) {
        let state = cx.handle();
        state.clone().spawn(async move {
            let opened = open().await;
            state.set_state(|s| match opened {
                Ok((cameras, camera)) => {
                    s.cameras = cameras;
                    s.camera = Some(camera);
                }
                Err(why) => s.error = Some(why.to_string()),
            });
        });
    }

    fn dispose(&mut self) {
        if let Some(camera) = self.camera.take() {
            camera.dispose();
        }
    }

    fn build(&self, cx: &StateContext<Self>) -> Box<dyn Widget> {
        let router = cx.router();
        let close = IconButton::new(Icons::CLOSE)
            .label("Close the camera")
            .color(SHADE)
            .icon_color(Color::WHITE)
            .on_press(move || {
                router.pop();
            });
        let body: Box<dyn Widget> = match (&self.shot, &self.camera, &self.error) {
            (Some(shot), ..) => self.review(shot, cx),
            (None, Some(camera), _) => {
                // The counter: this page is built again twice a second while it films.
                if self.filming.is_some() {
                    cx.use_interval(Duration::from_millis(500), cx.callback(|_| {}));
                }
                let mut top = Row::new()
                    .spacing(8.0)
                    .cross_axis_alignment(Align::Center)
                    .child(close);
                if self.filming.is_some() {
                    let elapsed = camera.video_recording_elapsed().as_secs() as u32;
                    top = top.child(
                        Container::new()
                            .color(SHADE)
                            .radius(12.0)
                            .padding(8.0)
                            .child(
                                Row::new()
                                    .main_axis_size(MainAxisSize::Min)
                                    .spacing(8.0)
                                    .cross_axis_alignment(Align::Center)
                                    .child(
                                        Icon::new(Icons::FIBER_MANUAL_RECORD)
                                            .size(16.0)
                                            .color(cx.theme().error),
                                    )
                                    .child(Text::new(length(elapsed)).color(Color::WHITE)),
                            ),
                    );
                }
                Box::new(
                    Stack::new()
                        .fit(StackFit::Expand)
                        .layer(CameraPreview::new(camera))
                        .layer(Positioned::new(SafeArea::new(top)).left(8.0).top(8.0))
                        .layer(
                            Positioned::new(self.controls(cx))
                                .left(0.0)
                                .right(0.0)
                                .bottom(0.0),
                        ),
                )
            }
            (None, None, error) => {
                let state: Box<dyn Widget> = match error {
                    Some(error) => Box::new(Text::new(error.as_str()).color(Color::WHITE)),
                    None => Box::new(
                        CircularProgressIndicator::new()
                            .color(Color::WHITE)
                            .semantics_label("Opening the camera"),
                    ),
                };
                Box::new(
                    Stack::new()
                        .fit(StackFit::Expand)
                        .layer(Center::new(state))
                        .layer(Positioned::new(SafeArea::new(close)).left(8.0).top(8.0)),
                )
            }
        };
        // The system's icons are read on black, whatever the theme is.
        Box::new(AnnotatedRegion::new(
            SystemUiOverlayStyle::for_background(Color::BLACK),
            Scaffold::new().background(Color::BLACK).body(body),
        ))
    }
}
