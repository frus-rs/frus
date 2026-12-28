# Milestone 1024: the code from the SMS, on the Web (#45)

## Objective

A field with the one-time-code hint already carries `autocomplete="one-time-code"` on the Web,
which is all Safari needs. Chromium on Android offers nothing for it: it has an API instead,
WebOTP. This milestone puts it behind the API of milestones 1022 and 1023.

## How it works

- **`consent(sender)`** calls `navigator.credentials.get({ otp: { transport: ["sms"] } })`. The
  browser waits for an SMS whose last line is `@example.com #123456`, where the site is the
  page's own, asks the person, and answers. `sender` has no meaning there: the site does the
  matching.
- **A field with the hint** starts the same wait when it takes the focus, and the code enters it
  the way the browser's own typing does (`Editor::filler`), so the field's filter and limit
  apply. The wait stops when the field loses the focus, and starts again when it comes back.
- **A wait that times out starts again** while the field still wants its code, on the Web and on
  Android: the platform's five minutes are not the person's.
- **`supports(SmsWay::Consent)`** is true on a secure page whose browser has `OTPCredential`. The
  three other ways have no counterpart on the Web, and answer `Unsupported`.

It comes with both features, `sms-token` and `sms-code`: nothing of Google's is added to the page.

## Decisions

- **The code is written in the element, not told to the field.** The first version did the
  second: a `selectionchange` in the same frame reports the element, still empty, and undoes the
  code. The browser test reproduces it; it was not seen on a phone. `filler` sets the element's
  value and fires `input`, as a password manager does.
- **`SmsMessage` keeps the code the platform found.** The browser gives the code alone, not the
  message, and it may hold letters, which `code_in` refuses. `text` is then the code, and
  `code()` answers it as it is. The type is `non_exhaustive`, with `SmsMessage::new` for tests.
- **Refusals are told apart by Chromium's own words.** It rejects a wait that timed out, one with
  no SMS source and one it could not handle with the same `InvalidStateError`; only the message
  differs. `AbortError` is the person's refusal: a wait frus aborts has nobody left to answer.

## Checked in a browser

Headless Edge, the gallery's autofill page (a temporary probe), with
`navigator.credentials.get` replaced by the test, since no desktop browser receives an SMS:
`consent` asks for an SMS and answers a code with letters, `Declined` and `TimedOut`; focusing the
field starts a wait, leaving it aborts the wait, coming back starts another, and the code enters
the field. A `selectionchange` right after the code does not undo it, and a wait that times out
starts again.

## Checked on a phone

Samsung Galaxy A10s, Android 11, Chrome 159, the same page at `http://localhost`, a real SMS:
focusing the field starts the wait, Google's prompt shows the message, and after *Allow* Chrome
answers the code and the field takes it.

WebOTP matches the exact origin, and the SMS cannot name a port: a page on another port than the
default one never gets its code.

## Tests

- `sms_code/tests.rs`: a code the platform found is kept as it is; a browser's refusals are told
  apart.

## What is left for #45

Checking the iPhone's code above the keyboard on a Mac.
