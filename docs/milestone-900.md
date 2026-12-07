# Milestone 900 — Local authentication

Audit item T-31. An application that keeps a payment card, opens a vault or confirms a transfer
wants the system's own check that the person holding the device is its owner: a fingerprint, a
face, or the screen lock. frus had none; `secure_store()` could keep the secret, but nothing
could ask for the owner before showing it.

## API

`frus::local_auth`, in frus-shell beside `haptics` and `share`:

```rust
use frus::local_auth::{LocalAuth, LocalAuthError};

match LocalAuth::new("Confirm the payment of 42 €").authenticate().await {
    Ok(()) => { /* go on */ }
    Err(LocalAuthError::Cancelled) => { /* they changed their mind */ }
    Err(other) => { /* say why, offer another way in */ }
}
```

- `LocalAuth::new(reason)` with `.title()`, `.subtitle()`, `.cancel_label()`,
  `.biometric_only(bool)` (default `false`: the screen lock may stand in) and
  `.confirmation_required(bool)` (default `true`: a recognised face still waits for a tap).
- `authenticate(reason)`, the short form.
- `availability()` → `Available`, `NoHardware`, `NotEnrolled`, `Unavailable`, `Unsupported`;
  `is_device_supported()`; `available_biometrics()` → fingerprint, face, iris.
- `stop_authentication()` calls off the prompt that is up; the waiting call answers
  `Cancelled`. It returns whether it could: `false` with nothing up, and on Windows.
- `LocalAuthError`: `Cancelled`, `NotAvailable`, `NotEnrolled`, `LockedOut`,
  `LockedOutPermanently`, `Timeout`, `Busy` (a second check while one is up), `Unsupported`,
  `Failed(message)`. Every enum is `#[non_exhaustive]`.

Everything that waits is `async`: the answer comes when the person has answered, and the
interface's thread may not wait. The calls run on `blocking`'s pool and poll the platform.

The shape is the reference's local authentication plugin: one `authenticate` with a reason, a
"biometric only" switch, the device's capabilities, and a stop. Its "sticky auth" (resume a
check after the application went to the background) is not taken: on Android the system cancels
the prompt when the activity stops, and answering `Cancelled` is what the person did.

## Android

`FrusBiometrics.java` in the bundled dex, over the platform's
`android.hardware.biometrics.BiometricPrompt` (API 28). There is no AndroidX here, so no
`androidx.biometric`. The cost is handling the API levels by hand:

| API | Screen lock standing in | Availability |
| --- | --- | --- |
| 30+ | `setAllowedAuthenticators(BIOMETRIC_WEAK \| DEVICE_CREDENTIAL)` | `BiometricManager.canAuthenticate(authenticators)` |
| 29 | `setDeviceCredentialAllowed(true)` | `canAuthenticate()`, then the keyguard when the lock may stand in |
| 28 | not offered | the sensors the package manager reports |
| < 28 | — | `Unsupported` |

When the screen lock is offered, the platform forbids a negative button (the prompt has its
own "use PIN"); when it is not, the prompt must have one, labelled by `cancel_label`. A finger
not recognised is not an answer: the prompt says so and waits. Errors map to the codes above
(`BIOMETRIC_ERROR_USER_CANCELED`/`CANCELED` → `Cancelled`, `LOCKOUT` → `LockedOut`, and so on).

The bridge follows the others (`Handle` in a `OnceLock`, installed from `android_ime.rs` with
the activity's class loader). `authenticate` shows the prompt on the UI thread and leaves the
answer in a static; Rust polls it every 50 ms off the interface's thread. `cancel` fires the
prompt's `CancellationSignal`.

`USE_BIOMETRIC` is a normal permission, granted at install, but the manifest must name it. The
CLI's permission table gains `biometrics = "…"`: it adds `android.permission.USE_BIOMETRIC` and
writes `NSFaceIDUsageDescription` on Apple platforms (ready for when they are implemented: iOS
ends an application that uses Face ID without it).

Verified on the test phone (EMUI 10, API 29, fingerprint): availability `Available`, kinds
`[Fingerprint]`; the prompt shows the reason and offers the PIN; Back answers `Cancelled`; the
biometric-only prompt shows its cancel button; `stop_authentication()` closes it and the call
answers `Cancelled`. EMUI's night mode draws the prompt's texts white on white; that is the
system's dialog (a UI dump shows the texts are there), not something an application can style.

## Windows

Windows Hello through `UserConsentVerifier`. `RequestVerificationAsync` from a desktop process
shows its dialog behind the application, so frus uses
`IUserConsentVerifierInterop::RequestVerificationForWindowAsync` with the application's own
window (the one `share` already looks up). Hello may be a fingerprint, a face or the Hello PIN
and does not say which, so `available_biometrics()` is empty, and `biometric_only` cannot be
honoured (documented). There is no API to dismiss the dialog, so `stop_authentication()`
answers `false` and the dialog stays until the person answers it. (Ending the requesting
process does not close it either: the broker that shows it outlives the request.)

Verified on this PC: `availability()` answers `Available`, and the Windows Security dialog
appears.

## Elsewhere

macOS (`LAContext`), iOS and Linux (fprintd over D-Bus, with no prompt of its own) answer
`Unsupported` for now, as do the web (WebAuthn is a sign-in with a server, not this check) and
Android before 9. `availability()` says so, so the same code runs everywhere.
