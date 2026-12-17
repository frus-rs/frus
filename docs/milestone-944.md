# Milestone 944: an example with more windows than one

Audit item T-90: issue #218 ("exactly one window") was built on the desktop by milestone 827,
but no example showed it; only the internal demo opened a second window. The task was a
desktop example, so that the issue could be closed or narrowed to macOS's part.

## What changed

- **`frus-examples/notes`**, a project in the examples' common layout. A notebook's notes
  each open in a window of their own:
  - `common/notebook.rs` keeps the notes and which are open, shared by every window. Its
    `windows()` turns the open notes into `Window`s, titled with each note's title, whose
    close button closes the note.
  - `lib.rs` hands `windows()` to `FrusApp::windows`, and builds each window from its id
    (`note-3`) with `FrusApp::window_view`.
  - A note's window edits it; each keystroke goes to the notebook, so the main window's list
    and the window's own title follow as the person types.
  - On a phone or in a browser (one surface) a note opens in place of the list, with a way
    back.
  - 11 tests in `tests/` check the windows the notebook asks for, with no window opened.
- **`frus::Window`**: the facade did not export it, so an application depending on `frus`
  alone, as every example does, could not declare a window, though `FrusApp::windows` takes
  them. It does now, guarded by `crates/frus/tests/shell_exports.rs`.

## Checked

- On Windows, the example driven through UI Automation (Invoke on its buttons, no mouse):
  - Opening two notes opened two windows, titled "Groceries" and "Ideas".
  - Setting the first window's title field to "Market" retitled that window, and the main
    window's list showed "Market".
  - A window's Close button closed it, and so did the title bar's close. The application
    stayed running with its main window.
- On the test phone (Android 10), the one-surface path:
  - The list says a note opens in place, and its buttons say "Open".
  - "Open" on Groceries showed its editor in place of the list.
  - Typing in the title field changed the app bar's title as it was typed.
  - The back arrow brought the list back, showing the new title.
- The example's clippy on Linux and wasm, and its tests; frus's clippy and the new test; fmt.

## Not done

- The system's Back key on a phone leaves the application instead of closing the note in
  place. An application without a router has no way to take Back: frus has no widget that
  intercepts it, as the reference's `PopScope` does. That is a framework gap of its own; the
  example shows a back arrow.
- Closing #218 or narrowing it to macOS, which needs a Mac to check: an issue on GitHub,
  left to the maintainers.
