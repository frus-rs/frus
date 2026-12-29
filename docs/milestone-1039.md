# Milestone 1039: a phone's video stands up

Four defects of frus found by using the messenger example (J1037) on Android.

## A video filmed upright was played lying down

A phone films upright by storing the pictures lying down and writing in the file how to turn
them. Android's `MediaPlayer` reads this, gives the size once turned, and turns the pictures in the
surface it draws into, by a transform that comes with each of them. frus reads the surface through
an image reader, which hands the pictures without their transform: they were drawn as stored.

`FrusVideo` now reads the turn from the file (`MediaExtractor`), on a thread of its own since the
source may be an address, and the clip's texture turns its pictures. The clip is said to be open
once both are known; a source too slow to say how it is turned is waited for one second, and is
turned when it does.

The other platforms already did it: Media Foundation and the browsers by themselves, GStreamer by
the `videoflip` frus puts in its player. Windows and Linux have a test of it now, with the demo's
clip marked as turned.

## The first picture before it plays

On Android, a clip that was open and not yet playing was a black box: `MediaPlayer` draws nothing
before it plays. The player is now sent to the clip's beginning as soon as it has a surface, and
shows the picture it finds there, as on the other platforms. A clip already told to play or to go
somewhere is left alone, and so is a live stream.

## The status bar over a black app bar

An `AppBar` given a dark background in a light theme kept the theme's dark clock and battery over
it: they could not be seen. The bar now asks for icons that are read on its own colour, as the
reference's does. It says so of an opaque colour only, and an `AnnotatedRegion` in the bar still has
the last word.

## What only speaks of its child has its box

`AnnotatedRegion`, `PreferredOrientations` and `SensitiveContent` say something of a part of the
screen and draw nothing, yet each had a box of its own in the layout. A child as wide as a share of
its parent, as an app bar is, had nothing to be a share of inside it, and came out with no width.
They now take their child's box, as a `ThemeBuilder` does: putting one around a widget does not
move it.
