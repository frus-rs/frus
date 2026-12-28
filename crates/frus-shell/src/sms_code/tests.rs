// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

use super::*;

fn code(text: &str) -> Option<String> {
    code_in(text)
}

#[test]
fn a_code_standing_alone_is_found() {
    assert_eq!(code("Your frus code is 805142").as_deref(), Some("805142"));
    assert_eq!(code("1234 is your code").as_deref(), Some("1234"));
    assert_eq!(code("Code: 12345678.").as_deref(), Some("12345678"));
    assert_eq!(
        code("<#> 482910 is your code\nFA+9qCX9VSu").as_deref(),
        Some("482910")
    );
    assert_eq!(code("Votre code : 004211").as_deref(), Some("004211"));
}

#[test]
fn a_prefixed_code_is_found_without_its_prefix() {
    assert_eq!(
        code("G-123456 is your Google verification code").as_deref(),
        Some("123456")
    );
}

#[test]
fn grouped_digits_make_one_code() {
    assert_eq!(
        code("Your WhatsApp code: 123-456").as_deref(),
        Some("123456")
    );
    assert_eq!(
        code("Enter 1234 5678 to sign in").as_deref(),
        Some("12345678")
    );
}

#[test]
fn digits_of_something_longer_are_no_code() {
    // Too short, too long, a phone number, an amount, a date, a time, a word.
    assert_eq!(code("Order 12 shipped"), None);
    assert_eq!(code("Reference 1234567890123"), None);
    assert_eq!(code("Call +33612345678"), None);
    assert_eq!(code("You paid $1234.50"), None);
    assert_eq!(code("You paid 1234,50 EUR"), None);
    assert_eq!(code("Due 2026-12-28"), None);
    assert_eq!(code("At 12:3456"), None);
    assert_eq!(code("Ticket AB12345"), None);
    assert_eq!(code("Ticket 12345AB"), None);
    assert_eq!(code(""), None);
}

#[test]
fn the_first_code_wins_over_later_numbers() {
    assert_eq!(
        code("Code 4821. Valid 10 minutes, call 0800123456").as_deref(),
        Some("4821")
    );
}

#[test]
fn a_message_s_code_is_its_text_s() {
    let message = SmsMessage::new("Your code is 7788");
    assert_eq!(message.code().as_deref(), Some("7788"));
}

// The requests share global state: one test drives them all, in order.
#[test]
fn requests_are_answered_once_and_replaced_by_newer_ones() {
    use std::future::Future;
    use std::pin::pin;
    use std::task::Context;

    let mut cx = Context::from_waker(Waker::noop());

    // An explicit request gets its answer.
    let started = std::cell::Cell::new(0);
    let mut first = pin!(wait(|request| {
        started.set(request);
        Ok(())
    }));
    assert!(first.as_mut().poll(&mut cx).is_pending());
    assert!(busy());
    answered(started.get(), Ok(SmsMessage::new("code 1234")));
    match first.as_mut().poll(&mut cx) {
        Poll::Ready(Ok(message)) => assert_eq!(message.code().as_deref(), Some("1234")),
        other => panic!("{other:?}"),
    }
    assert!(!busy());
    // A late second answer for it is dropped.
    answered(started.get(), Err(SmsCodeError::TimedOut));

    // A newer request replaces the one waiting.
    let older_request = std::cell::Cell::new(0);
    let mut older = pin!(wait(|request| {
        older_request.set(request);
        Ok(())
    }));
    assert!(older.as_mut().poll(&mut cx).is_pending());
    let newer_request = std::cell::Cell::new(0);
    let mut newer = pin!(wait(|request| {
        newer_request.set(request);
        Ok(())
    }));
    assert!(newer.as_mut().poll(&mut cx).is_pending());
    assert_ne!(older_request.get(), newer_request.get());
    assert_eq!(
        older.as_mut().poll(&mut cx),
        Poll::Ready(Err(SmsCodeError::Replaced))
    );
    answered(newer_request.get(), Err(SmsCodeError::Declined));
    assert_eq!(
        newer.as_mut().poll(&mut cx),
        Poll::Ready(Err(SmsCodeError::Declined))
    );

    // A request the platform refused to start answers at once, and waits for nothing.
    let mut refused = pin!(wait(|_| Err(SmsCodeError::Unavailable(
        "no services".into()
    ))));
    assert_eq!(
        refused.as_mut().poll(&mut cx),
        Poll::Ready(Err(SmsCodeError::Unavailable("no services".into())))
    );
    assert!(!busy());

    // A dropped request stops waiting.
    {
        let mut dropped = pin!(wait(|_| Ok(())));
        assert!(dropped.as_mut().poll(&mut cx).is_pending());
        assert!(busy());
    }
    assert!(!busy());

    // A token waits from the moment it is made, before anyone polls it.
    let token_request = std::cell::Cell::new(0);
    let (made, text) = begin(|request| {
        token_request.set(request);
        Ok("a token")
    })
    .unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(text, "a token");
    assert!(busy());
    let mut answer = pin!(made.answer());
    answered(token_request.get(), Ok(SmsMessage::new("Code 5566")));
    match answer.as_mut().poll(&mut cx) {
        Poll::Ready(Ok(message)) => assert_eq!(message.code().as_deref(), Some("5566")),
        other => panic!("{other:?}"),
    }
    // Dropped unanswered, it stops; and one that did not start leaves nothing waiting.
    let unanswered = begin(|_| Ok(()));
    assert!(busy());
    drop(unanswered);
    assert!(!busy());
    assert!(begin(|_| Err::<(), _>(SmsCodeError::Unsupported)).is_err());
    assert!(!busy());

    // A field's request: its code goes to the field, which tests cannot see; it is gone after.
    let field = register(Waiter::Field(7));
    assert!(busy());
    answered(field, Ok(SmsMessage::new("Your code 4455")));
    assert!(!busy());
}

#[test]
fn automatic_filling_is_on_until_turned_off() {
    assert!(automatic());
    set_automatic(false);
    assert!(!automatic());
    set_automatic(true);
    assert!(automatic());
}

#[test]
fn prefixes_are_joined_as_the_platform_splits_them() {
    assert_eq!(joined_prefixes(&[]), Ok(None));
    assert_eq!(
        joined_prefixes(&["<#>", "[frus]"]),
        Ok(Some("<#>,[frus]".into()))
    );
    assert!(joined_prefixes(&["a,b"]).is_err());
    assert!(joined_prefixes(&["frus", ""]).is_err());
}

#[test]
fn a_code_the_platform_found_is_kept_as_it_is() {
    assert_eq!(
        SmsMessage::holding("ab12cd".into()).code().as_deref(),
        Some("ab12cd")
    );
    assert_eq!(SmsMessage::new("ab12cd").code(), None);
}

#[test]
fn a_browser_s_refusals_are_told_apart() {
    let error = |name: &str, message: &str| web_error(name, message.into());
    assert_eq!(
        error("AbortError", "OTP retrieval was cancelled."),
        SmsCodeError::Declined
    );
    assert_eq!(
        error("InvalidStateError", "OTP retrieval timed out."),
        SmsCodeError::TimedOut
    );
    assert_eq!(
        error("InvalidStateError", "OTP backend unavailable."),
        SmsCodeError::Unavailable("OTP backend unavailable.".into())
    );
    assert_eq!(
        error("NotAllowedError", "not enabled in this document"),
        SmsCodeError::Unavailable("not enabled in this document".into())
    );
    assert_eq!(
        error("TypeError", "no"),
        SmsCodeError::Failed("TypeError: no".into())
    );
}
