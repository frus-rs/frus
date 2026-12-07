# Milestone 910 — The text magnifier

## Analysis

On a phone, the finger dragging a selection handle covers the very letters it is choosing
between. Android and iOS both answer this with a magnifier: a small lens above the finger showing
the line under it, enlarged. frus had handles (J568 onwards) and no lens, the gap the stability
audit named as T-51.

## Technical decisions

- **Drawn from the frame itself.** The lens is a layer holding the frame's own primitives again,
  under a transform that sends the point shown to the lens's centre and enlarges everything about
  it, clipped to the lens's rounded shape. A transformed layer's clip is on the surface, so the
  lens's rectangle is the clip as it is. Nothing new is needed from the renderer, and the lens
  cannot disagree with what is on screen: it is the same primitives. Under it, the theme's
  background fills the lens, for a page that painted nothing there.

- **Placed by the reference's rule** (`place_magnifier`, pure): centred across on the finger
  but not past the text's bounds; its bottom edge a fixed gap above the middle of the line the
  dragged end is on; moved onto the surface when the line is near its top. The point shown is that
  line, kept far enough inside the text that the lens shows only text, or the text's middle when
  the text is narrower than that.

- **Two looks.** Android's: a 77.37 × 37.9 pill, radius 40, enlarging by 1.25, 22 above the
  line, a faint grey film and a soft offset shadow. iOS's: 80 × 47.5, 26 above the line, at the
  text's own size, ringed 2 px in the primary colour. The platform picks; every value is a field
  of `MagnifierStyle`.

- **Themed.** `TextSelectionTheme::magnifier` (`MagnifierTheme`): `enabled` (unset: Android and
  iOS only) and `style` (unset: the platform's look). A finger only: a mouse dragging a selection
  shows none, as on the desktop.

- **The shell paints it** over the frame while a `Drag::SelectionHandle` or
  `Drag::RegionHandle` is held by a finger, the way a lifted item's ghost is painted, and in the
  inspector's frame too. When the handle is let go the drag ends and the next frame has no lens.

## Tests

- Placement: centred on the finger above the line; held within the text; moved down at the top
  of the surface; a narrow field shown from its middle.
- The platform's look and whether it shows; a theme turning it off.
- The paint: the page's primitives in a layer clipped to the lens with a rounded clip, the point
  shown landing on the lens's centre and a point ten pixels beside it landing 12.5 away; the ring
  in the primary colour when unset.
- Through the shell's test driver: a field's handle and a selection area's handle each show the
  lens above their line while a finger moves them, none on a desktop theme or one that turned it
  off, and none once let go.

## What is left

- **A look on a phone.** The lens is checked through the scene and the shell's test driver;
  the phone was not connected when this was written, so the rendered pixels are still owed.
- The lens moves to a new line at once; the reference slides it there over 70 ms.
- iOS's lens is not shown when the caret alone is dragged, since frus has no caret drag yet.
