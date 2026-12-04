// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::*;

fn parse(header: &str, uri: &str) -> Cookie {
    Cookie::from_set_cookie(header, uri).expect("a valid Set-Cookie")
}

#[test]
fn a_plain_cookie_defaults_its_domain_and_path() {
    let c = parse("session=abc", "https://api.example.com/v1/login");
    assert_eq!(c.name, "session");
    assert_eq!(c.value, "abc");
    assert_eq!(c.domain, "api.example.com");
    assert_eq!(c.path, "/v1"); // the request path's directory
    assert!(c.host_only);
    assert!(!c.secure);
    assert_eq!(c.expires, None); // a session cookie
}

#[test]
fn attributes_are_parsed() {
    let c = parse(
        "id=7; Domain=example.com; Path=/; Secure; HttpOnly; Max-Age=3600; SameSite=Lax",
        "https://api.example.com/x",
    );
    assert_eq!(c.domain, "example.com");
    assert!(!c.host_only);
    assert_eq!(c.path, "/");
    assert!(c.secure && c.http_only);
    assert_eq!(c.same_site, Some(SameSite::Lax));
    assert!(c.expires.is_some() && !c.is_expired(SystemTime::now()));
}

#[test]
fn a_domain_the_host_may_not_set_is_rejected() {
    // Another registrable domain.
    assert!(Cookie::from_set_cookie("a=1; Domain=evil.com", "https://example.com/").is_none());
    // A bare public suffix.
    assert!(Cookie::from_set_cookie("a=1; Domain=com", "https://example.com/").is_none());
    // A parent domain the host is a subdomain of is allowed.
    assert!(
        Cookie::from_set_cookie("a=1; Domain=example.com", "https://api.example.com/").is_some()
    );
}

#[test]
fn a_two_label_public_suffix_may_not_be_claimed() {
    // A page on shop.co.uk must not set a cookie for the whole `co.uk` registry (it would
    // otherwise be sent to an unrelated bank.co.uk).
    assert!(Cookie::from_set_cookie("a=1; Domain=co.uk", "https://shop.co.uk/").is_none());
    assert!(Cookie::from_set_cookie("a=1; Domain=com.au", "https://shop.com.au/").is_none());
    // But the registrable domain under it is fine.
    assert!(Cookie::from_set_cookie("a=1; Domain=shop.co.uk", "https://x.shop.co.uk/").is_some());
    // And a host that *is* a listed suffix may still set its own host cookie (no Domain).
    assert!(Cookie::from_set_cookie("a=1", "https://co.uk/").is_some());
}

#[test]
fn domain_match_covers_subdomains_only_when_not_host_only() {
    assert!(domain_match("api.example.com", "example.com", false));
    assert!(domain_match("example.com", "example.com", true));
    assert!(!domain_match("api.example.com", "example.com", true));
    assert!(!domain_match("notexample.com", "example.com", false));
    assert!(!domain_match("example.com.evil.com", "example.com", false));
}

#[test]
fn path_match_is_a_prefix_on_a_boundary() {
    assert!(path_match("/a/b", "/a"));
    assert!(path_match("/a", "/a"));
    assert!(path_match("/a/", "/a/"));
    assert!(!path_match("/ab", "/a"));
    assert!(!path_match("/b", "/a"));
}

#[test]
fn set_stored_and_sent_to_the_same_host() {
    let jar = DefaultCookieJar::new();
    jar.save_from_response(
        "https://api.example.com/login",
        &[parse("session=1; Path=/", "https://api.example.com/login")],
    );
    let sent = jar.load_for_request("https://api.example.com/home");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].header_value(), "session=1");
}

#[test]
fn a_cookie_is_not_leaked_to_another_domain() {
    let jar = DefaultCookieJar::new();
    jar.save_from_response(
        "https://api.example.com/",
        &[parse("session=1", "https://api.example.com/")],
    );
    assert!(jar.load_for_request("https://other.com/").is_empty());
    // A host-only cookie is not sent to a subdomain either.
    assert!(jar
        .load_for_request("https://sub.api.example.com/")
        .is_empty());
}

#[test]
fn a_secure_cookie_is_not_sent_over_http() {
    let jar = DefaultCookieJar::new();
    jar.save_from_response(
        "https://api.example.com/",
        &[parse("t=1; Secure", "https://api.example.com/")],
    );
    assert!(jar.load_for_request("http://api.example.com/").is_empty());
    assert_eq!(jar.load_for_request("https://api.example.com/").len(), 1);
}

#[test]
fn path_scoping_is_honoured() {
    let jar = DefaultCookieJar::new();
    jar.save_from_response(
        "https://a.com/admin/x",
        &[parse("adm=1; Path=/admin", "https://a.com/admin/x")],
    );
    assert_eq!(jar.load_for_request("https://a.com/admin/panel").len(), 1);
    assert!(jar.load_for_request("https://a.com/public").is_empty());
}

#[test]
fn an_expired_cookie_is_dropped() {
    let jar = DefaultCookieJar::new();
    jar.save_from_response(
        "https://a.com/",
        &[parse("gone=1; Max-Age=0", "https://a.com/")],
    );
    assert!(jar.load_for_request("https://a.com/").is_empty());
    // Setting then expiring removes it.
    jar.save_from_response("https://a.com/", &[parse("k=1", "https://a.com/")]);
    assert_eq!(jar.load_for_request("https://a.com/").len(), 1);
    jar.save_from_response(
        "https://a.com/",
        &[parse("k=2; Max-Age=-1", "https://a.com/")],
    );
    assert!(jar.load_for_request("https://a.com/").is_empty());
}

#[test]
fn a_new_value_replaces_the_same_cookie() {
    let jar = DefaultCookieJar::new();
    jar.save_from_response("https://a.com/", &[parse("k=1", "https://a.com/")]);
    jar.save_from_response("https://a.com/", &[parse("k=2", "https://a.com/")]);
    let sent = jar.load_for_request("https://a.com/");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].value, "2");
}

#[test]
fn longer_paths_come_first_on_the_header() {
    let jar = DefaultCookieJar::new();
    jar.save_from_response(
        "https://a.com/a/b",
        &[
            parse("deep=1; Path=/a/b", "https://a.com/a/b"),
            parse("shallow=1; Path=/", "https://a.com/a/b"),
        ],
    );
    let sent = jar.load_for_request("https://a.com/a/b/c");
    assert_eq!(sent[0].name, "deep");
    assert_eq!(sent[1].name, "shallow");
}

#[test]
fn delete_removes_a_hosts_cookies() {
    let jar = DefaultCookieJar::new();
    jar.save_from_response("https://a.com/", &[parse("k=1", "https://a.com/")]);
    jar.save_from_response("https://b.com/", &[parse("k=1", "https://b.com/")]);
    jar.delete("https://a.com/", false);
    assert!(jar.load_for_request("https://a.com/").is_empty());
    assert_eq!(jar.load_for_request("https://b.com/").len(), 1);
    jar.delete_all();
    assert!(jar.load_for_request("https://b.com/").is_empty());
}

#[test]
fn http_dates_parse() {
    // RFC 1123.
    let t = parse_http_date("Wed, 09 Jun 2021 10:18:14 GMT").unwrap();
    assert_eq!(
        t.duration_since(UNIX_EPOCH).unwrap().as_secs(),
        1_623_233_894
    );
    // asctime.
    let t2 = parse_http_date("Sun Nov  6 08:49:37 1994").unwrap();
    assert_eq!(
        t2.duration_since(UNIX_EPOCH).unwrap().as_secs(),
        784_111_777
    );
    // RFC 850 two-digit year.
    assert!(parse_http_date("Sunday, 06-Nov-94 08:49:37 GMT").is_some());
    assert!(parse_http_date("not a date").is_none());
}

#[test]
fn expires_sets_the_expiry() {
    // A past Expires is already gone.
    let c = parse(
        "old=1; Expires=Wed, 09 Jun 2021 10:18:14 GMT",
        "https://a.com/",
    );
    assert!(c.is_expired(SystemTime::now()));
    // A far-future one is live.
    let c = parse(
        "live=1; Expires=Wed, 09 Jun 2099 10:18:14 GMT",
        "https://a.com/",
    );
    assert!(!c.is_expired(SystemTime::now()));
}

#[cfg(not(web))]
#[test]
fn the_persistent_jar_round_trips_through_a_file() {
    let dir = std::env::temp_dir().join(format!("frus-cookie-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    {
        let jar = PersistCookieJar::at(&dir);
        jar.save_from_response(
            "https://a.com/",
            &[
                parse("persist=yes; Max-Age=86400", "https://a.com/"),
                parse("session=only", "https://a.com/"), // not written (no expiry)
            ],
        );
    }
    // A fresh jar over the same folder sees the persistent cookie, not the session one.
    let jar = PersistCookieJar::at(&dir);
    let sent = jar.load_for_request("https://a.com/");
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].name, "persist");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(not(web))]
#[test]
fn a_cookie_keeps_its_creation_time_across_the_file() {
    // The creation time orders cookies of equal path length in the request a server is sent
    // (RFC 6265 §5.4), so a reload that reset it to `now` would reorder them. Round-trip a
    // cookie stored at a known past time and check the time survives, not just the cookie.
    let created = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let cookie = parse("ordered=1; Max-Age=86400", "https://a.com/");
    let store = Store {
        cookies: vec![Stored { cookie, created }],
    };
    let back = decode_file(&encode_file(&store));
    assert_eq!(back.len(), 1);
    assert_eq!(
        back[0].1, created,
        "the creation time must survive the file, not reset to now"
    );
}

#[cfg(not(web))]
#[test]
fn a_value_with_a_tab_survives_the_file() {
    let s = "a\tb%c\nd";
    assert_eq!(unesc(&esc(s)), s);
}

#[test]
fn the_manager_captures_redirect_set_cookies() {
    use crate::dio::RedirectRecord;

    let jar = Arc::new(DefaultCookieJar::new());
    let manager = cookie_manager(jar.clone());
    // A response from b.com, reached by a redirect from a.com that set a cookie.
    let options = RequestOptions::new("/").base_url("https://a.com");
    let mut response = Response::new(options);
    response.status_code = Some(200);
    response.headers.add("set-cookie", "final=1");
    let mut hop = RedirectRecord::new(302, "GET", "https://b.com/");
    hop.set_cookies = vec!["hop=1".to_string()];
    response.redirects = vec![hop];
    manager.store(&response);

    // The hop cookie belongs to a.com (where that hop was requested).
    assert_eq!(jar.load_for_request("https://a.com/").len(), 1);
    assert_eq!(jar.load_for_request("https://a.com/")[0].name, "hop");
    // The final cookie belongs to b.com (the real address).
    assert_eq!(jar.load_for_request("https://b.com/")[0].name, "final");
}

#[test]
fn an_existing_cookie_header_is_kept() {
    use crate::dio::{Interceptor, RequestInterceptorHandler, RequestOutcome};

    let jar = Arc::new(DefaultCookieJar::new());
    jar.save_from_response("https://a.com/", &[parse("jar=1", "https://a.com/")]);
    let manager = cookie_manager(jar);
    let options = RequestOptions::new("/")
        .base_url("https://a.com")
        .header("Cookie", "mine=1");
    let (handler, mut outcome) = RequestInterceptorHandler::new();
    // The handler is called synchronously, so the returned (already-ready) future is dropped.
    drop(manager.on_request(options, handler));
    match outcome.now() {
        Some(Some(RequestOutcome::Next(options))) => {
            assert_eq!(options.headers.value("cookie"), Some("mine=1; jar=1"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn default_path_rules() {
    assert_eq!(default_path("/a/b/c"), "/a/b");
    assert_eq!(default_path("/a"), "/");
    assert_eq!(default_path("/"), "/");
    assert_eq!(default_path("relative"), "/");
}

#[test]
fn a_max_age_wins_over_expires() {
    let c = parse(
        "k=1; Expires=Wed, 09 Jun 2021 10:18:14 GMT; Max-Age=3600",
        "https://a.com/",
    );
    // Max-Age=3600 keeps it alive despite the past Expires.
    assert!(!c.is_expired(SystemTime::now()));
    assert!(c.expires.unwrap() > SystemTime::now() + Duration::from_secs(3000));
}
