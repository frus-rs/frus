# Milestone 875 — Dio: cookies, certificate pinning, the finale

## Objective

The last of the four Dio milestones (872 the core, 873 interceptors and cancellation, 874
multipart, progress, download, streams and transformers). It completes the client, so that
`frus::dio` matches Dio's surface with nothing left out:

- **Cookie management**: a `CookieJar` the engine's cookies are kept in, and a
  `cookie_manager` interceptor that sends a request's cookies and stores a response's — Dio's
  `dio_cookie_manager`. An in-memory jar and a jar that persists to the application's data
  folder.
- **Certificate pinning and the bad-certificate hook**: a request that succeeds only against a
  certificate (or a public key) the client pinned, and a hook asked about a certificate the
  system trust store refused — Dio's `badCertificateCallback`, and the certificate pinning real
  applications pair it with. This is the security payoff the passive-inspection hardening work
  was pointing at: hiding a URL from `strings` keeps the easy reader out, and pinning keeps the
  easy proxy out.
- **The network guide** grown into the whole Dio guide, and an example that exercises the
  client for real.
- The deferrals 872–874 left for 875 closed out, and an honest account of the one that stays
  open (the Android system trust store).

## Decisions

### Cookies

**A cookie manager is an interceptor, as in Dio.** `cookie_manager(jar)` returns a
`CookieManager` added to `dio.interceptors`. Its `on_request` loads the cookies a `CookieJar`
says the request should carry and sets the `Cookie` header (keeping a `Cookie` a request
already set, and appending the jar's); its `on_response` and `on_error` parse `Set-Cookie` and
store it. The jar is `CookieJar` (`save_from_response`, `load_for_request`, `delete`,
`delete_all`), Dio's interface; `DefaultCookieJar` keeps cookies in memory,
`PersistCookieJar` writes the persistent ones to `cookies.frus` in the application's data
folder (`app_data_dir`) and reads them back on start.

**The rules are RFC 6265's, which is what a browser and Dio's jar both follow.** A cookie
defaults its domain to the request's host (host-only) and its path to the request path's
directory; a `Domain` attribute makes it cover the host and its subdomains, but only when the
host is allowed to set it — another registrable domain, or a bare public suffix (`Domain=com`),
is refused, a public-suffix-ish check without carrying a public-suffix list. A cookie is sent
when the request's host domain-matches, its path path-matches, and — for a `Secure` cookie —
the connection is `https`. `Max-Age` wins over `Expires`; an expired cookie is dropped; a new
value replaces the same name/domain/path, keeping the older creation time; the `Cookie` header
lists longer paths first. The `Expires` date parser reads the three HTTP date forms
(RFC 1123, RFC 850, asctime) into a `SystemTime` with a civil-date algorithm, no date
dependency added.

**Redirect-set cookies are captured, which Dio does not do.** The native engine follows
redirects itself (872), so a cookie manager at the interceptor level sees only the final
response — and Dio, whose redirects are the platform client's, has the same blind spot. Here
`RedirectRecord` carries the `Set-Cookie` headers of each hop (a new `set_cookies` field, the
record is now `#[non_exhaustive]`), and the manager stores each hop's cookies against the
address that hop was requested at, then the final response's against its real address. A cookie
a 302 set on the way is kept.

**On the web the browser owns cookies.** A request is made with credentials and the browser
sends and stores the cookies itself; a `DefaultCookieJar` there stays empty, and the manager's
`Cookie` header is one of the browser's forbidden headers. The jar is a native feature, said
plainly on `CookieJar` and in the guide.

### Certificate pinning and the bad-certificate hook

**Both are a custom rustls `ServerCertVerifier` wired into ureq's connector chain.** ureq's
`TlsConfig` has no injection point for a verifier, so the engine builds its own connector
chain — a TCP connector, then a `VerifyingConnector` that performs the rustls handshake with a
`ClientConfig` carrying a `PinningVerifier` — through ureq's `unversioned` transport API
(`TcpConnector`, `TransportAdapter`, `LazyBuffers`, `Connector::chain`), mirroring ureq's own
rustls transport (whose type is not constructible from outside the crate). The chain is still
wrapped in the `TrackingConnector` (873), so a pinned or hook-checked request is cancellable
exactly as a default one is; `TrackingConnector` became generic over its inner connector for
this.

**Pinning is strict and chain-independent.** When a client pins anything
(`dio.pin_certificates(der)`, `pin_certificate_fingerprints(sha256)`, `pin_public_keys(spki_sha256)`),
a request succeeds only when the server's leaf certificate — its exact DER, its SHA-256, or
the SHA-256 of its `SubjectPublicKeyInfo` — matches a pin, and the system trust store is not
additionally consulted. This is deliberate: it is the strong defence against a
man-in-the-middle proxy (a proxy that presents a different certificate, even one a real
authority signed, is refused with a `BadCertificate`), and it lets a self-signed certificate on
your own backend be pinned without also being a trust anchor. The SPKI is extracted with a
small DER walker (certificate → tbsCertificate → the seventh field), and hashed with the TLS
stack's own `ring`; no X.509 parser was added.

**The bad-certificate hook is asked only about a refusal.** With no pin, the chain verifier
(the platform's) runs; if it refuses, `on_bad_certificate(|cert_der, host| …)` is asked and may
accept (a development server's self-signed certificate). This is Dio's `badCertificateCallback`.
When pins are set the hook is not consulted — a pin is an accept-list, not an override.

**They configure the native engine, so setting one rebuilds it.** The verifier lives in the
ureq agent, built once; `Dio` keeps a `CertificateVerification` and rebuilds its native adapter
when a pin or the hook is set. These are builder methods on `Dio` (call before making
requests). **On the web** the browser owns certificates: the methods are ignored, with a
warning, and the guide says so, as Dio-web does.

### `Request`/`fetch` kept, not rebuilt on Dio

872's plan allowed either migrating the old `frus::Request`/`fetch` onto Dio or keeping them. I
kept them. Their behaviour is load-bearing in ways Dio's model does not reproduce without risk:
`send_response_while` cancels by polling a `wanted` closure between body chunks (how the image
pipeline, milestone 795, abandons a download nobody is showing), the body is capped at
`MAX_RESPONSE_BYTES` (32 MiB) with a `Decode` error, and the `FetchError` kinds are a smaller,
different vocabulary. Both clients already share the one transport stack — `ureq` 3.5 with
`rustls` — so "one engine" at the dependency level holds; routing `net.rs`'s cancellation and
cap semantics through Dio's `CancelToken` and exceptions risked changing behaviour the whole
application relies on, for no user-visible gain. The public API of `Request`/`fetch` is
untouched and every one of their tests passes unchanged. Noted as a deviation.

### The Android system trust store — deferred, with pinning as the answer

872 left Android on the bundled Mozilla roots (`webpki-roots`) because the platform verifier
needs its Java component in the APK and a JNI initialisation with the Android `Context`.
Finishing it was 875's to attempt. It stays deferred, and deliberately:
`rustls-platform-verifier` on Android wants a `rustls-platform-verifier-android` AAR added to
the app's Gradle build and an `init_hosted`/`init_with_env` call wired through the activity's
JNI — build-system plumbing that the frus Android template and `frus build`'s cargo-apk path do
not have a seam for, and that a mistake in fails every `https` request on the phone. The
bundled Mozilla roots validate the public web correctly today; what the system store adds is
user-installed and enterprise roots. The milestone's security goal — not handing an endpoint to
a proxy — is met by **pinning**, which needs no trust store at all and works on every native
platform including Android. So Android keeps `webpki-roots` as the default, pinning and the
bad-certificate hook are the answer where the system store is wanted, and this is documented
honestly on the engine and in the guide. It is tracked for a later milestone that also carries
the Gradle/JNI change.

## Alternatives weighed

- **A cookie jar inside the engine.** The engine would apply the jar across its own redirects,
  the most faithful cookie behaviour. But the engine must not know about cookies (it is a
  swappable `HttpClientAdapter`), so the jar is an interceptor as in Dio, and redirect cookies
  are surfaced on `RedirectRecord` instead.
- **`serde` for the persistent jar.** The jar must work under `net` without `json`, so the file
  is a small hand-rolled tab-separated format (values percent-escaped) rather than JSON.
- **Pinning by trust anchor (`RootCerts::Specific`).** ureq can be told to trust only specific
  certificates as roots, which pins without a custom verifier — but only for a self-signed
  certificate usable as an anchor, and it cannot do SPKI pinning or the bad-certificate hook. A
  custom verifier does all three.
- **Pinning *in addition to* chain validation.** Requiring both a valid chain and a pin is the
  stricter reading, but it refuses a pinned self-signed backend certificate, a common and
  legitimate case; chain-independent pinning (the leaf must match a pin) is what Dio's
  fingerprint-callback pattern does and is the stronger proxy defence.
- **Disabling verification for the hook.** ureq's `disable_verification` turns TLS checking
  off wholesale; the hook instead runs the real verifier and is asked only about a refusal, so
  a valid certificate is still validated.
- **Adding `x509-parser` for the SPKI.** A full X.509 parser is a large dependency for one
  field; a 40-line DER walker reaches the `SubjectPublicKeyInfo` and nothing else is needed.

## Deviations from Dio, all documented

- The cookie manager captures cookies set on a redirect hop (Dio's does not; its redirects are
  the platform client's).
- `PersistCookieJar` writes only persistent cookies, in a frus file format, and on the web (no
  data folder) keeps everything in memory like `DefaultCookieJar`.
- Certificate pinning is chain-independent (the leaf must match a pin); the bad-certificate
  hook is not consulted when a pin is set.
- `frus::Request`/`fetch` are kept, not rebuilt on Dio (their cancellation and size-cap
  semantics differ); both clients share the one transport stack.
- The Android system trust store stays on bundled roots; pinning and the hook are the answer,
  documented.

## Tests

- Unit tests beside the cookie module: default domain/path, every attribute, a domain the host
  may not set refused, domain-match and path-match on their boundaries, set/stored/sent,
  not-leaked-cross-domain, a secure cookie not sent over http, path scoping, expiry (Max-Age and
  Expires, Max-Age winning), a new value replacing the same cookie, longer-path-first ordering,
  delete and delete-all, the three HTTP date forms, the persistent jar round-tripping through a
  file, an escaped value surviving the file, the manager capturing redirect cookies, and an
  existing `Cookie` header kept. Beside the TLS module: SHA-256 against a known vector, a pin
  matching the exact DER and its hash, the DER length reader.
- `crates/frus-shell/tests/dio.rs`, over real loopback sockets (a local TLS server built with
  `rcgen`, 872's pattern): a cookie round-trip (a server sets a cookie, the next request carries
  it), a cross-domain cookie not leaked, redirect-set cookies captured; a pinned request
  succeeding against the right certificate and refused against a different valid one; the
  bad-certificate hook accepting a self-signed certificate when it returns `true` and refusing
  when `false`. The existing `Request`/`fetch` tests pass unchanged.
- On the phone (Huawei STK-L21, release APK, test server on the PC through `adb reverse`): a
  cookie round-trip, and a pinned request succeeding against the pinned certificate and failing
  against a wrong one.
- In headless Edge, through the XHR engine: a browser-managed cookie round-trip, and that
  pinning and the hook degrade with the documented warning while a GET/POST still works.

## Room for what comes next

- The Android system trust store, with the Gradle/JNI plumbing it needs.
- Dio is now feature-complete against the `dio-http-client-plan` list; later work is upkeep.
