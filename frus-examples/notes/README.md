# notes

More windows than one: a notebook whose notes each open in a window of their own on the
desktop. On a phone or in a browser, which have one surface, a note opens in place of the
list.

## Run it

```sh
frus run                        # desktop: Windows, macOS, Linux
frus run -d android             # Android: a note opens in place of the list
frus test                       # the notebook's rules, with no window
```

Open two notes, then type a new title in one of their windows: the window's title and the
list in the main window follow as you type. Close a note's window with its Close button or
the title bar's: either way the note leaves the open list.

## What to read

| File | What it shows |
|---|---|
| `src/common/notebook.rs` | the notes and which are open, shared by every window; `windows()` turns the open notes into windows |
| `src/lib.rs` | `FrusApp::windows` and `FrusApp::window_view`: the list of windows and what each shows |
| `src/features/notes/pages/notespage.rs` | the main window: the list, and the note in place where there is one surface |
| `src/features/notes/pages/notewindow.rs` | a note's window |
| `src/features/notes/widgets/note_editor.rs` | the editor both use; each keystroke goes to the notebook |

## The ideas

- **Windows are state.** The application never opens or closes a window itself. It says
  which windows it wants (`FrusApp::windows`), the shell asks after every change, and opens
  the windows newly listed, closes the ones no longer listed, and retitles the ones whose
  title changed.
- **A window's close button sends a message; the state decides.** Here it closes the note. A
  document with unsaved changes could ask first and stay open.
- **A window is known by its id.** `note-3` is note 3's window, from one list to the next.
  `FrusApp::window_view` is asked to build the window by that id. Ids are never reused, so a
  window cannot start showing another note.
- **One state, every window.** The notebook is shared: a change made in a note's window
  rebuilds the main window too. Each window keeps its own focus, scroll and text fields.
- **Back closes the note, not the application.** Where a note opens in place of the list, a
  `PopScope` that refuses the pop turns the system's Back into closing the note.
- **Rules are plain Rust.** `tests/notebook_test.rs` checks the windows the notebook asks
  for, with no window opened.

## Web

```sh
frus run -d web          # build, serve on http://localhost:8080 and open the browser
frus build web           # release: the application into web/pkg/, the site to deploy in target/frus-web/<package>/
```

A browser tab is one surface: notes open in place of the list there, as on a phone.
