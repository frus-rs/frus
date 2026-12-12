# Milestone 946 — The web bridge, read and driven through the platform's accessibility API

## Objective

Milestone 845 checked the web accessibility bridge through Chromium's computed accessibility
tree, read over the DevTools protocol in a headless browser. A screen reader on Windows does not
read that tree: it reads UI Automation, the tree the browser builds for the operating system, from
a real window. This milestone drove a frus application in a headed browser through UI Automation,
the layer Narrator (and NVDA, through its UIA support) reads and acts on.

No code changed: everything the reader needs was already there.

## How

The `notes` example (milestone 944) built for the web, served locally and opened in Microsoft
Edge 159 with its own throwaway profile and `--force-renderer-accessibility`. A PowerShell script
found the window by its process, then used only UI Automation: it read the document's elements,
invoked buttons through `InvokePattern`, moved the focus with `SetFocus` and wrote text through
`ValuePattern`, as an assistive technology does. No mouse or keyboard event was sent.

## What UI Automation gives

The list page:

```
Group   'Notes'
Text    'Notes'
Text    'A note opens in place of the list: this platform has one surface.'
Text    'Groceries'
Text    'Rice'
Button  'Open'
Button  'Delete'
...
Button  'New note'
```

and, after `Invoke` on the first `Open`, the editor:

```
Button  'Back'
Text    'Groceries'
Edit    'Title'
Edit    'Note'
```

- Every text, heading and button is there, named, in reading order, and each has a bounding
  rectangle on the screen where it is drawn: a reader's highlight and touch exploration land on
  the right place.
- `Invoke` on `Open` opened the note; `Invoke` on `Back` returned to the list.
- The fields are `Edit` elements named by their labels.

## Typing into a field

A reader types into a field by moving the focus to it and letting the keyboard (or dictation)
write into what holds the focus. `SetFocus` on the bridge's `Title` field moved the focus to the
shell's own text input (milestone 711), itself an `Edit` named `Title`. Writing `Market` into it
through `ValuePattern` renamed the note: the editor's app bar followed, and back on the list
the note was listed as `Market`.

## A limit kept

`ValuePattern.SetValue` sent to the bridge's field itself, without moving the focus first, is
not applied: the bridge's field is a `role="textbox"` element mirroring the text, not the text
input, and the frame after redraws it from the application. A screen reader types into the
focused element, so this is not a path it takes; a tool that writes values without focusing
first would need the bridge's field to forward the value to the application.

## Checked

- The list, the editor, `Invoke`, the focus hand-over and the write, as above.
- The browser processes the script started were all gone after it closed the window.
