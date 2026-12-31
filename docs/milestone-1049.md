# Milestone 1049: HEIC pictures on Linux

Android, Windows and Safari read the HEIC of an iPhone since milestone 1044. Linux gave an error.

## What changed

- With the `images` feature, a HEIC is read by the system's **libheif**, looked for when the first
  one is met. It must have its HEVC decoder, which Debian and Ubuntu put in a package of its own,
  `libheif-plugin-libde265`.
- A phone writes its photographs in Display P3. They are brought to sRGB, from the ICC profile or
  from the primaries the file names. Taken as they are, they would be dull.
- Without the library or its decoder, the error names the packages to install, and the log says which
  of the two is missing.
- A HEIC the system opens but cannot decode is said to be damaged, on every platform, and no longer
  to be of a kind frus does not read.

## Decisions

- **Opened at run time, never linked or shipped.** libheif is under the LGPL and HEVC is covered by
  patents. An application starts without it, and carries nothing of it.
- **libheif turns the picture**, as Windows does: only Android's is turned by frus.
- **`moxcms` for the colours.** It was already compiled, for the `image` crate.

## How it was checked

Two small files made for the tests: one held a quarter clockwise, one in Display P3. Under Ubuntu
24.04 with libheif 1.17.6, without then with the decoder; CI does the same.

## Not done

- A photograph straight from an iPhone has not been tried.
- libheif without its HEVC decoder, on a system whose GStreamer has one, is still an error.
- A HEIC in HDR is brought to 8 bits by libheif, without tone mapping.
