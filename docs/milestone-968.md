# Milestone 968 — `frus::embed_asset!`

Audit item T-105, the last of the typed environment configuration. Images, SVG, Lottie files
and clips were embedded with `include_bytes!`: in the binary exactly as on disk, their headers,
text and pixels there for anyone who unzips the package, and their paths taken from the source
file that names them rather than from the crate, as assets are named everywhere else.

## Objective

`frus::embed_asset!("assets/logo.png")` and `embed_asset!("assets/logo.png", obfuscate)`: the
bytes compiled in, optionally encrypted and decrypted lazily, usable directly by the widgets
that show bytes. The same "obfuscation, not secrecy" note, and guidance on size.

## What was done

- **One type the widgets already take.** `Image::memory`, `SvgPicture::memory`,
  `Lottie::memory`, `VideoPlayerController::asset` and `AudioPlayer::asset` all take a
  `&'static [u8]`, and the image, SVG and Lottie stores key it by address. `embed_asset!`
  evaluates to one, so no constructor was added: the existing ones are the constructors, and an
  obfuscated asset, decrypted once into a `static` cell, keeps one address, so it is decoded or
  parsed once per process like any embedded file (tested for images and SVG).
- **The path** is taken from `CARGO_MANIFEST_DIR`, the crate's root; an absolute path stays as
  it is; a path that is not a file is a compile error naming where it looked. The existing
  `asset!` (an `Image` from a path relative to the source file) is unchanged.
- **Plain** is `include_bytes!` of the resolved path, as a `&'static [u8]`.
- **Obfuscated**: the macro reads the file and emits `obfuscate::reveal_bytes_block`, the bytes
  XORed with `obfuscated!`'s splitmix64 keystream (per-build key in four parts, `black_box`
  against folding, `FRUS_OBFUSCATION_SEED` to pin it), as a byte-string literal, decrypted into
  a `OnceLock<Vec<u8>>` on first use. In front of it, `const _: &[u8] = include_bytes!(path);`
  makes cargo build again when the file changes; an unused constant is evaluated at compile
  time and not kept, which the artifact check below proves.
- **`obfuscated!` shares the decode.** `reveal_block` and `reveal_bytes_block` both use one
  `decode` expression; the string form now writes its cipher as a byte string, not an array of
  `u8` literals.
- **Size guidance** in the macro's docs and the style and hardening guides: every embedded byte
  is a byte of every download, an obfuscated file is held twice while the program runs (cipher
  and decrypted copy) and decrypted in one pass on first use; embed icons, logos and short
  clips, fetch or ship beside the program anything large. A proc macro cannot warn on stable,
  so there is no size warning.
- **Video** is said to be a case of its own: `VideoPlayerController::asset` writes its bytes,
  decrypted, to the cache folder for the platform player (a `blob:` on the Web), so an
  obfuscated clip is hidden in the package, not on a device that has played it.

## Tests

- `embed.rs`: paths from the crate's root, absolute paths kept; the obfuscated expansion keeps
  `include_bytes!` for tracking and none of the file's text; a missing file and a wrong second
  argument are errors.
- `tests/embed.rs`: plain and obfuscated equal `include_bytes!` (text and the launcher PNG),
  and one call site gives the same address every time.
- `frus-widgets`: `an_embedded_asset_is_a_picture_obfuscated_or_not` (the 48-pixel launcher
  icon decodes at its size, plain and obfuscated) and `an_obfuscated_embedded_asset_is_a_picture`
  (an SVG takes its size and is parsed once).
- `scripts/strings-hardening-check.sh`: an SVG whose text is the sentinel URL in a probe's
  `assets/`, embedded plain and with `obfuscate`, release with fat LTO: present in the plain
  desktop executable and `.wasm`, absent with its chunks from the obfuscated ones (PASS on
  Windows), along with the earlier probes, `obfuscated!`'s included after the shared decode.

## Left

Nothing of the typed environment configuration (T-100 to T-105: J964 to J968).
