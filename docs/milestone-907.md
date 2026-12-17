# Milestone 907 — Picking files and photos on every platform

Audit item T-37: `FileDialog` was desktop-only. A phone application that let the person attach
a document or choose a profile picture had nothing to call, and neither had a page.

## API

`FilePicker` (feature `file-picker`), in the shell and the facade:

- Builders: `images()`, `videos()`, `media()`, `extensions(&["pdf", "csv"])`, `multiple()`,
  `title(..)`.
- `pick().await` → `Result<Vec<PickedFile>, PickError>`. The person cancelling is an empty list,
  not an error.
- `PickedFile`: `name()`, `size()`, `mime_type()`, `path()` (the desktops) or `uri()` (Android),
  `read().await` for the bytes, and `save_to(path).await` to copy without holding the file in
  memory.
- `PickError`: `Unsupported`, `Busy` (a picker is already open), `Failed(why)`.

It is `async` everywhere because two of the three platforms only answer later: Android through
an activity result, the web through an event. The desktop's blocking dialog runs on a thread
made for waiting, so the call reads the same in an `async` handler on every platform. The
existing `FileDialog` stays as it was for what only a desktop does (folders, saving).

## Platforms

- **Android**: `FrusPicker.java`, in a dex of its own (8.6 KB, `scripts/build-picker-dex.sh`),
  compiled in with the feature and loaded with the first picker.
  - A NativeActivity cannot override `onActivityResult`. A fragment with no view starts the
    intent and takes the answer, as the "process text" actions do (milestone 829), with the
    same guard against the activity restoring a fragment its class loader cannot see.
  - The intent is `ACTION_OPEN_DOCUMENT` (openable, with the kinds' types or the extensions'
    types from `MimeTypeMap`). For pictures and videos from Android 13 it is the photo picker,
    `ACTION_PICK_IMAGES`.
  - Neither needs a storage permission. The answer is read from the clip data or the data, with
    `OpenableColumns` for the name and size and the resolver for the type.
  - `read` and `save_to` stream from `ContentResolver.openInputStream`.
- **The web**: a file input made for the call, given `accept` and `multiple`, and clicked. Its
  `change` event says files were chosen and its `cancel` event says none were. A file is the
  browser's `File`, read with `arrayBuffer()`.
- **The desktops**: `FileDialog` with the kind turned into an extension filter, shown through
  `blocking::unblock`. The type comes from the extension.
- **iOS**: `PickError::Unsupported` for now.

## Checked

- **Phone** (Huawei, Android 10, through a probe in Dio Lab): `images().multiple()` opened the
  system's picker on recent images. Two were chosen and came back with:
  - their names, sizes (1 287 715 and 146 494 bytes) and `image/png`;
  - their `content://` addresses;
  - `read()` returning every byte, with the PNG signature first;
  - `save_to` writing the same length into the application's folder.

  A second picker, for `pdf` and `txt`, was cancelled with Back and answered an empty list.
- **The web**: compiled and linted only. A real browser pick needs a person or a driven file
  chooser.
- **The desktops**: the dialog is milestone 698's, unchanged. Unit tests cover the kinds'
  extensions, the `accept` text and the types.

## Alternatives weighed

- **Extending `FileDialog` to the phones.** Its calls block and answer paths. Neither is
  possible on Android or the web without lying about one or the other, so a second, `async`
  type with readable files was added rather than bending the first.
- **Copying every picked file into the application's cache straight away**, so that a path
  could be returned everywhere. That would cost time and storage for files only shown or
  uploaded. `save_to` lets the application copy what it keeps.
- **`ACTION_GET_CONTENT`** instead of `ACTION_OPEN_DOCUMENT`. It hands out addresses only
  readable for a while. `OPEN_DOCUMENT` is the one the system recommends for opening a file the
  application reads now.
