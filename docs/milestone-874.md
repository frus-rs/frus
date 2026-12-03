# Milestone 874 — Dio: multipart, progress, download, streams and transformers

## Objective

The third of the four Dio milestones (872 built the core, 873 the interceptors and
cancellation). This one gives the client the bodies and the flows real applications need for
anything larger than a JSON request:

- **`FormData` / `MultipartFile`**: fields and files sent as `multipart/form-data`, a file
  read from disk streamed as it is sent rather than held whole in memory;
- **progress**: `on_send_progress` and `on_receive_progress`, honest about an unknown length;
- **`download`**: stream the body to a file, report progress, delete a partial file on a
  failure or a cancellation;
- **`ResponseType::Stream`**: the body as a `ByteStream` pulled a chunk at a time, instead of
  read into memory;
- **transformers**: a `Transformer` that encodes requests and decodes responses, the default
  moving JSON off the calling thread;
- **query parameters**: nested maps (`a[b]=c`) alongside the `ListFormat`s 872 began.

The shapes are Dio's (`FormData`, `MultipartFile`, `onSendProgress`/`onReceiveProgress`,
`download`, `ResponseType.stream`, `Transformer`/`BackgroundTransformer`, `ListFormat`), read
from the package and matched, with the deviations the Rust shape forces noted below.

## Decisions

**A request body is bytes or a native stream.** `RequestBody` grew from a `Vec<u8>` to
either bytes in memory or (natively) a reader opened on demand with a known length. A
multipart body with a disk file becomes a stream: the field headers and small parts are
built in memory, each file is opened and read only when its part is reached, and the whole
body's length is computed up front so it is sent with `Content-Length` (length-delimited),
as Dio does — the test server, and most servers, want a length. ureq lets a reader body be
length-delimited by setting the `Content-Length` header (it then reads exactly that many
bytes); without a length it would be chunked. On the web there is no disk and no streaming
request body, so a multipart form is built into bytes.

**A `FormData`'s boundary is fixed when it is made.** The content type (with the boundary) is
set by the implied-content-type step, and the body is built later, after `RequestOptions` has
been cloned (twice, with interceptors). Cloning a `FormData` keeps its boundary and shares its
parts, so the content type and the body always agree. A file from bytes, a string or disk may
be sent again; a file from a one-shot reader is read once (a second send is a clear error),
which is Dio's single-use rule, kept only where it must be. The boundary is a long random
string (two hashes from a fresh `RandomState`); a collision with the content is not scanned
for, as is standard for a streamed body.

**Progress is counted where the bytes move.** Natively the request body is sent through a
counting reader (so an in-memory body reports progress too, not only a stream), and the
response body is read in chunks, each telling `on_receive_progress`; `total` is the
`Content-Length` or `-1`. On the web the engine already watched `XMLHttpRequest`'s upload and
download for its timeouts; the same progress events now carry `loaded`/`total` to the
callbacks. A send-progress callback makes the engine watch the upload, which — like a
timeout — makes a cross-origin request preflighted.

**A streamed response is pulled, chunk by chunk, off the blocking pool.** `ByteStream`'s
source is consumed by each read and hands itself back for the next, so the native source can
carry its reader (and the request's cancellation tracker) across the blocking pool between
chunks. Each chunk is read with the tracker set, so a `CancelToken` shuts the connection and
the pending read fails at once; the cancellation listener lives inside the stream, so it still
fires while the body is being pulled (872/873's trackers covered only the header exchange).
Dropping the stream drops the reader and closes the connection. The tracker is **not** finished
at the end of the header exchange for a streamed response (as it is for a buffered one), or a
cancellation during streaming would find nothing to shut.

**`download` streams to a file, safely.** It sets `ResponseType::Stream` internally, then
writes each chunk to a `BufWriter`, racing each read against the token so a cancellation stops
promptly. **An improvement over Dio:** the body is streamed into a `<path>.fruspart` sibling
and moved onto `path` with a single atomic `rename` only once it is whole, so a failed or
cancelled download never truncates a file already at `path` (Dio writes `path` directly and so
destroys a pre-existing file on a mid-transfer failure). A failure or a cancellation deletes
the partial sibling when `delete_on_error` (the default, Dio's) and keeps it at `<path>.fruspart`
otherwise. The returned `Response` has no data. On the web there is no path to write to, so
`download` fails with a clear message pointing at `bytes()`/`stream()` — what Dio-web does.

**Transformers plug in at the dispatch's decode.** A `Transformer` has `transform_request`
(encode the body) and `transform_response` (decode the body into `ResponseData`). The default
`BackgroundTransformer` moves the JSON encode and, for a response over a length threshold, the
JSON parse onto a worker thread (`blocking::unblock`) natively, and runs in place on the web,
where there is no worker thread; `SyncTransformer` always runs in place. A refused status's body, and a streamed body, do not go through the transformer (the first is
kept as text for the error, the second is never read into memory). The default behaviour is
unchanged, so 872/873's tests still pass.

**The typed finishers keep a direct-from-bytes fast path.** When no interceptor rewrote the
body (the common case), `.json::<T>()` parses the bytes **straight into `T`** with
`serde_json::from_slice`, with no `serde_json::Value` round-trip — so it is not 2–3× the
memory and time of the old path, and a `i128` or a very large integer keeps its precision
(a `Value` holds integers as `i64`/`u64`/`f64`). The dynamic value path (and its off-thread
JSON parse) is taken only for a plain awaited response and when an interceptor actually handed
on a `ResponseData`. The bytes are decoded once, at the finisher, never twice.

**Nested-map query parameters.** `ParamValue` gained a `Map(Parameters)` variant, so a
parameter may be a nested map written with brackets (`a[b]=c`, to any depth; `a%5Bb%5D=c` in a
form body), which 872's encoder already knew how to walk — it only lacked a way to express the
nesting. The six `ListFormat`s are unchanged.

## Alternatives weighed

- **Buffering a multipart body into memory.** Simple, but a large file upload would hold the
  whole file; streaming from disk is the point of `from_file`.
- **Chunked transfer-encoding for a streamed request body.** Standard HTTP/1.1, but Dio sends
  `Content-Length`, and some servers refuse chunked uploads; since every multipart part has a
  known length, the total is known and sent as `Content-Length`.
- **Putting the stream in `ResponseData`.** `ResponseData` is `Clone`/`PartialEq`; a stream is
  neither. The stream is `Response<ByteStream>` instead, and `ResponseData` is unchanged.
- **A `futures::Stream` for `ByteStream`.** Idiomatic, but a blocking-pool-backed source does
  not fit `poll_next` without a self-referential pending future; `stream.next().await` in a
  loop is simpler and enough.
- **Running the whole download inside the engine.** It would keep everything on one blocking
  thread, but the engine must not know about files; `download` is the client's, over the public
  stream.
- **A size threshold on the request encode.** The encoded length is not known before encoding,
  so `BackgroundTransformer` moves every JSON encode to the worker (the expensive case) and
  thresholds only the response decode, whose length is known.

## Deviations from Dio, all documented

- A streamed request body is sent once; a redirect that would re-send it is not followed for
  the methods that carry a body (only `303`→`GET`, which drops it), so it never arises.
- `FormData` is single-use only for a `from_stream` file; bytes, string and disk files may be
  sent again (Dio is strictly single-use). Clone to reuse.
- On the web a `download` has no file path and fails, pointing at `bytes()`/`stream()`; the
  transformer and the stream run in the page's one thread.
- `BackgroundTransformer` moves JSON work off the calling thread natively and runs in place on
  the web.

## Room for what comes next

- **875** (cookies, the bad-certificate hook, the guide, an example, `Request`/`fetch` on
  Dio): the guide should cover the multipart, progress, download and stream recipes; a
  cookie manager is still an interceptor.

## Tests

- Unit tests beside each part: a multipart body's `Content-Length` matching its bytes, its
  parts and boundary, a unicode filename kept and a quote escaped, a stream file single-use;
  nested maps written with brackets in an address, a form body and JSON; the transformer's
  default output matching the direct decode.
- `crates/frus-shell/tests/dio.rs`, over real loopback sockets: a multipart round-trip
  (fields, a binary file, a unicode filename, a per-part content type, the boundary not
  colliding with the content, `Content-Length` matching); a file streamed from disk arriving
  whole; send and receive progress monotonic and reaching the total; a download writing the
  right bytes with progress; a mid-stream failure (a server that promises more than it sends)
  deleting the partial file, and `delete_on_error(false)` keeping it; a stream yielding several
  chunks; a refused status failing a stream request; **a cancelled stream whose connection the
  server sees close** within milliseconds (as 873's ownership test proves); a transformer
  decoding on another thread; the transformer pluggable with the default matching; each
  `ListFormat` and a nested map on the wire.
- On the phone (Huawei STK-L21, release APK, test server on the PC through `adb reverse`): a
  multipart upload the server received whole, a download to the app's files directory with
  visible progress, a streamed response read in chunks, and a cancelled download that left no
  file.
- In headless Edge, through the XHR engine, against a test server on the PC: a multipart upload,
  upload and download progress, a download offered as the body (no file path in the browser), a
  streamed response (the browser hands the body as one chunk), and a cancelled request.
