# Milestone 1026: sharing on a desktop without a share sheet

`Share::show` answered `Unsupported` on Linux, whose desktops have no share sheet an application
can ask for. Windows and macOS already fell back on the clipboard when theirs could not be shown;
Linux now does the same, and answers `ShareOutcome::CopiedToClipboard`.

## Files

The fallback copied only the text: with files alone it answered `Unsupported`, and with a text and
files it dropped the files without a word. A clipboard holds text or a list of files, not both, so
on the three desktops:

- with files, the files are copied, to paste in a folder, a message or a mail;
- without, the text and the link, as before.

The other way considered on Linux, composing a mail through the desktop portal, takes both, but
it is one application chosen for the person, not a share.

## Tests

`the_clipboard_takes_the_files_or_the_text` copies a text and a link, then a file whose name has a
space and an accent, and reads each back. It takes the clipboard, so it is run by hand: it passes
in WSL (X11). It was not run on Windows, where it would replace the person's own clipboard, nor on
macOS.
