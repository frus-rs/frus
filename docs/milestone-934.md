# Milestone 934: NFC tags

Audit item T-34. frus had no NFC built in. A frus application could not read a tag at all:
not a poster's link, a locker's tag, a product's label, or a card's identifier. The CLI could
already declare NFC for a plugin (the iOS entitlement, the Android permission), but there was no
plugin to declare it for.

## API

`frus::nfc`, in frus-shell:

```rust
use frus::nfc::{self, NdefMessage, NdefRecord};

let mut scan = nfc::scan();
let tag = scan.next().await?;            // id, technologies, message, ndef
nfc::write(&NdefMessage::new(vec![NdefRecord::uri("https://frus.dev")])).await?;
```

- `availability()` returns `Unsupported`, `Disabled` or `Enabled`. `open_settings()` shows
  Android's switch.
- `scan()` gives an `NfcScan`. Its `next().await` answers a `Tag`:
  - `id`, with `id_hex()`;
  - `technologies`;
  - `message`, an `Option<NdefMessage>`;
  - `ndef`, an `Option<NdefInfo { writable, capacity }>`.
- `write(&message).await` writes to the next tag held to the device. Dropping the future
  cancels it.
- `NfcError` is one of `Unsupported`, `Disabled`, `PermissionDenied`, `NotNdef`, `ReadOnly`,
  `TooLarge { capacity }`, `Lost` or `Failed(why)`.
- `NdefMessage` and `NdefRecord` hold a TNF, a type, an id and a payload:
  - constructors: `text(text, lang)`, `uri(address)`, `mime(type, data)` and
    `external(domain:type, data)`;
  - readers: `as_text()` and `text_and_lang()`, `as_uri()`, `mime_type()`;
  - `to_bytes()` and `from_bytes()`, so a message can be stored or sent as it sits on a tag.

**NDEF in Rust, not in each platform.** The record format is small and exact: a header of flags,
lengths, a type, an id and a payload, with chunked records joined. One codec tested here serves
every platform:
- Android hands over the message's bytes as stored and takes bytes back to write.
- On the web, the browser's parsed records are rebuilt into NDEF records.

An address record takes the longest of the 35 abbreviated prefixes as one byte, as tag-writing
tools do. A known dump reads and writes back byte for byte. A message of no record is written as
one empty record, the format's "nothing".

**One listener for every waiter.** Several scans and one write can wait at once. The device
listens while any of them lives and stops when the last is dropped. A tag goes to every scan. A
write takes the next tag, and the scans then read the tag with the new message on it. A second
write replaces the first, and the first answers that it was replaced.

## Per platform

- **Android**: `FrusNfc.java` in the bundled dex.
  - **Reading.** It uses `NfcAdapter.enableReaderMode` with every tag kind (A, B, F, V,
    barcode) and the system's NDEF check, so the message comes read without another
    round-trip (`getCachedNdefMessage`).
  - **Tag delivery.** `onTagDiscovered` runs on a system thread. It hands the id, the
    technology list, the message bytes, whether the tag is NDEF, whether it is locked and its
    capacity to `nativeTag`.
  - **Writing.** A pending write runs right there, while the tag is held:
    - `Ndef.writeNdefMessage` on an NDEF tag;
    - `NdefFormatable.format` on a blank one;
    - `ReadOnly` or `TooLarge` before trying when the tag says so;
    - `Lost` when it leaves mid-write.
  - **Foreground.** Reader mode works only while the activity is in front, and Android turns it
    off when the activity pauses. The class therefore listens to the activity's lifecycle and
    turns reader mode back on when the activity resumes, as long as frus still listens. While it
    listens, a tag does not open the link on it in another application.
  - **Permission.** `android.permission.NFC` is a permission granted on install. It is declared
    with `nfc = "…"` in `[package.metadata.frus.permissions]`, which now knows it. The reason
    becomes iOS's `NFCReaderUsageDescription` for the day iOS reads tags.
- **The web**: Web NFC's `NDEFReader`. Chrome on Android has it, and no other browser does.
  - **How it is reached.** `web-sys` keeps `NDEFReader` behind its unstable-API flag, which every
    application would then have to build with, so it is reached through `js_sys::Reflect`.
  - **Reading.** `scan({ signal })` with an `onreading` handler. The serial number gives the id.
    Each record is rebuilt from its `recordType`: text with its encoding and language, URL,
    absolute URL, MIME, unknown, smart poster with its nested records, local and external
    types.
  - **Writing.** `write({ records }, { signal })`, from the same records taken apart.
  - **Errors.** The browser's error names map to `PermissionDenied`, `Unsupported`, `Disabled`
    and `Lost`. An abort, from a scan or write dropped, is silent.
  - **Limits.** Only NDEF tags are seen. Technologies and capacity are unknown there.
- **iOS, desktop**: `Unsupported`. iOS needs Core NFC from a Mac. No desktop OS has an NFC
  reader API that frus could rely on.

## Checked

- **NDEF unit tests:**
  - text in UTF-8 and UTF-16;
  - address prefixes, an unknown scheme included;
  - a mixed message round-tripping, with a payload over 255 bytes (a long record) and an id;
  - a tag dump read and written back;
  - chunks joined;
  - five malformed messages refused;
  - the empty message.
- **Waiter unit tests:** a scan hearing a tag and ending on failure, a write answered once, and
  every call answering `Unsupported` off Android and the web.
- **CLI:** `nfc` is declared with its reason, the `Info.plist` key and the Android permission.
- **Lint:** clippy on Windows, Linux, wasm and Android.
- **The phone (EMUI 10, API 29):** it has only the SIM's NFC (`android.hardware.nfc.uicc`), not
  a reader: `dumpsys` has no `nfc` service. So the device check covers the path without NFC:
  `availability()` answers `Unsupported` and a scan ends with it. Reading and writing a real tag,
  on Android and in Chrome, is still to be done on a device with a reader.
