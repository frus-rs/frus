# Milestone 1041: a long snack bar message goes on to the next line

A `SnackBar` was always one line. On a phone, "Notifications need an application that brings them,
such as ntfy." ran past the edge of the screen, and with an action the words went under it. The
messenger showed it (J1040).

The bar took the width of its message measured on one line, and drew the text itself. The message is
now a widget inside the bar, beside the controls: it takes the room they leave, wraps in it, and the
bar grows. A short message looks as before.

- A **fixed** bar still spans the shell; a **floating** one, or one in a corner, is as wide as what
  it holds, up to the room there is.
- What a floating bar keeps clear of the page is now part of its box rather than a margin around it,
  since a box limited to the width of its parent does not count a margin.
- A screen reader now finds the message: the bar drew its words without saying them.

The reference also puts an action wider than a quarter of the bar on a line of its own. That is not
done here: the message wraps beside it.
