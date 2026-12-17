# Milestone 938: passkeys

Audit item T-40 (identity: passkeys). A frus application could not create a passkey or sign
in with one. Signing in meant a password, or an OAuth flow in the browser (`frus::auth`).

## API

`frus::passkeys`, in frus-shell, behind the `passkeys` feature:

```rust
use frus::passkeys::{self, PasskeyError};

match passkeys::get(&options_from_server).await {
    Ok(response) => { /* send `response` to the server, which checks it */ }
    Err(PasskeyError::Cancelled) => { /* the person closed the sheet */ }
    Err(error) => log::warn!("{error}"),
}
```

- `create(options)` takes `PublicKeyCredentialCreationOptionsJSON` and answers
  `RegistrationResponseJSON`.
- `get(options)` takes `PublicKeyCredentialRequestOptionsJSON` and answers
  `AuthenticationResponseJSON`.
- `is_supported()`.
- `PasskeyError` is one of:
  - `InvalidOptions(why)`: not the JSON WebAuthn expects. An empty challenge, a user id that
    is not 1 to 64 bytes, or no public-key algorithm are refused before any sheet opens;
  - `Cancelled`: the person closed the sheet, or it timed out. WebAuthn keeps the two apart
    from no one, so that a page cannot learn whether a passkey exists;
  - `AlreadyRegistered`: a credential from `excludeCredentials` is on this authenticator;
  - `NoCredential`: no passkey for the site. Only Android says so;
  - `Busy`: a passkey sheet of the application is already open;
  - `Unsupported`, `Failed(why)`.

**JSON in, JSON out.** Those are the standard WebAuthn JSON forms, the ones every server
library makes and checks (the challenge, the user's id and the credential ids are base64url).
So the application passes the server's options through and sends the answer back, without
knowing WebAuthn's structures. The server does all the checking; frus checks nothing it signs.

**One sheet at a time**, in one slot held until the platform answers, as for printing (J937).

The base64url code `frus::auth` had is now shared by both features.

## Per platform

| Platform | Through | The origin the server sees |
| --- | --- | --- |
| Windows | `webauthn.dll` | `https://` and the relying party's id |
| Android 14 and later | `CredentialManager` | `android:apk-key-hash:` and the app's signing key |
| Web | `navigator.credentials` | the page's own |
| Older Android, iOS, macOS, Linux | `Unsupported` | |

- **Windows**: `WebAuthNAuthenticatorMakeCredential` and `WebAuthNAuthenticatorGetAssertion`,
  the API browsers on Windows use, on a thread of their own since each call blocks until the
  sheet closes. The sheet offers Windows Hello (face, fingerprint, PIN), a security key or a
  phone.
  - Outside a browser nobody makes the client data, so frus does, with `https://<rpId>` as the
    origin: the origin a server expects for its own site.
  - The options' structure versions follow the API version `webauthn.dll` reports.
  - The sheet must be owned by a window of the application, in front: the application's
    window, or the window in front when it has none. Owned by another process's window, it
    stayed out of sight.
  - The used transport gives the answer's `transports` and `authenticatorAttachment`.
  - Errors are named by `WebAuthNGetErrorName`: `NotAllowedError` is `Cancelled`,
    `InvalidStateError` is `AlreadyRegistered`.
- **Android**: `FrusPasskey` in the bundled dex calls the framework's `CredentialManager`
  (Android 14, API 34), not the androidx library, which would mean a Gradle dependency. The
  request bundles carry exactly the keys androidx's `CreatePublicKeyCredentialRequest` and
  `GetPublicKeyCredentialOption` write, read from that library's classes, so every password
  manager reads them as it reads that library's. The relying party's site must name the app
  in its `/.well-known/assetlinks.json`, or the credential manager refuses.
- **The web**: `navigator.credentials.create` and `get`. The options become WebAuthn's objects
  through `PublicKeyCredential.parseCreationOptionsFromJSON` and `parseRequestOptionsFromJSON`
  where the browser has them, and by turning the base64url fields into bytes where it does
  not. The answer is the credential's own `toJSON`, or is written out field by field in older
  browsers. The `DOMException` names map to the errors above.

## The sheet that would not close

On Windows the first by-hand test closed the sheet from the application after four seconds,
with `WebAuthNCancelCurrentOperation` and the cancellation id given to the call. The call
answered S_OK; the sheet stayed. A small program tried every case on Windows 11 (API version
9):

- the cancel sent before the sheet shows, or after: the sheet stays;
- the owner window's thread pumping its messages, as an application's event loop does, or
  blocked: the sheet stays;
- the cancel sent again every two seconds: the sheet stays.

The options' timeout is ignored too: a sheet asked to close after 60 seconds was still up
an hour later. Only the person closes it, and then the call answers `Cancelled`. So frus gives
no way to cancel; the module's documentation says the sheet stays until the person closes it.

## Checked

- Unit tests (Linux and Windows): the options' parsing and refusals, the client data, the
  answers' JSON, the slot; on Windows also the structure versions, the words mapped to the
  API's constants, the transports, the error names, and that this Windows has `webauthn.dll`.
- Windows 11 (API version 9), `the_sheet_opens_and_cancels`, run by hand: the creation sheet
  and then the sign-in sheet opened in front of the test's window; closing each by hand gave
  `Cancelled`.
- The web, in headless Edge with a virtual authenticator (DevTools' WebAuthn domain), 25
  checks:
  - create and then get, with the browser's JSON helpers and without them;
  - the client data's origin, type and challenge;
  - the assertion's signature verified with the registered public key through WebCrypto;
  - a sign-in with no credential list (discoverable credential);
  - an excluded credential gives `AlreadyRegistered`; user verification failing gives
    `Cancelled`; bad options give `InvalidOptions`.
- Lint: clippy for Android with and without the feature, the web, Linux, Windows, and with
  `auth`; rustdoc and the doctest.
- Not checked: Android on a device (the test phone runs Android 10, which has no
  `CredentialManager`), and a passkey actually made with Windows Hello, which needs a PIN.
