# Milestone 1021: dialogs, popups and tooltips in windows of their own (#593)

## Objective

Since milestone 827 an application lists the windows it wants besides its main one, and the
shell opens and closes them to follow its state. Every such window was a window of its own:
no window could belong to another. A modeless dialog, a menu that must not be cut by its
window's edge, or a tooltip window were out of reach. An owned window stays above its owner,
is hidden and shown with it, and has no taskbar entry of its own.

## The API

The shape was agreed on the issue before any code:

```rust
Window::new("find", Msg::CloseFind)
    .title("Find")
    .kind(WindowKind::Dialog)          // Regular (default) | Dialog | Popup | Tooltip
    .owner("inspector")                // the main window when not given

Window::new("menu", Msg::CloseMenu)
    .kind(WindowKind::Popup)
    .position(240.0, 32.0)             // logical pixels from the owner's content corner
    .size(280.0, 114.0)

Window::new("confirm", Msg::Cancel)
    .title("Delete every note?")
    .kind(WindowKind::Dialog)
    .modal(true)
```

- **`WindowKind`** says what the window is to the others:

  | Kind | Frame | Takes the focus | Closes |
  |---|---|---|---|
  | `Regular` | the system's | yes | by its close button |
  | `Dialog` | the system's, close button only | yes | by its close button |
  | `Popup` | none | yes | on losing the focus, Escape, or a click elsewhere |
  | `Tooltip` | none | no | when the state stops listing it |

- **`owner(id)`** names the owning window among those listed; the main window otherwise, and
  when no listed window has that id.
- **`position(x, y)`** places an owned window from its owner's content corner. A dialog with
  no position is centred over its owner, frame included. Either way the window is moved,
  without resizing, to fit the screen; on Windows that is the work area, without the taskbar.
- **`modal(true)`** makes a dialog modal. Other kinds are never modal. It is read while the
  dialog is open, so a dialog may stop being modal without closing.

"Closes" always means the window's `on_close` message is sent: the window goes when the state
stops listing it, as every window does. A popup's light closing is the same message as a
close button.

## Alternatives weighed

- **Constructors per kind** (`Window::dialog(..)`, `Window::popup(.., at)`): more guided, but
  the kind is fixed at construction and the builder methods would be split across types. The
  single builder with `kind` composes with everything `Window` already had.
- **A popup that stays open until the state closes it**: the application would have to watch
  focus and clicks itself. Every desktop menu closes lightly, so the shell does it.
- **Modeless only**: what the issue asked. Modal dialogs were then asked for and added, since
  the shell already sees every event of every window.

## How the shell does it

`open_window` (in `crates/frus-shell/src/app/windows.rs`) finds the owner (the named window,
or the main one) before the window is made, then:

- **Windows**: the owner's HWND is the system's owner window (`with_owner_window`), and the
  window has no taskbar entry (`with_skip_taskbar`). A popup or a tooltip has no frame and is
  not resizable; a tooltip is made inactive; a dialog keeps only its close button.
- **X11**: the window states its type (`_NET_WM_WINDOW_TYPE_DIALOG`, `_POPUP_MENU`,
  `_TOOLTIP`), and a tooltip is override-redirect, placed without the window manager. winit
  does not set `WM_TRANSIENT_FOR`, so the shell sets it on a connection of its own (x11rb,
  already in the tree through winit), with a round trip before the window is shown: without
  it, winit's map, on its own connection, could reach the window manager first, and the
  popup then went unowned.
- **Wayland**: the toolkit (winit 0.30) has no way to state a parent or ask for an
  `xdg_popup`, and no window may ask for a position. A popup or a tooltip there is a
  frameless window of its own, placed by the compositor. This is documented on `WindowKind`.
- **macOS** is left to #60.

The window is placed once it is made and still hidden, so its real outer size (its frame
included) is known: `owned_placement` (pure, tested) works out the corner and `place_owned`
moves it. An owned window gets no minimum size unless it asks for one; a regular one still
takes the main window's minimum.

**Modal.** The shell blocks the owner itself, the same way on every platform: while a modal
dialog is open over a window, that window's pointer, wheel, touch, gesture, key, IME and
file-drop events are dropped. A press on it, or the owner gaining the focus, brings the
dialog to the front. An assistive technology's actions on the owner are dropped too, and
bring the dialog forward.

**Light closing.** A popup notes when it first has the focus; losing it after that, or
Escape, sends its close message once.

## Checked on Windows

The `notes` example's bar has Find (a modeless dialog) and More (a popup menu). Its row
"Delete every note…" opens a modal dialog. Driven with UI Automation and real mouse and key
input:

- the menu opens under its button, owned by the main window (`GW_OWNER`), with the
  tool-window style (no taskbar entry), in front with the focus, at the size it asked for;
- Escape closes it, and so does a click on the main window;
- the Find dialog is owned and centred to the pixel over the main window, and the main window
  still answers beside it;
- the modal dialog is owned and in front. A real click on the main window's More opens
  nothing and keeps the dialog in front. An assistive click on a list row's Delete deletes
  nothing. After Cancel the main window answers again;
- the menu opens under its button, inside the main window, its right edge on the window's;
- with the main window against the screen's right edge, a menu placed past it stops at the
  screen's edge.

## Checked on Linux (X11, WSLg)

Driven with xdotool and read with xprop:

- the menu is a `_NET_WM_WINDOW_TYPE_POPUP_MENU` window with `WM_TRANSIENT_FOR` the main
  window, and it shows under the bar's More button, inside the main window;
- the Find dialog is a `_NET_WM_WINDOW_TYPE_DIALOG` window with `WM_TRANSIENT_FOR` the main
  window, centred over it.

The light closing and the modal blocking were not driven there: under WSLg the keyboard focus
is the Windows desktop's, which synthetic X11 input does not move. Both are the shell's own
code, the same on every platform, and checked on Windows.

## Tests

- `window.rs`: the kinds' frame, focus and light closing; `map` keeps kind, owner, position
  and modality; placement from the owner's corner in physical pixels, a window kept on its
  screen, a dialog centred over its owner.
- `frus-examples/notes/tests/notebook_test.rs`: Find filters the list; the Find dialog, the
  menu and the modal dialog are listed with their kind, position and modality; the menu's
  row closes it and opens the modal dialog.
