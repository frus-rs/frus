//! Tests for `http::common::dioapi` — the Dio client's configuration, without a network.

use http::common::dioapi::client;

#[test]
fn the_client_joins_the_base_url_and_carries_its_headers() {
    let request_options = client().get("posts").request_options();
    assert_eq!(
        request_options.uri(),
        "https://jsonplaceholder.typicode.com/posts"
    );
    // The BaseOptions header is on every request.
    assert_eq!(
        request_options.headers.value("accept"),
        Some("application/json")
    );
}

#[test]
fn a_query_parameter_is_appended() {
    let request_options = client().get("posts").query("userId", 1).request_options();
    assert_eq!(
        request_options.uri(),
        "https://jsonplaceholder.typicode.com/posts?userId=1"
    );
}

#[test]
fn the_client_has_the_interceptors_it_was_given() {
    // The implied-content-type default, the header stamp, and the log interceptor.
    assert_eq!(client().interceptors.len(), 3);
}
