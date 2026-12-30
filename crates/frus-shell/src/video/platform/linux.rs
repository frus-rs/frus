// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Linux**: GStreamer's `playbin`, opened at run time (see [`crate::gstreamer`]).
//!
//! `playbin` opens the source, picks the decoders the system has, plays the sound through the
//! desktop's sound server and keeps the clock. Its pictures come to an `appsink`, on
//! GStreamer's own thread and when each is due, and go into the clip's external texture as the
//! decoder made them (NV12 or I420): the GPU does the colours.
//!
//! One thread per clip gives the orders, because some of them wait. It sleeps until it is told
//! something, by the application or by GStreamer, and wakes four times a second to report the
//! position while the clip plays. Paused, nothing runs.

use std::ffi::{c_int, c_void};
use std::path::Path;
use std::ptr::null_mut;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use frus_widgets::{ExternalTexture, YuvColorSpace, YuvPlane};

use super::super::controller::{DataSource, DurationRange, Event, Player, Sink, VideoError};
use crate::gstreamer::{self as gst, AppSinkCallbacks, Message, Object, Picture, Ptr};

/// How often the position is reported while the clip plays.
const POSITION_EVERY: Duration = Duration::from_millis(250);

/// The pictures asked for: square pixels, in the two forms decoders give and the renderer
/// draws. Anything else is converted to one of them first.
const CAPS: &std::ffi::CStr =
    c"video/x-raw,format=(string){NV12,I420},pixel-aspect-ratio=(fraction)1/1";

enum Cmd {
    Play,
    Pause,
    Seek(Duration),
    Volume(f32),
    Looping(bool),
    Speed(f32),
    /// The source is open, or a seek has landed.
    Settled,
    /// How much of the network's buffer is filled, in hundredths.
    Buffered(i32),
    /// The sound's device, which kept the time, is gone.
    ClockLost,
    Ended,
    Failed(gst::Refusal),
    Quit,
}

pub(crate) fn open(source: &DataSource, sink: Arc<Sink>) -> Result<Box<dyn Player>, VideoError> {
    let (url, local) = match source {
        DataSource::Asset(bytes) => (file_url(&super::asset_file(bytes)?), true),
        DataSource::File(path) => {
            let path = std::fs::canonicalize(path)
                .map_err(|e| VideoError::Source(format!("{}: {e}", path.display())))?;
            (file_url(&path), true)
        }
        DataSource::Network(url) => (url.clone(), false),
    };
    let (tx, rx) = channel();
    let messages = tx.clone();
    let thread = std::thread::Builder::new()
        .name("frus-video".into())
        .spawn(move || run(&url, local, messages, &rx, &sink))
        .map_err(|e| VideoError::Source(e.to_string()))?;
    Ok(Box::new(PlayBin {
        tx,
        thread: Some(thread),
    }))
}

/// A `file://` address for the absolute `path`.
pub(crate) fn file_url(path: &Path) -> String {
    use std::fmt::Write as _;
    use std::os::unix::ffi::OsStrExt as _;
    let mut url = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            url.push(byte as char);
        } else {
            let _ = write!(url, "%{byte:02X}");
        }
    }
    url
}

struct PlayBin {
    tx: Sender<Cmd>,
    thread: Option<JoinHandle<()>>,
}

impl Player for PlayBin {
    fn play(&self) {
        let _ = self.tx.send(Cmd::Play);
    }
    fn pause(&self) {
        let _ = self.tx.send(Cmd::Pause);
    }
    fn seek_to(&self, position: Duration) {
        let _ = self.tx.send(Cmd::Seek(position));
    }
    fn set_volume(&self, volume: f32) {
        let _ = self.tx.send(Cmd::Volume(volume));
    }
    fn set_looping(&self, looping: bool) {
        let _ = self.tx.send(Cmd::Looping(looping));
    }
    fn set_playback_speed(&self, speed: f32) {
        let _ = self.tx.send(Cmd::Speed(speed));
    }
}

impl Drop for PlayBin {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// What GStreamer's threads reach: where the pictures go, and the clip's thread.
struct Shared {
    tx: Mutex<Sender<Cmd>>,
    screen: Mutex<Screen>,
}

#[derive(Default)]
struct Screen {
    texture: Option<ExternalTexture>,
    size: (u32, u32),
    /// The size the controller was told.
    told: (u32, u32),
}

impl Shared {
    fn send(&self, cmd: Cmd) {
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(cmd);
        }
    }

    fn screen(&self) -> std::sync::MutexGuard<'_, Screen> {
        self.screen.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn show(&self, picture: &Picture<'_>, data: &[u8]) {
        let mut screen = self.screen();
        screen.size = (picture.width, picture.height);
        let texture = screen
            .texture
            .get_or_insert_with(|| frus_widgets::textures().create());
        if let Err(err) = push(texture, picture, data) {
            log::debug!("video: no picture ({err})");
        }
    }
}

/// The matrix and the range a picture's colours are in: `bt709`, `bt601` and the like, or the
/// four numbers `range:matrix:transfer:primaries`.
fn color_space(colorimetry: &str) -> YuvColorSpace {
    let mut numbers = colorimetry.split(':');
    let (range, matrix) = (numbers.next(), numbers.next());
    let bt601 = matrix == Some("4") || matches!(colorimetry, "bt601" | "smpte240m");
    match (bt601, matrix.is_some() && range == Some("1")) {
        (true, false) => YuvColorSpace::Bt601Limited,
        (true, true) => YuvColorSpace::Bt601Full,
        (false, false) => YuvColorSpace::Bt709Limited,
        (false, true) => YuvColorSpace::Bt709Full,
    }
}

/// The three planes of a picture in GStreamer's own layout: rows padded to four bytes, the
/// heights to two.
fn push(texture: &ExternalTexture, picture: &Picture<'_>, data: &[u8]) -> Result<(), String> {
    let (w, h) = (picture.width as usize, picture.height as usize);
    let luma = w.next_multiple_of(4);
    let rows = h.next_multiple_of(2);
    let nv12 = picture.format == "NV12";
    let chroma = if nv12 {
        luma
    } else {
        w.div_ceil(2).next_multiple_of(4)
    };
    let plane = |from: usize, len: usize| {
        data.get(from..)
            .filter(|rest| !rest.is_empty())
            .map(|rest| &rest[..len.min(rest.len())])
            .ok_or_else(|| format!("{} bytes for {w}x{h} {}", data.len(), picture.format))
    };
    let y = YuvPlane::packed(plane(0, luma * rows)?, luma);
    let u = YuvPlane::packed(plane(luma * rows, chroma * rows / 2)?, chroma);
    let colors = color_space(picture.colorimetry);
    let pushed = if nv12 {
        texture.push_nv12(picture.width, picture.height, y, u, colors)
    } else {
        let v = plane(luma * rows + chroma * rows / 2, chroma * rows / 2)?;
        let v = YuvPlane::packed(v, chroma);
        texture.push_i420(picture.width, picture.height, y, u, v, colors)
    };
    pushed.map_err(|e| e.to_string())
}

unsafe extern "C" fn first_picture(sink: Ptr, user: *mut c_void) -> c_int {
    let shared = &*user.cast::<Shared>();
    gst::picture(sink, true, |picture, data| shared.show(picture, data));
    gst::FLOW_OK
}

unsafe extern "C" fn next_picture(sink: Ptr, user: *mut c_void) -> c_int {
    let shared = &*user.cast::<Shared>();
    gst::picture(sink, false, |picture, data| shared.show(picture, data));
    gst::FLOW_OK
}

/// GStreamer's messages, on whichever of its threads has one: turned into orders for the
/// clip's thread.
unsafe extern "C" fn on_message(_bus: Ptr, message: Ptr, user: *mut c_void) -> c_int {
    let shared = &*user.cast::<Shared>();
    if let Some(message) = Message::handed(message) {
        match message.kind() {
            gst::MESSAGE_ASYNC_DONE => shared.send(Cmd::Settled),
            gst::MESSAGE_BUFFERING => shared.send(Cmd::Buffered(message.buffered())),
            gst::MESSAGE_CLOCK_LOST => shared.send(Cmd::ClockLost),
            gst::MESSAGE_EOS => shared.send(Cmd::Ended),
            gst::MESSAGE_ERROR => shared.send(Cmd::Failed(message.refusal())),
            _ => {}
        }
    }
    gst::HANDLED
}

/// The clip's thread: the player made, its orders carried out, everything released.
fn run(url: &str, local: bool, messages: Sender<Cmd>, rx: &Receiver<Cmd>, sink: &Sink) {
    let Some(api) = gst::api() else {
        sink.send(Event::Error(gst::MISSING.into()));
        return;
    };
    let shared = Box::new(Shared {
        tx: Mutex::new(messages),
        screen: Mutex::default(),
    });
    let user = std::ptr::from_ref::<Shared>(&shared).cast_mut().cast();
    let callbacks = AppSinkCallbacks {
        eos: None,
        new_preroll: Some(first_picture),
        new_sample: Some(next_picture),
        rest: [null_mut(); 4],
    };
    // SAFETY: `shared` outlives the player's last state, set below, and its bus's handler.
    let Some(player) = (unsafe { api.player(CAPS, callbacks, user) }) else {
        sink.send(Event::Error(
            "GStreamer has no `playbin` or no `appsink`: install its base plugins \
             (gstreamer1.0-plugins-base)"
                .into(),
        ));
        return;
    };
    player.set(c"uri", url);
    let bus = player.bus();
    // SAFETY: as above.
    unsafe { bus.on_message(Some(on_message), user) };
    Clip {
        player: &player,
        shared: &shared,
        local,
        ready: false,
        playing: false,
        filling: false,
        looping: false,
        speed: 1.0,
        last_position: Instant::now(),
    }
    .run(rx, sink);
    // Waits for GStreamer's threads: no callback runs after it.
    player.set_state(gst::STATE_NULL);
    // SAFETY: takes the handler away.
    unsafe { bus.on_message(None, null_mut()) };
}

/// What the clip's thread keeps.
struct Clip<'a> {
    player: &'a Object,
    shared: &'a Shared,
    /// Read from the device: all of it is there.
    local: bool,
    ready: bool,
    /// What the application asked for.
    playing: bool,
    /// Held back until the network's buffer is full.
    filling: bool,
    looping: bool,
    speed: f64,
    last_position: Instant,
}

impl Clip<'_> {
    fn run(&mut self, rx: &Receiver<Cmd>, sink: &Sink) {
        if !self.player.set_state(gst::STATE_PAUSED) {
            // The bus says why, just before: it is in the queue. This is said if it does not.
            self.shared.send(Cmd::Failed(gst::Refusal {
                text: "the source could not be opened".into(),
                vague: true,
            }));
        }
        loop {
            let cmd = if self.running() {
                match rx.recv_timeout(POSITION_EVERY.saturating_sub(self.last_position.elapsed())) {
                    Ok(cmd) => cmd,
                    Err(RecvTimeoutError::Timeout) => {
                        self.report_position(sink);
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match rx.recv() {
                    Ok(cmd) => cmd,
                    Err(_) => return,
                }
            };
            if !self.handle(cmd, sink) {
                return;
            }
        }
    }

    fn running(&self) -> bool {
        self.playing && self.ready && !self.filling
    }

    /// Plays or holds, as what was asked and the network's buffer say.
    fn follow(&self) {
        self.player.set_state(if self.running() {
            gst::STATE_PLAYING
        } else {
            gst::STATE_PAUSED
        });
    }

    /// Carries out one order; `false` to stop.
    fn handle(&mut self, cmd: Cmd, sink: &Sink) -> bool {
        match cmd {
            Cmd::Quit => return false,
            Cmd::Play => {
                self.playing = true;
                self.last_position = Instant::now();
                self.follow();
            }
            Cmd::Pause => {
                self.playing = false;
                self.follow();
                self.report_position(sink);
            }
            Cmd::Seek(at) => {
                self.player.seek(at, self.speed);
            }
            Cmd::Volume(volume) => self.player.set(c"volume", &volume.to_string()),
            Cmd::Looping(on) => self.looping = on,
            Cmd::Speed(speed) => {
                self.speed = f64::from(speed);
                // GStreamer changes the speed by seeking to where it is.
                if let Some(at) = self.player.position() {
                    self.player.seek(at, self.speed);
                }
            }
            Cmd::Settled if !self.ready => self.opened(sink),
            Cmd::Settled => {
                self.tell_size(sink);
                self.report_position(sink);
            }
            Cmd::Buffered(percent) => {
                let filling = percent < 100;
                if filling != self.filling {
                    self.filling = filling;
                    sink.send(Event::Buffering(filling));
                    self.follow();
                }
            }
            Cmd::ClockLost => {
                // Going through the pause makes it choose another clock.
                self.player.set_state(gst::STATE_PAUSED);
                self.follow();
            }
            Cmd::Ended if self.looping => {
                self.player.seek(Duration::ZERO, self.speed);
            }
            Cmd::Ended => {
                self.playing = false;
                self.follow();
                self.report_position(sink);
                sink.send(Event::Completed);
            }
            Cmd::Failed(why) => {
                let why = if why.vague && !self.local {
                    "the address does not answer, or stopped answering"
                } else {
                    &why.text
                };
                sink.send(Event::Error(format!("GStreamer: {why}")));
                return false;
            }
        }
        true
    }

    /// The source is open and its first picture is there.
    fn opened(&mut self, sink: &Sink) {
        self.ready = true;
        let duration = self.player.duration().unwrap_or_default();
        let (size, texture) = {
            let mut screen = self.shared.screen();
            screen.told = screen.size;
            (screen.size, screen.texture.as_ref().map(|t| t.id()))
        };
        sink.send(Event::Ready {
            duration,
            width: size.0,
            height: size.1,
            texture,
        });
        if self.local && !duration.is_zero() {
            sink.send(Event::Buffered(vec![DurationRange::new(
                Duration::ZERO,
                duration,
            )]));
        }
        if self.playing {
            self.follow();
        }
    }

    fn tell_size(&self, sink: &Sink) {
        let mut screen = self.shared.screen();
        if screen.size != screen.told {
            screen.told = screen.size;
            sink.send(Event::Size {
                width: screen.size.0,
                height: screen.size.1,
            });
        }
    }

    fn report_position(&mut self, sink: &Sink) {
        self.last_position = Instant::now();
        // An adaptive stream changes its size while it plays.
        self.tell_size(sink);
        if let Some(at) = self.player.position() {
            sink.send(Event::Position(at));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_addresses_are_escaped() {
        assert_eq!(
            file_url(Path::new("/home/a b/clip #1é.mp4")),
            "file:///home/a%20b/clip%20%231%C3%A9.mp4"
        );
    }

    #[test]
    fn colours_follow_the_caps() {
        assert_eq!(color_space("bt709"), YuvColorSpace::Bt709Limited);
        assert_eq!(color_space("bt601"), YuvColorSpace::Bt601Limited);
        assert_eq!(color_space("2:4:5:1"), YuvColorSpace::Bt601Limited);
        assert_eq!(color_space("1:4:0:0"), YuvColorSpace::Bt601Full);
        assert_eq!(color_space("1:3:5:1"), YuvColorSpace::Bt709Full);
        assert_eq!(color_space(""), YuvColorSpace::Bt709Limited);
    }

    /// A picture whose rows GStreamer pads: 6 wide is 8 bytes of luma, and 3 of chroma are 4.
    #[test]
    fn padded_rows_are_read() {
        let (w, h) = (6u32, 2u32);
        let mut data = Vec::new();
        for _ in 0..h {
            data.extend_from_slice(&[10, 11, 12, 13, 14, 15, 0, 0]);
        }
        data.extend_from_slice(&[1, 2, 3, 0]);
        data.extend_from_slice(&[4, 5, 6, 0]);
        let texture = frus_widgets::textures().create();
        let picture = Picture {
            width: w,
            height: h,
            format: "I420",
            colorimetry: "bt709",
        };
        push(&texture, &picture, &data).expect("pushed");
        let frame = frus_widgets::textures().latest(texture.id()).expect("it");
        assert_eq!(
            frame.plane(0).expect("luma").data[6..12],
            [10, 11, 12, 13, 14, 15]
        );
        assert_eq!(frame.plane(1).expect("u").data, [1, 2, 3]);
        assert_eq!(frame.plane(2).expect("v").data, [4, 5, 6]);
        assert!(push(&texture, &picture, &data[..10]).is_err());
    }

    /// Reads a player's reports until `done` says so.
    fn follow(sink: &Sink, longest: Duration, mut done: impl FnMut(Event) -> bool) -> bool {
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        let deadline = Instant::now() + longest;
        while Instant::now() < deadline {
            if let std::task::Poll::Ready(events) = sink.poll_take(&mut cx) {
                for event in events {
                    if done(event) {
                        return true;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    use super::super::trial::{self, CLIP};

    /// The real player: the demo's clip opens, plays, seeks, loops, and ends. It needs
    /// GStreamer and its H.264 decoder: CI installs them and runs it with
    /// `cargo test -p frus-shell --features audio --lib -- --ignored gstreamer`.
    #[test]
    #[ignore]
    fn gstreamer_plays_a_clip_into_its_texture() {
        let sink = Sink::new();
        let player = open(&DataSource::Asset(CLIP), sink.clone()).expect("opened");
        let mut texture = None;
        let mut whole = Duration::ZERO;
        assert!(follow(
            &sink,
            Duration::from_secs(10),
            |event| match event {
                Event::Ready {
                    width,
                    height,
                    texture: t,
                    duration,
                } => {
                    assert_eq!((width, height), (320, 240));
                    assert!(duration > Duration::from_secs(3), "{duration:?}");
                    (texture, whole) = (t, duration);
                    true
                }
                Event::Error(why) => panic!("{why}"),
                _ => false,
            }
        ));
        let texture = texture.expect("a picture before it plays");
        let frame = frus_widgets::textures().latest(texture).expect("a picture");
        assert!(frame.format().is_yuv());
        let luma = frame.plane(0).expect("its luma").data.to_vec();
        let lit = luma.iter().filter(|b| **b > 40).count();
        assert!(lit > luma.len() / 4, "a picture, not black: {lit}");
        drop(frame);

        // Paused, a seek shows the picture it lands on.
        let middle = whole / 2;
        player.seek_to(middle);
        assert!(follow(&sink, Duration::from_secs(5), |event| {
            matches!(event, Event::Position(at) if at.abs_diff(middle) < Duration::from_millis(100))
        }));
        let frame = frus_widgets::textures().latest(texture).expect("a picture");
        assert_ne!(frame.plane(0).expect("its luma").data, luma, "another one");
        drop(frame);

        // Looping, the end is not one: the position comes back to the beginning.
        player.set_volume(0.0);
        player.set_looping(true);
        player.set_playback_speed(2.0);
        player.play();
        let mut last = middle;
        assert!(follow(
            &sink,
            Duration::from_secs(10),
            |event| match event {
                Event::Position(at) => {
                    let back = at + Duration::from_secs(1) < last;
                    last = at;
                    back
                }
                Event::Completed => panic!("a looping clip does not end"),
                Event::Error(why) => panic!("{why}"),
                _ => false,
            }
        ));
        player.set_looping(false);
        let began = Instant::now();
        assert!(follow(&sink, Duration::from_secs(10), |event| {
            matches!(event, Event::Completed)
        }));
        assert!(began.elapsed() < whole, "at twice the speed");
        let stats = frus_widgets::textures()
            .stats(texture)
            .expect("the texture");
        assert!(stats.pushed >= 30, "{} pictures", stats.pushed);
        drop(player);
        assert!(
            !frus_widgets::textures().contains(texture),
            "released with the player"
        );
    }

    /// A phone's video, stored lying down, stands up.
    #[test]
    #[ignore]
    fn gstreamer_turns_a_video_as_it_asks() {
        let first = |clip| {
            let sink = Sink::new();
            let _player = open(&DataSource::Asset(clip), sink.clone()).expect("opened");
            let mut size = (0, 0);
            let mut texture = None;
            assert!(follow(
                &sink,
                Duration::from_secs(10),
                |event| match event {
                    Event::Ready {
                        width,
                        height,
                        texture: t,
                        ..
                    } => {
                        (size, texture) = ((width, height), t);
                        true
                    }
                    Event::Error(why) => panic!("{why}"),
                    _ => false,
                }
            ));
            let texture = texture.expect("a picture before it plays");
            let frame = frus_widgets::textures().latest(texture).expect("a picture");
            (size, frame.plane(0).expect("its luma").data.to_vec())
        };
        let (size, upright) = first(CLIP);
        assert_eq!(size, (320, 240));
        let (size, turned) = first(trial::turned_clip());
        assert_eq!(size, (240, 320));
        let far = trial::distance(&upright, &turned, 320, 240);
        assert!(far < 3.0, "{far}");
    }

    /// Serves the demo's clip at `/clip.mp4`, by ranges, and nothing else.
    fn serve() -> String {
        use std::io::{BufRead as _, BufReader, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = format!("http://{}", listener.local_addr().expect("its address"));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
                    let request = lines.next().unwrap_or_default();
                    let mut from = None;
                    for line in lines.take_while(|line| !line.is_empty()) {
                        let line = line.to_ascii_lowercase();
                        if let Some(range) = line.strip_prefix("range: bytes=") {
                            from = range.split('-').next().and_then(|n| n.parse().ok());
                        }
                    }
                    let mut stream = &stream;
                    let _ = if !request.contains("/clip.mp4") {
                        write!(
                            stream,
                            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        )
                    } else {
                        let start = from.unwrap_or(0usize).min(CLIP.len());
                        let body = &CLIP[start..];
                        let status = if from.is_some() {
                            format!(
                                "206 Partial Content\r\nContent-Range: bytes {start}-{}/{}",
                                CLIP.len() - 1,
                                CLIP.len()
                            )
                        } else {
                            "200 OK".into()
                        };
                        write!(
                            stream,
                            "HTTP/1.1 {status}\r\nContent-Type: video/mp4\r\nAccept-Ranges: bytes\r\n\
                             Content-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        )
                        .and_then(|()| stream.write_all(body))
                    };
                });
            }
        });
        address
    }

    #[test]
    #[ignore]
    fn gstreamer_plays_an_address() {
        let address = serve();
        let sink = Sink::new();
        let source = DataSource::Network(format!("{address}/clip.mp4"));
        let player = open(&source, sink.clone()).expect("opened");
        player.set_volume(0.0);
        player.set_playback_speed(2.0);
        player.play();
        let (mut ready, mut moved) = (false, false);
        assert!(follow(&sink, Duration::from_secs(20), |event| {
            match event {
                Event::Ready { width, height, .. } => ready = (width, height) == (320, 240),
                Event::Position(at) => moved |= at > Duration::from_millis(500),
                Event::Error(why) => panic!("{why}"),
                Event::Completed => return true,
                _ => {}
            }
            false
        }));
        assert!(ready && moved);
        drop(player);

        let sink = Sink::new();
        let source = DataSource::Network(format!("{address}/none.mp4"));
        let _player = open(&source, sink.clone()).expect("a thread");
        assert!(follow(
            &sink,
            Duration::from_secs(20),
            |event| match event {
                Event::Error(why) => {
                    println!("{why}");
                    assert!(why.contains("Not Found"), "{why}");
                    true
                }
                _ => false,
            }
        ));
    }

    #[test]
    #[ignore]
    fn gstreamer_says_what_it_cannot_open() {
        let path = std::env::temp_dir().join("frus-not-a-clip.mp4");
        std::fs::write(&path, b"not a clip at all").expect("written");
        for source in [
            DataSource::File(path.clone()),
            DataSource::Network("http://127.0.0.1:9/none.mp4".into()),
        ] {
            let sink = Sink::new();
            let player = open(&source, sink.clone()).expect("a thread");
            let mut said = String::new();
            assert!(follow(
                &sink,
                Duration::from_secs(20),
                |event| match event {
                    Event::Error(why) => {
                        said = why;
                        true
                    }
                    Event::Ready { .. } => panic!("{source:?} is no clip"),
                    _ => false,
                }
            ));
            println!("{said}");
            assert!(said.starts_with("GStreamer: ") && said.len() > 15, "{said}");
            if matches!(source, DataSource::Network(_)) {
                assert!(said.contains("does not answer"), "{said}");
            }
            drop(player);
        }
        let _ = std::fs::remove_file(path);
        let missing = open(&DataSource::File("/no/such/clip.mp4".into()), Sink::new());
        assert!(matches!(missing, Err(VideoError::Source(why)) if why.contains("/no/such")));
    }
}
