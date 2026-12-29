//! The small parts of the services that need nothing around them.

use messenger::features::conversation::widgets::attachment::place;
use messenger::models::message::length;
use messenger::services::api::server_address;
use messenger::services::media::extension;

#[test]
fn an_address_is_completed() {
    let known = |typed: &str| server_address(typed).unwrap();
    assert_eq!(known(" 192.168.1.20 "), "http://192.168.1.20:7878");
    assert_eq!(known("192.168.1.20:9000/"), "http://192.168.1.20:9000");
    assert_eq!(
        known("https://chat.example.com"),
        "https://chat.example.com"
    );
    for typed in ["", "  ", "two words", "ftp://host", "host/path"] {
        assert_eq!(server_address(typed), None, "{typed}");
    }
}

#[test]
fn a_photo_takes_a_place_of_its_own_proportions() {
    assert_eq!(place(1200, 600), (240.0, 120.0));
    assert_eq!(place(600, 1200), (150.0, 300.0));
    // A strip is still wide enough to press.
    assert_eq!(place(10, 4000), (90.0, 300.0));
    let (width, height) = place(0, 0);
    assert!(width.is_finite() && height.is_finite());
}

#[test]
fn lengths_and_extensions() {
    assert_eq!((length(5), length(75)), ("0:05".into(), "1:15".into()));
    assert_eq!(extension("video/webm;codecs=vp8"), "webm");
    assert_eq!(extension("application/x-odd"), "bin");
}
