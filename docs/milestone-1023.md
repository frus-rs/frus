# Milestone 1023: the code from the SMS, without Google (#45)

## Objective

Milestone 1022 gets the SMS that holds a one-time code from Google Play services. Many Android
phones have none, and some applications don't want Google's libraries in their package. Android
has had its own way since version 8: an application asks the system for a token, and the next
SMS that holds the token goes to it, with no permission and no prompt.

## The API

```rust
let waiting = frus::sms_code::token()?;             // a token made for this request
ask_server_to_text(waiting.token()).await;
let code = waiting.message().await?.code();

let waiting = frus::sms_code::app_token(&["<#>"])?; // the application's hash is the token
frus::sms_code::supports(SmsWay::Token);            // which ways work on this device
```

- **`token()`** (Android 8): the system makes a random token for one request. The server puts it
  anywhere in the SMS. The wait has no limit of its own: it lasts until it is dropped.
- **`app_token(prefixes)`** (Android 10): the token is the application's hash, the same eleven
  characters as `app_hash()` and `frus sms-hash`, and the SMS starts with one of the prefixes.
  The system keeps the request for five minutes, but says so only when another SMS arrives, so
  the bridge ends the wait itself.
- **`retrieve()`** now falls back to the second where Google Play services are missing. Google's
  API and the system make the hash the same way, so one SMS serves both kinds of phone.
- **A field with the one-time-code hint** does the same: consent with Google Play services, the
  hash without them.
- **`supports(way)`** answers for each way; `is_supported()` is true when any of them works.

The system keeps one request per application, and frus one in all: a newer request answers the
older one `Replaced`, and stops the source it waited on.

## Two features

`sms-token` is this milestone alone: a 7 KB bridge (`FrusSmsToken`,
`assets/frus_sms_token.dex`), no library fetched, nothing added to the manifest. `sms-code` turns
it on and adds Google Play services' part. With `sms-token` only, `consent` answers `Unavailable`.

## Decisions

- **The answer comes to a receiver registered while waiting**, not to one in the manifest. The
  bridge is not in the package's own code, and an application that isn't running has nobody
  waiting for the code.
- **The broadcast has a random name.** Before Android 13 any application can send to a receiver
  registered in code; one that can't guess the name can't hand over a made-up SMS. From Android
  13 the receiver isn't exported at all.
- **A cancelled wait cancels its `PendingIntent`.** The system then delivers the SMS as any
  other, so it isn't lost. A message handed over this way does not go to the inbox.
- **`SmsToken`'s `Debug` leaves the token out**, so that a log doesn't hold it.

## Tests

- `sms_code/tests.rs`: a token's request waits before it is polled, is answered, stops when
  dropped, and leaves nothing behind when it did not start; prefixes joined, and refused when
  empty or holding a comma.

## Checked on a device

The Android 14 emulator, which has a phone and no Google Play services, with SMS sent to it, and
the gallery built with `sms-token`, then with `sms-code` (temporary edits):

- `supports` answers no for consent and yes for the three others; `consent` answers
  `Unavailable`; `app_hash()` is the hash `frus sms-hash` prints;
- `token()`: an unrelated SMS goes to the inbox, the one holding the token comes to the
  application;
- `app_token(&["<#>"])`: an SMS holding the hash without the prefix goes to the inbox, the one
  with it comes to the application;
- `retrieve()` answers an SMS ending with the hash;
- the SMS holding the token of a dropped wait goes to the inbox;
- with `sms-token`, focusing *Code from the SMS* and sending an SMS that ends with the hash fills
  the field;
- the package built with `sms-token` holds none of Google's code; with `sms-code`, Google's
  bridge loads, finds the services missing, and the system's way takes over.

Not checked again: Google Play services' own prompt on a phone that has them. That code did not
change beyond moving the hash to the other class.

## What is left for #45

WebOTP on the web, and checking the iPhone's code above the keyboard on a Mac.
