# Milestone 889 — Two cookie residuals: persisted creation time, and two-label public suffixes

The Dio cookie jar (J875) was feature-complete, with two small caveats recorded in the stability
audit (T-71, T-72). This milestone closes both.

## T-71 — a persisted cookie kept its value but lost its creation time

`encode_file` wrote each cookie's creation time (field 5), but `decode_file` read every field
*except* that one, so a `PersistCookieJar` reloaded from its file re-stamped every cookie with the
load time. The creation time is not cosmetic: RFC 6265 §5.4 orders the cookies in a request by path
length and then **by creation time**, so two cookies of equal path length that were created in a
known order would, after a reload, be sent in whatever order the reload happened to assign — a
server that reads the first matching cookie could see a different one.

`decode_file` now returns each cookie with the time it was stored with, and `PersistCookieJar::at`
puts it back through a new `Store::restore`, which is `insert` without the re-stamp (it keeps the
file's creation time rather than `now`). A round-trip test stores a cookie at a fixed past time,
encodes and decodes it, and asserts the time survives.

## T-72 — a page could claim a whole two-label registry

`domain_allowed` refused a bare public suffix (`com`, a single label with no dot) but allowed a
two-label one: a page on `shop.co.uk` could set a `Domain=co.uk` cookie, which would then be sent
to an unrelated `bank.co.uk`. A real browser consults the Public Suffix List for this.

Bundling the whole PSL — thousands of entries, revised often — would weigh on every app, against the
"fluid and light" aim. Instead `TWO_LABEL_PUBLIC_SUFFIXES` is a curated subset of the suffixes an
ordinary app meets (`co.uk`, `com.au`, `co.jp`, `com.br`, `co.za`, `co.kr`, `com.ng`, …), and a
`Domain` equal to one is refused unless it **is** the request host. A suffix outside the subset keeps
the previous bare-label guard; the doc comment says how to widen it or wire a real PSL. Tests cover a
claimed `co.uk` / `com.au` (refused), the registrable domain under it (allowed), and a host that is
itself a listed suffix setting its own host cookie (allowed).

Both changes are native-only (the web browser owns cookies); 0.x, so no API break to note.
