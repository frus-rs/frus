# Milestone 1064: the wheel, kept by a widget

A map or a scene zooms with the mouse wheel. No widget of an application could hear it: the wheel zoomed an
`InteractiveViewer` or scrolled the area under the pointer, and nothing else was asked.

## What changed

- `Listener::on_wheel` hears the wheel and a touchpad's scroll: the distance, the place in the listener, whether it is
  precise, and the modifier keys. It answers with a `WheelAnswer`: `Pass`, `PassWith`, `Keep` or `KeepWith`.
- `KeyModifiers`, the modifier keys held, with `primary()` for the platform's own.
- A list with Shift held: the axes are only exchanged when the wheel says nothing sideways. macOS exchanges them itself,
  and doing it again left nothing.

## Decisions

- **On `Listener`**, as in the reference, beside the pointer's other raw events. They cannot be kept, so the wheel is not
  one more kind of them but has a function of its own.
- **The innermost that wants it wins.** A scroll area inside the listener, or drawn over it, comes before it when it has
  something to scroll. That is the rule a scroll area inside another already follows. Each listener notes how many scroll
  areas and viewports were walked before it, so those counted later are inside it or over it. The paint cache, and a
  pinned header drawn over its section, move these counts along.
- **Keeping without a message** is an answer too: a GPU pass that reads its camera by itself needs no widget built.
- **Positive is down and right**, as in browsers and the reference, and not winit's direction.
- **Shift is not acted on** before the listener is asked: what it means is the listener's choice.

## How it was checked

- `listener::tests`: who is asked, and in which order, at one place; a list inside; a pinned header over its section.
- `listener_tests` of the shell: a page that scrolls around a listener that keeps the wheel with Control held, with a
  list that scrolls, one that has nothing to scroll and a viewport that zooms inside it. With and without the paint cache.
- In a browser (Edge, headless): a turn of the wheel over the canvas reaches the listener with its place and distance.

## Not done

- A touchpad scroll that began on the page goes to a listener as soon as it comes under the pointer.
- Two-finger pinches: they are still heard nowhere.
