# Milestone 956 — Animated images and the text magnifier on a phone

## Objective

909 (`AnimatedImage`) and 910 (the text magnifier) joined the main line with the other
December branches. Both were checked on a phone in their own milestones only in part, so
they were run together on one, and the case that tied them, a selectable text beside a
playing animation, was given a test.

## On the phone

A temporary probe in `frus-hello` (not committed) showed a 120 px `AnimatedImage` of a
four-frame GIF (red, green, blue and yellow, 500 ms each) above a wrapped, 24 px selectable
`Text`. It ran on an Android 10 phone, from a debug APK.

- **The animation plays.** Screenshots a few seconds apart showed each of the four exact
  colours, in turn.
- **A hold selects a word, and the word stays selected.** A one-second hold on "handle" gave
  the word, its two handles and the bar (Copy, Select all). Three seconds later all three
  were still there, five holds out of five, with the GIF playing and changing colour between
  them.
- **A dragged handle shows the magnifier.** The end handle, taken and carried along the line
  in one gesture, showed the lens above the line, magnifying the words under the finger
  ("over t", then "ver th") with the selection's highlight in it. The selection followed the
  finger. Let go, the lens went, the selection ran from "handle" to "these", and the bar came
  back. The same with the animation stopped and with it playing.

### A false lead: injected gestures

The first tries sent each touch as a separate `adb shell input motionevent` command. Each one
is a process of its own, about a second apart. With that, a hold sometimes left nothing
selected, a selection sometimes went by itself, and a press on a handle put the selection
away instead of taking the handle. The same steps driven through the shell without a
phone (below) kept the selection every time. Sent as one gesture each
(`input swipe x y x y 1000` for the hold, one `input swipe` for the drag), the phone did as
well, every time. The fault was in the injection, not in frus.

## The test

`selectable_text_touch_tests` in `frus-shell` drives a phone-sized window, with the Android
look, through the shell. A wrapped selectable text sits alone, or under a
`CircularProgressIndicator` that redraws every frame.

- A hold selects a word, and the word is unchanged after thirty frames over three seconds.
- A press on the end handle takes it, a move shows the magnifier, and the release hides it.
  The start of the selection stays, and its end has moved along.

The text magnifier's earlier tests covered a `TextField` and a `SelectionArea`, not a text
made selectable on its own.

## Left open

- The rest of the December branches, from 911.
