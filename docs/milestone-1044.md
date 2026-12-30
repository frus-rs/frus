# Milestone 1044: HEIC photographs, read by the system

An iPhone and some Android phones write their photographs as HEIC. frus refused them by name
everywhere: neither shown, nor made smaller, nor sent by the messenger.

## Decisions

- **No decoder of our own.** HEVC, the compression inside, is covered by patents, and the free
  decoders are under the LGPL. The system often has one, already paid for.
- **One place to ask**: `frus_image::set_system_decoder`. `Image`, its size, `ImageReduction` and
  the frames of a picture all go through it, and none of them changed.
- **Only what this build does not read** goes there: a HEIC, and an AVIF without the `avif`
  feature. A GIF without its feature is still an error that names the feature, on every platform.
- **Android**: `BitmapFactory`, from Android 9. It is asked for half, a quarter or an eighth of the
  picture when that is enough, and for sRGB.
- **Windows**: the Windows Imaging Component, with Microsoft's HEIF and HEVC extensions. Without
  them the error is the one there was.
- **Upright.** The turn is in the picture's own description. Windows applies it; `BitmapFactory`
  ignores it, and gave every photograph taken upright lying on its side. `SystemDecoder::upright`
  says which one it is, and frus turns the rest. It already read this description, for the AVIF:
  that reader is now `heif.rs`, which both use, with or without the `avif` feature.

## A picture that came while a frame was drawn

The trial showed an empty place where the photograph should be, until the screen was touched. This
was not about HEIC. The shell draws as long as pictures are in flight, and builds again when one has
landed; one that landed **during** a frame was no longer in flight at its end, and nobody looked
whether one had landed since. No frame followed. A slow frame makes it likely, and the same held for
the work a component starts. The shell now asks both, and a landing is counted before it is seen.

## Checked

On an Android 14 emulator: a small HEIC and one of 12 megapixels, both held a quarter clockwise,
made smaller upright and with their colours, and the large one shown. On Windows: the small one, made
smaller, by a test. On both, a file cut short is refused with a message. No photograph from a real
phone was tried.

## Not done

Linux, macOS and iOS. A browser reads one only in `ImageReduction`, and where it knows how
(Safari).
