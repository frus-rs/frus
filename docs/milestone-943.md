# Milestone 943: key attestation

Audit item T-40 listed five missing services: contacts, calendar, gamepad input, printing, and
identity or attestation (passkeys). The first four and passkeys have their milestones (935,
936, 933, 937, 938). Attestation was the one left: a way for a server to trust that a request
comes from the application on a real device, not from a script replaying its traffic.

## What changed

- `frus::attestation` (feature `attestation`, off by default, no new dependency):
  - `DeviceKey::new(name)`: a signing key kept by the device under a name, stored under the
    prefix `frus.device-key.` so it never meets the secure store's key or the application's own.
  - `attest(challenge)` makes the key, replacing any of the same name, with the server's
    challenge sealed into its certificate, and answers `Attestation { certificates,
    security_level }`: the DER chain, the key's own first.
  - `sign(data)`: ECDSA P-256 over SHA-256, DER-encoded, what a server's crypto library checks.
  - `exists()`, `delete()`, `strongbox(true)`, and `is_supported()`.
  - `AttestationError`: `EmptyChallenge` (refused before the platform, since a chain without
    a fresh challenge can be replayed), `NoKey`, `StrongBoxUnavailable`, `Unsupported`,
    `Failed`.
- **Android 7 and later**: the Android Keystore through JNI only, public API (`KeyPairGenerator`
  with `setAttestationChallenge`, `setIsStrongBoxBacked` from Android 9, `getCertificateChain`,
  `Signature`, `KeyInfo`): no dex, no bridge class. Every call runs on the blocking pool, since
  making a StrongBox key takes seconds on some phones. StrongBox's absence is recognised by its
  exception's class, thrown alone or as a cause.
- Everywhere else, `Unsupported` for now. iOS's App Attest needs a Mac to build and check; the
  desktop and the web have no equivalent an application can call.
- The platform guide has a "Key attestation" section with the server's four steps; its examples
  are compiled with the CI's doc test, which now enables `attestation`.

## Checked

- Unit tests: an empty challenge is refused before the platform, the alias prefix, Android's
  security levels, and `Unsupported` everywhere off Android.
- **On the test phone** (Android 10, a TEE, no StrongBox), through a temporary probe in
  frus-hello:
  - `is_supported` true. Before any key, `exists` is false and `sign` answers `NoKey`.
  - `attest` took 0.2 to 0.7 s and gave 4 certificates, level `SecureHardware` (Android 10
    has no `getSecurityLevel`). The challenge's bytes are in the leaf.
  - `strongbox(true)` answered `StrongBoxUnavailable` in 8 to 24 ms.
  - Making the key again replaced it. After `delete`, `exists` is false and `sign` answers
    `NoKey`.
- **The server's side, by openssl** on the chain and signature the phone logged:
  - The chain verifies up to Google's hardware attestation root (serial
    `f92009e853b6b045`).
  - The signature over the signed data verifies with the leaf's public key.
  - The attestation extension (1.3.6.1.4.1.11129.2.1.17) reads: security level TEE, the
    challenge exactly, and the application id `com.frus.hello` with its signing certificate's
    digest.
- openssl's default check refuses that root as expired: it ran from 2016 to May 2026, while the
  certificates under it run to 2029. A server must compare root public keys, not the root's
  dates; the guide says so.
- fmt; clippy on Linux, wasm and Android (with and without the feature); the frus doc tests
  with every platform feature (181); rustdoc with warnings denied.

## Not done

- iOS App Attest (needs a Mac), and Play Integrity, which needs a Google Cloud project and Play
  services' library.
- Device ID attestation (`setDevicePropertiesAttestationIncluded`, Android 12): it puts the
  serial number and IMEI in the certificate, which an application should ask for only with a
  reason.
