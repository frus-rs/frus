//! Decoding the server's JSON the way `.json::<T>()` does, without a network.

use dio::models::echo::EchoResponse;
use dio::models::upload::UploadResponse;

#[test]
fn an_echo_response_decodes() {
    let json = r#"{
        "args": {"q": "hi"},
        "headers": {"Authorization": "Bearer t", "Host": "httpbin.org"},
        "url": "https://httpbin.org/get?q=hi",
        "origin": "203.0.113.1"
    }"#;
    let echo: EchoResponse = serde_json::from_str(json).unwrap();
    assert_eq!(echo.args.get("q").map(String::as_str), Some("hi"));
    assert_eq!(echo.authorization(), Some("Bearer t"));
    assert_eq!(echo.origin, "203.0.113.1");
}

#[test]
fn fields_the_model_does_not_name_are_ignored() {
    // `/delay/{n}` answers with `data`, `files`, `form` and `json` too; the model drops them.
    let json =
        r#"{"args": {}, "headers": {}, "url": "u", "origin": "o", "data": "", "json": null}"#;
    let echo: EchoResponse = serde_json::from_str(json).unwrap();
    assert!(echo.args.is_empty());
    assert_eq!(echo.authorization(), None);
}

#[test]
fn an_upload_response_decodes() {
    let json = r#"{
        "form": {"note": "a note"},
        "files": {"file": "a note\n"},
        "headers": {"Content-Type": "multipart/form-data"},
        "url": "https://httpbin.org/post"
    }"#;
    let response: UploadResponse = serde_json::from_str(json).unwrap();
    assert_eq!(
        response.form.get("note").map(String::as_str),
        Some("a note")
    );
    assert_eq!(
        response.files.get("file").map(String::as_str),
        Some("a note\n")
    );
    assert_eq!(response.url, "https://httpbin.org/post");
}
