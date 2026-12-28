# Milestone 1022: the code from the SMS, through Google Play services (#45)

## Objective

A field whose autofill hint is `OneTimeCode` tells the platform it holds a code from an SMS,
and since milestone 810 the autofill service and the keyboard may offer it. On two phones
(Android 10 and 11, Google as the autofill service, Gboard and Samsung's keyboard) neither did:
Google's service answered nothing for the field, even after a real SMS, and the keyboard
showed no suggestion. Whether they offer a code is theirs to decide. A framework can't leave
an application's sign-in at the mercy of that, so frus now asks for the message itself, and
gives applications every way the platform has. This milestone covers the ways Google Play
services offers on Android.

## The API (feature `sms-code`)

```rust
let message = frus::sms_code::consent(None).await?;   // asks the person, then hands it over
let message = frus::sms_code::retrieve().await?;      // no prompt; the SMS ends with the hash
let code = message.code();                            // sms_code::code_in(&message.text)
let hash = frus::sms_code::app_hash();                // what `retrieve` needs at the SMS's end
frus::sms_code::set_automatic(false);                 // fields stop waiting by themselves
```

- **By itself.** When a field with the one-time-code hint takes the focus, the shell starts the
  consent wait for it. When the SMS comes, Google Play services asks the person whether to
  share it, and the code in it is put into the field, as an autofill service's value would be
  (the same queue, `android_autofill::push_fill`, so a field that refuses typing refuses this
  too). The wait stops when the form leaves the screen.
- **`consent(sender)`**, the SMS User Consent API: the next SMS that holds a code (4 to 10
  characters with a digit), from `sender` or from any number not in the contacts, once the
  person agrees.
- **`retrieve()`**, the SMS Retriever API: the next SMS that ends with the application's hash,
  with nothing shown.
- **`app_hash()`** makes the hash on the device from the package name and signing certificate.
  **`frus sms-hash [--release]`** makes the same hash from the key a build signs with, for the
  server's configuration.
- **`code_in(text)`**: the first run of 4 to 8 digits standing on its own, or two groups of 3
  or 4 joined by a space or a hyphen (`123-456`, `1234 5678`). Digits that belong to a phone
  number, an amount, a date, a time or a word are not a code.

The platform waits for one message at a time, so a newer request answers the older one
`SmsCodeError::Replaced`. A dropped future cancels its wait. Elsewhere than Android every call
answers `SmsCodeError::Unsupported`.

## Alternatives weighed

- **Only autofill.** Already there, and not enough: see the objective.
- **Reading SMS with `READ_SMS`.** A dangerous permission Google Play refuses to most
  applications, and more than an application needs.
- **Bundling Google's library in frus.** It isn't open source; frus would distribute Google's
  code to every application. As for Google Play Billing (milestone 807), frus-shell carries
  only a 10 KB bridge (`FrusSms`, `assets/frus_sms.dex`) and a marker in the application's
  library (`frus-play-services-sms=18.1.0;`); `frus build` fetches the libraries from Google's
  Maven repository for an application built with the feature, and for no other.
- **`play-services-auth-api-phone` 18.2 and later.** They pull in Kotlin and coroutines;
  18.1.0 has the same two APIs without them.

## `frus build`

The step that shrank the Billing Library is now shared (`android_google`): every Google
library a package needs is fetched once into `~/.frus/android/maven`, shrunk together with R8
under its own keep rules, and merged with frus's activity into one `classes.dex`, kept per
combination. The SMS APIs bring `play-services-auth-api-phone`, `-base`, `-basement`,
`-tasks`, `androidx.core` and `androidx.collection`: 167 KB of dex. Their code reads the
resources of `-base` and `-basement` (the texts of the services' own prompts, such as an
update to install), so those go into the package as an Android library's do (milestone 884),
with their `R` classes. The manifest gains the services' version, read from `-basement`'s
resources (12451000), and their `GoogleApiActivity`.

## The keyboard's suggestions (Android 16)

An input method asks the autofill service for suggestions to show in its strip, and the system
hands them over only for the field the editor names. `FrusTextBridge` named none, so they could
never match. It now names the focused field through `EditorInfo.setAutofillId`, public from
Android 16. Before that, the member is hidden and Android 11 and later refuse it; the bridge
learns that once and stops trying, rather than restarting the input method at every focus.
Not checked on a device: none here runs Android 16.

## Checked on a device

Samsung Galaxy A10s, Android 11, Google Play services, Samsung keyboard, the gallery's autofill
page built with the feature (a temporary edit):

- the APK holds the libraries' dex, their resources and `R` classes, and the manifest entries;
- `app_hash()` on the phone is `HJMQIofrnBS`, the hash `frus sms-hash` prints for the debug key;
- focusing *Code from the SMS* starts the services' wait; a real SMS (*Your frus code is
  482910*) brought Google's prompt, and after *Allow* the field held `482910`;
- `retrieve()` answered *Your frus code is 735104 HJMQIofrnBS* with nothing shown;
- `consent(None)` answered `Declined` after *Deny*.

## Tests

- `sms_code/tests.rs`: codes found alone, prefixed, grouped, first; digits of a phone number,
  an amount, a date, a time or a word refused; requests answered once, replaced by newer ones,
  refused at the start, cancelled when dropped; a field's request filled and gone.
- `android_sms.rs`, `android_google.rs`, `sms_hash.rs`: the marker, the manifest entries added
  once, the libraries brought along, the artifacts' names, the hash.

## What is left for #45

The other ways, each a milestone of its own: Android's own app-specific SMS token
(`SmsManager.createAppSpecificSmsToken`, no Google), WebOTP on the web, and checking the
iPhone's code above the keyboard on a Mac.
