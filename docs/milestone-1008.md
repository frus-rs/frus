# Milestone 1008: Alt-key mnemonics in a menu bar

Issue #602: a desktop menu could show a shortcut, but not a mnemonic. With a mnemonic,
`&File` underlines the F, Alt+F opens the menu, and a letter chooses a row while the menu
is open. Windows and Linux users, and people who use only the keyboard, expect it.

## The API

- **A label marks its letter with `&`**, as the reference's menus and desktop toolkits
  write it:
  - `SubmenuButton::new("&File")`, `MenuItem::new("Save &as…", ..)`;
  - `&&` is an ampersand;
  - the first marked letter counts.
- **`MenuBar::mnemonics(MnemonicVisibility)`** says when the letters are underlined:
  - `WhileAlt`, the default;
  - `Always`;
  - `Never`. The keys still work.
- **`strip_mnemonic_markers(label)`** gives a label as it is shown.

It works the same in a `WindowMenuBar`, which holds a `MenuBar`.

## The keys

- **Alt and a menu's letter** open that menu, wherever the focus is in the window. The
  `MenuBar` hands its letters to the frame through a new widget hook,
  `Widget::alt_mnemonics`. The frame keeps them in the same shortcut scopes as the other
  bindings, so a cached subtree replays them. Two rules apply:
  - they are asked last, so an application's own binding on the same keys wins;
  - Ctrl+Alt is not Alt, because it is AltGr on Windows.
- **A letter on a row of an open menu**, with Alt or without, chooses the row it marks. A
  row that opens a submenu opens it. Each row hands the frame the letters of its menu
  through `on_row_key`. That hook is asked even while a row has the focus, where a bare
  letter would otherwise be typing.

## The underline

The shell tells the widgets when Alt alone is held. Each word and row draws a line under
its letter at the font's baseline, as wide as the letter.

The interface is built again when Alt is pressed or let go, but only once a mnemonic has
been built. An application without mnemonics pays nothing for Alt.

## Apple keyboards

An Apple keyboard has no mnemonics, and the reference leaves them out there too. On one:

- the markers are taken out of the labels;
- nothing is underlined;
- nothing is bound.

## Not covered

- **Alt pressed and let go on its own** (or F10) does not move the focus to the bar, as
  Windows does.
- **Letters stay underlined only while Alt is held** in an open menu. Windows keeps them
  underlined once a menu is opened from the keyboard.
- **The other menus.** Context menus, `PopupMenuButton` and `MenuAnchor` show an `&` as
  written. Mnemonics are a menu bar's.
- **An `&` before a space or at the end** is kept as written. The reference drops it. This
  way a label such as "Save & close" reads as it did before.
