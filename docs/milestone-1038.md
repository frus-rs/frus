# Milestone 1038: what the messenger showed

Five defects of frus found by using the messenger example (J1037) in a browser and in a Windows
window. None of them had been seen by its tests.

## A deep page no longer ends a Windows program

Opening a conversation with a photo, a video and a voice message closed the application: "thread
'main' has overflowed its stack". A page is built and laid out by walking its tree, and Windows
gives the first thread of a program 1 MB of stack where Linux and macOS give 8. The conversation
needed between 1 and 1.5.

The size is written in the executable by the linker, so a library cannot ask for more, and an
application should not have to know. The event loop cannot move to a thread of its own, since
windows, the clipboard and COM belong to the first one. It now runs on a **fiber** of the first
thread, a second stack of 8 MB for the same thread (`main_stack.rs`). It is a range of addresses:
memory is taken as it is used.

On Android the loop's thread has 2 MB and in a browser the stack is 1 MB, both set outside of
frus's reach at run time. The same conversation opens there.

## A player kept to the end no longer spoils it

The example keeps the player that is heard in a `thread_local!`, so that starting another stops it.
Closing the application then ended in "thread local panicked on drop, aborting": a player waits for
its thread when it is dropped, Windows has already stopped the other threads when a program ends,
and `JoinHandle::join` panics on such a one. The players and the camera no longer wait then
(`thread_end.rs`).

## A page's bar stays at the bottom

A column with an `Expanded` and a bar below it, as a page's body: when the expanded part held
something higher than the page, the column took that height and the bar left the screen. A box that
fills its parent grows from its content's size, and its content also set its least height. Alone in
its parent, it is now the parent's height, as the reference's column is. What it holds may be
higher, and says so.

## A picture with no size keeps its proportions

An `Image` given neither width nor height is its bitmap's size. Where there was less width, the
width was reduced and the height was not: a photo of 1280 by 720 in a column 400 wide took 400 by
720, the picture in the middle of a blank. It is now 400 by 225. The same goes for
`AnimatedImage`, `SvgPicture` and `Lottie`. A box of an exact size still decides
(`StackFit::Expand`, `Positioned::fill`), and an `Expanded` still gives it its length.

Only the width holds a picture back. The reference also reduces one that is higher than the room;
here a tall photo needs a box of an exact size for that, a stack that expands for instance.

## An app bar's glyphs follow its foreground

`AppBar::foreground` coloured the title alone. The arrow back, the menu button and the actions
stayed the scheme's quieter grey, which on a black bar is hard to see. They now follow the
foreground when one is given. With none, the leading glyph is the scheme's `on_surface`, as the
documentation already said, and the actions stay a step quieter.
