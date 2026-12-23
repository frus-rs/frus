# Milestone 996: the Apple-style expansion tile

Issue #598, last part. `ExpansionTile` draws the Material expandable row: a list tile with a
grey chevron that flips between pointing right and pointing down. On Apple's platforms the
row is a plain list row, and the only sign that it opens is a small blue chevron at its end,
which turns a quarter as the content opens under it. This milestone adds that row, ported
from the reference's `CupertinoExpansionTile` (`cupertino/expansion_tile.dart`).

## The API

```rust
CupertinoExpansionTile::new(Text::new("Network"), model.network_open, Msg::ToggleNetwork)
    .child(rows)
    .transition_mode(ExpansionTileTransitionMode::Scroll)
```

- **Controlled.** Like `ExpansionTile`, the tile is told whether it is open and sends a
  message asking to change. The application can then make a column of tiles an accordion.
- **`child`** is what the tile shows when it is open, often a `CupertinoListSection`.
- **`ExpansionTileTransitionMode`**:
  - `Fade`, the default, fades the body in and out while the room for it opens and closes.
  - `Scroll` keeps the body opaque and uncovers it from its middle as the room grows, so it
    seems to come out from under the header.

## The look

- **The header** is a `CupertinoListTile` with the title. It does not darken while pressed:
  the reference sets its pressed colour to transparent, and the turning chevron is the
  feedback.
- **The chevron** is blue (`CupertinoColors::ACTIVE_BLUE`) and centred in a square at the end
  of the row. It turns a quarter clockwise over 250 ms, ease-in-out: along the row when the
  tile is shut, down when it is open.
- **The body** is built on `AnimatedCrossFade`. It moves between nothing and the body over the
  same 250 ms and the same curve. What of the body runs past the room is cut.
  - The body is kept while the tile is shut, faded out in a room of no height. That way it
    can be seen on its way out when the tile closes.
  - In `Scroll` mode the body's fade is a step: at the start when it opens, at the end when
    it closes. It stays opaque while the room moves.

## Where it differs from the reference

- **The fade happens inside the room.** In `Fade` mode the reference draws the whole body
  in an overlay below the header while the room opens, so the body covers the rows under the
  tile for a quarter second. Here the body fades inside the growing room. It is cut at the
  room's edge and never covers what follows.
- **The chevron is the bundled one.** The reference draws a 15-point glyph from its own icon
  font, with a heavy weight. The bundled chevron fills less of its square, so it is drawn at
  20 points, which makes its stroke about as tall: ten points.
- **No expanded or collapsed hint for screen readers.** The header reads as a button with
  the title. The reference adds a platform hint ("expanded", "collapsed") on iOS and macOS.

## Checks

- Goldens on an iOS platform, 390 × 360, two tiles in an inset grouped list:
  - `cupertino_expansion_tile_shut`;
  - `cupertino_expansion_tile_open`;
  - `cupertino_expansion_tile_dark`.
- Unit tests:
  - the body is kept open or shut;
  - a scrolling body stays opaque while it moves.
