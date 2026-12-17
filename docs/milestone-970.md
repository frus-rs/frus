# Milestone 970 — the demo's task list with Narrator on the web (#18)

Milestones 564, 845 and 946 checked the web accessibility bridge through the trees a screen
reader reads: Chromium's computed accessibility tree, then UI Automation from a real window.
#18 asks for more: the task list operated without sight, with a real screen reader. This
milestone did that with Narrator.

No code changed.

## How

- The demo built for the web (`web-release`, `wasm-bindgen` 0.2.127) and served locally.
- Opened in Microsoft Edge with a throwaway profile, then Narrator started.
- Only the keyboard: `Tab`, `Shift+Tab`, typing, `Enter` and `Space`, sent to Edge's window
  only. The driver refused to send a key whenever that window was not in front.
- What Narrator said was read back from its speech recap (`Narrator+Alt+X`). The page was in
  French, so Narrator's own words are French.

## What Narrator said

Going through the page with `Tab`: every control in order, each with its name and role. The
app bar, then the field `New task`, `Add`, then the three filters as toggle buttons with their
state.

Typing `Buy bread` into `New task`, then `Enter`:

```
Buy bread added
```

Then `Tab` to the new row and `Space` on its checkbox, three times:

```
frus — Todo région, Add, Bouton,
Toutes, bouton d'activation/de désactivation, activé,
Actives, bouton d'activation/de désactivation, désactivé,
Terminées, bouton d'activation/de désactivation, désactivé,
Buy bread case à cocher désactivé,
Delete task, Bouton,
Buy bread case à cocher désactivé,
activé
désactivé
activé
```

So #18's three criteria hold:
- the buttons say what they do (`Add`, `Delete task`);
- the checkbox says its task and its state, and the new state each time it is toggled;
- the task added is announced.

UI Automation agreed at each step: the focused element was `CheckBox 'Buy bread'`, with
`ToggleState` following each `Space`.

## Seen, not chased

- After `Buy bread added`, Narrator also said `added` on its own once.
- The bridge writes the live region once per new announcement (`a11y_web.rs`: only when the
  text changes).
- A plain HTML page with the same live region, set the same way, could not be compared: it
  stayed blank in that Edge window. Whether the repeat is Edge's or Narrator's is left open.
- It does not lose the announcement: the full sentence comes first.

## Not covered

- NVDA and JAWS were not tried. They read the same UI Automation and computed trees as
  milestones 845 and 946.
- VoiceOver on the web needs a Mac.
