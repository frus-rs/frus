# Milestone 899 — Dio checks certificates against Android's trust store

Audit item T-70. On every native platform but Android, `dio` checks a server's certificate
against the system's own trust store (milestone 872), through the platform verifier crate. On
Android it used a bundled copy of the Mozilla roots. That had two consequences:

- **Certificates the platform trusts and the bundled set does not** were refused. That covers a
  certificate the person installed and the application's network security configuration accepts
  (a corporate CA, a debug override for an inspecting proxy), and the configuration's
  per-domain rules.
- **With a bad-certificate hook and no pin, the hook was asked about every certificate.** The
  custom verifier had no chain verifier at all on Android (`inner: None`), so even
  `www.google.com` reached the hook, and a hook that said no failed every request.

## Why not the platform verifier crate

Its Android half is a Kotlin library, distributed as an AAR from a Maven repository its authors
host, meant to be added to a Gradle build and initialised with the application's context and
class loader. frus builds Android applications with cargo-apk and its own bundled dex, with no
Gradle. Taking the AAR would mean:

- the Kotlin standard library in every application's dex, over a megabyte, for one call;
- a second `jni` (the crate is on 0.22, frus on 0.21) to hand it the references it wants;
- and a download at build time.

What it does on the Java side is small. So frus does that itself, through its own bridge.

## Design

`FrusTrust.check(byte[][] chain, String host)` (Java, in `frus_input.dex`) builds the
certificates and hands them to the platform's default trust manager through
`X509TrustManagerExtensions.checkServerTrusted(chain, authType, host)`: the system's store,
the person's certificates where the network security configuration accepts them, and its
per-domain rules (looked up by `host`). It answers one of six verdicts: trusted, unknown issuer,
expired, not valid yet, bad encoding, unavailable.

`android_trust::check` (Rust) calls it from the network threads, each attached once, inside a
local frame so that a long-lived thread does not pile up references.

`dio::tls::AndroidVerifier` is the chain verifier on Android:

1. the host name is checked by rustls against the server's certificate (`verify_server_name`),
   as every verifier does. The platform is not asked about a name;
2. the chain goes to `android_trust::check`, and each verdict becomes rustls's own
   `CertificateError`;
3. **unavailable** (no activity, so no bridge: a background job; or a failed call) falls back to
   a `WebPkiServerVerifier` over the bundled roots (`webpki-roots`, already in the tree through
   ureq), rather than refusing every connection.

The handshake's signatures stay with rustls (`verify_tls12_signature`/`verify_tls13_signature`).

It is used in two places:

- **inside the pinning verifier**, as its `inner` chain verifier, so with no pin the hook is
  asked only about a certificate the system refused;
- **for a client with no pin and no hook.** On Android the default engine now goes through the
  same custom connector (`custom_agent(vec![], None)`) instead of the engine's built-in TLS,
  whose only option there was the bundled roots.

The authentication type given to `checkServerTrusted` is `"RSA"` whatever the key: the
platform's trust manager only asks that one is given. An ECDSA site (`ecc256.badssl.com`) is
trusted on the device.

## Not changed

`frus::fetch` / `Request` (the plain client, not Dio) builds its own agent with the bundled
roots on every platform, desktop included. That is older, separate behaviour, written down
here rather than changed under it.

## Testing

- `android_trust`: each code maps to its verdict.
- The desktop paths are unchanged: `tests/dio.rs` (65) and the `dio` unit tests (89) pass.
- Clippy is clean for Android with `net` (`--target aarch64-linux-android`), the desktop and
  wasm. The strict rustdoc build passes.

On the Huawei STK-L21 (Android 10), Dio Lab with a temporary probe, not committed, and a
temporary log of each verdict:

| Address | Platform verdict | Result |
|---|---|---|
| `www.google.com` | Trusted | 200 |
| `ecc256.badssl.com` (ECDSA) | Trusted | 200 |
| `self-signed.badssl.com` | UnknownIssuer | BadCertificate |
| `expired.badssl.com` | Expired | BadCertificate |
| `wrong.host.badssl.com` | not asked (the name failed in rustls) | BadCertificate |
| `untrusted-root.badssl.com` | UnknownIssuer | BadCertificate |

With a hook that refuses: `www.google.com` → 200 **without the hook being asked** (before this
milestone it was asked, and the request failed). `self-signed.badssl.com` → the hook asked, then
BadCertificate.
