# Milestone 1054: HDR pictures in sRGB

An AVIF or a HEIC may be written in PQ or HLG, whose values stand for light well past a page's white. Read
as sRGB, such a picture came out grey and flat.

## What changed

- `frus-image` brings them to sRGB: AVIF everywhere it is read, and HEIC on Linux, by GStreamer or by
  libheif. The transfer is the file's or, when it does not say, the stream's.
- `hdr_to_srgb` does it for pixels a system's decoder left as they were, and `HevcPicture::transfer` says
  what the stream told the decoder.

## Decisions

- **White is 203 candelas**, as ITU-R BT.2408 has it. Up to 60 % of it, light is kept as it is, so a face
  looks as it does in an ordinary photograph. What is brighter, up to 10,000 candelas, is held in the rest.
- **The three colours are held together**, by the brightest: a sunset stays orange, where one curve for each
  would turn it yellow, then white.
- **Colours are brought from BT.2020 or Display P3** at the same time. What sRGB does not have is cut.
- **The screen stays an ordinary one.** Showing more than white on an HDR screen is another matter.

## How it was checked

The curves against the values the standards give; greys that stay grey and in order; ten-bit AVIF and
HEIC pictures whose file says PQ, by GStreamer and by libheif with its decoder.

## Not done

- Android and Windows read a HEIC by themselves, and what they make of an HDR one has not been tried.
- An iPhone's or a recent Android phone's HDR photograph is an ordinary picture with a map of its
  highlights beside it. It is shown as the ordinary one, and the map is not read.
- HEIC on Linux is brought to 8 bits before the conversion, which may show steps in a dark sky.
