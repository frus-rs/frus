// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

use super::*;

#[test]
fn the_size_keeps_its_proportions_in_even_numbers() {
    let to = |how: VideoReduction, width, height| how.size(width, height);
    let small = VideoReduction::new().max_side(1280);
    assert_eq!(to(small.clone(), 1920, 1080), (1280, 720));
    assert_eq!(to(small.clone(), 1080, 1920), (720, 1280));
    assert_eq!(to(small.clone(), 640, 360), (640, 360), "not enlarged");
    assert_eq!(to(VideoReduction::new(), 1921, 1081), (1920, 1080));
    assert_eq!(
        to(VideoReduction::new().max_height(480), 1920, 1080),
        (854, 480)
    );
    for side in 2..400 {
        let (width, height) = to(VideoReduction::new().max_side(side), 1917, 1079);
        assert!(width % 2 == 0 && height % 2 == 0 && height >= 2);
        assert!(width <= side.max(2), "{width} for {side}");
    }
}

#[test]
fn the_rate_follows_the_size_and_never_passes_what_the_video_has() {
    let how = VideoReduction::new();
    assert_eq!(how.rate((1280, 720), None), 2_488_320);
    assert_eq!(how.rate((1280, 720), Some(900_000)), 900_000);
    assert_eq!(how.rate((1280, 720), Some(0)), 2_488_320, "not known");
    assert_eq!(how.bit_rate(1_000_000).rate((1280, 720), None), 1_000_000);
}

#[cfg(any(target_os = "android", target_os = "linux", windows))]
#[test]
fn a_film_given_up_as_it_ends_is_not_kept() {
    use std::future::Future;
    use std::sync::mpsc;
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let (go, gone) = mpsc::channel();
    let (say, said) = mpsc::channel();
    let (begin, begun) = mpsc::channel();
    let mut work = Box::pin(watch::follow(
        |_| (),
        move |watch| {
            begin.send(()).expect("somebody to tell");
            gone.recv().expect("the word to end");
            say.send(watch.finish()).expect("somebody to tell");
        },
    ));
    assert!(work.as_mut().poll(&mut cx).is_pending());
    // Left before it has begun, it never would.
    begun.recv().expect("the work");
    drop(work);
    go.send(()).expect("the work");
    assert!(!said.recv().expect("an answer"));
    assert!(pollster::block_on(watch::follow(
        |_| (),
        |watch| watch.finish()
    )));
}

/// The demo's clip, by the system's decoder and encoder. Linux needs GStreamer: CI installs it,
/// and runs these by their name with the player's trials.
#[cfg(all(feature = "images", any(target_os = "linux", windows)))]
mod work {
    use std::future::Future;

    use super::*;
    use crate::video::platform::trial::{self, CLIP};
    use crate::VideoStill;

    /// A folder of its own, removed after.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("frus-reduction-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).expect("a folder");
            Self(folder)
        }

        fn holds(&self) -> usize {
            std::fs::read_dir(&self.0).expect("the folder").count()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The picture at a second and a half, one byte a pixel.
    fn gray(of: &DataSource) -> Vec<u8> {
        let still = VideoStill::new()
            .at(Duration::from_millis(1500))
            .max_side(160)
            .quality(95);
        let still = pollster::block_on(still.of(of)).expect("a picture");
        let picture = frus_image::decode(&still.bytes).expect("a JPEG");
        let pixels = picture.rgba().as_chunks::<4>().0.iter();
        pixels
            .map(|&[r, g, b, _]| ((u32::from(r) + u32::from(g) + u32::from(b)) / 3) as u8)
            .collect()
    }

    /// The clip, saying as a phone's does where it was filmed.
    fn placed(clip: &[u8]) -> Vec<u8> {
        let mut place = Vec::new();
        for (name, inside) in [
            (*b"\xa9xyz", &b"\0\x12\x15\xc7+48.8584+002.2945/"[..]),
            (*b"udta", &[]),
        ] {
            let held = [inside, &place[..]].concat();
            place = (held.len() as u32 + 8).to_be_bytes().to_vec();
            place.extend(name);
            place.extend(held);
        }
        // Whole boxes, one after the other. The table is written again at the end, with the
        // place in it, and the first one made a hole: the pictures it points at do not move.
        let mut at = 0;
        while &clip[at + 4..at + 8] != b"moov" {
            at += u32::from_be_bytes(clip[at..at + 4].try_into().expect("a size")) as usize;
        }
        let size = u32::from_be_bytes(clip[at..at + 4].try_into().expect("a size"));
        let mut made = clip.to_vec();
        made[at + 4..at + 8].copy_from_slice(b"free");
        made.extend((size + place.len() as u32).to_be_bytes());
        made.extend(&clip[at + 4..at + size as usize]);
        made.extend(&place);
        made
    }

    #[test]
    #[cfg_attr(target_os = "linux", ignore)]
    fn gstreamer_or_windows_makes_a_film_smaller() {
        let folder = Folder::new("smaller");
        let how = VideoReduction::new().max_side(160).bit_rate(60_000);
        let from = DataSource::Asset(CLIP);
        let to = folder.0.join("in/small.mp4");
        let mut said = Vec::new();
        let small = how.clone().path(&to);
        let small = pollster::block_on(small.of_with(&from, |done| said.push(done)));
        let small = small.expect("a smaller one");
        assert_eq!((small.width(), small.height()), (160, 120));
        assert_eq!(small.path(), Some(&*to));
        assert!(said.is_sorted() && said.iter().all(|done| (0.0..=1.0).contains(done)));
        let lasts = small.duration().as_secs_f64();
        assert!((3.8..4.3).contains(&lasts), "{lasts}");
        let bytes = pollster::block_on(small.bytes()).expect("its bytes");
        assert_eq!(bytes.len() as u64, small.size_in_bytes());
        assert!(bytes.len() < CLIP.len(), "{}", bytes.len());
        let upright = gray(small.data_source());
        let far: f64 = upright
            .iter()
            .zip(gray(&from))
            .map(|(a, b)| f64::from(a.abs_diff(b)))
            .sum();
        let far = far / upright.len() as f64;
        assert!(far < 12.0, "{far}");

        // Held a quarter clockwise, and read from memory: written standing.
        let turned = pollster::block_on(how.path(&to).of_bytes(trial::turned_clip(), |_| ()));
        let turned = turned.expect("turned");
        assert_eq!((turned.width(), turned.height()), (120, 160));
        let far = trial::distance(&upright, &gray(turned.data_source()), 160, 120);
        assert!(far < 12.0, "{far}");
        assert_eq!(std::fs::read_dir(folder.0.join("in")).unwrap().count(), 1);
    }

    #[test]
    #[cfg_attr(target_os = "linux", ignore)]
    fn gstreamer_or_windows_forgets_where_a_film_was_made() {
        let folder = Folder::new("place");
        let film = placed(CLIP);
        let says = |film: &[u8]| film.windows(8).any(|w| w == b"+48.8584");
        assert!(says(&film));
        let how = VideoReduction::new().path(folder.0.join("small.mp4"));
        let small = pollster::block_on(how.of_bytes(film, |_| ())).expect("a smaller one");
        let bytes = pollster::block_on(small.bytes()).expect("its bytes");
        assert!(!says(&bytes));
        assert!(!bytes.windows(4).any(|w| w == b"\xa9xyz"));
    }

    #[test]
    #[cfg_attr(target_os = "linux", ignore)]
    fn gstreamer_or_windows_leaves_nothing_of_a_film_given_up() {
        let folder = Folder::new("left");
        let from = DataSource::Asset(CLIP);
        let small = folder.0.join("small.mp4");
        let how = VideoReduction::new().path(&small);
        let mut work = Box::pin(how.of(&from));
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(work.as_mut().poll(&mut cx).is_pending());
        let begun = std::time::Instant::now();
        while folder.holds() == 0 {
            assert!(begun.elapsed() < Duration::from_secs(30), "never begun");
            std::thread::sleep(Duration::from_millis(1));
        }
        // A machine busy enough may have made it whole before this thread ran again.
        let whole = small.exists();
        drop(work);
        if whole {
            return;
        }
        while folder.holds() > 0 {
            assert!(begun.elapsed() < Duration::from_secs(60), "still there");
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(folder.holds(), 0, "written after all");
    }

    #[test]
    #[cfg_attr(target_os = "linux", ignore)]
    fn gstreamer_or_windows_says_why_there_is_no_smaller_film() {
        let folder = Folder::new("why");
        let how = VideoReduction::new().path(folder.0.join("small.mp4"));
        let nowhere = DataSource::File("no/such/clip.mp4".into());
        let why = pollster::block_on(how.of(&nowhere)).unwrap_err();
        assert!(why.to_string().contains("no such file"), "{why}");
        for broken in [&b"words, not a video"[..], &CLIP[..64]] {
            let made = pollster::block_on(how.of_bytes(broken, |_| ()));
            assert!(
                matches!(made, Err(VideoReductionError::Source(_))),
                "{made:?}"
            );
        }
        assert_eq!(folder.holds(), 0);
    }
}
