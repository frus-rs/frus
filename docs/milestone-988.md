# Milestone 988 — A value the application puts in a field is heard by autofill

Milestone 987 checked autofill end to end on an emulator and left one gap in #45. The sign-in
page of the `authentication` example has a "Use it" button that puts the demo account in both
fields. Signing in after pressing it brought no offer to save, although typing the same values
did.

## Why it went unheard

`App::sync_autofill` reported changed values to the service (`notifyValueChanged`) only while a
field of the form had focus. Pressing a button moves focus off the field. The shell told the
service that focus had left (`notifyViewExited`), and the values the button put in then changed
while nothing was focused, so they were never reported. When the form left the screen, it was
committed with what the service had last seen: two empty fields, which are nothing to save.

The same holds for any value an application sets without focusing the field: a "suggest a
strong password" button, a value read from a QR code, a field filled from a profile.

## The change

The form stays followed while its `AutofillGroup` is on screen, whether focus is in it or not.
`autofill::followed` picks the field the form is read through: the focused one, or else any stop
of the group still on screen. Each frame, every value the service has not heard is reported
through it, as before. The frame that publishes a new form reports nothing more, since the form
it publishes already carries every value. A field outside any group is still followed only while
it has focus, because nothing would commit it anyway.

**Alternatives weighed.**

- Report the values just before the commit. The commit happens once the group has left the
  screen, when its fields are gone and their values with them.
- Publish the form again when a value changes with no focus. A new structure starts a new fill
  request, and a service may offer again while the user is signing in. Reporting a value is what
  the platform asks for when a view changes its value without the user typing.

## The run

On the Android 14 emulator with the test service from `scripts/android-autofill-test/`:

1. Tapping the Email field: `fill request … 2 fields: emailAddress password`, and the offer
   shows.
2. Tapping "Use it": the offer closes, the fields hold `demo@frus.dev` and eleven dots, and no
   field has focus.
3. Tapping "Sign in": the home page opens under the system's "Save username and password to
   frus test autofill?". Before this change the same steps brought no prompt.
4. Tapping Save: `save request: 2 fields`.

Afterwards the autofill setting was deleted again, the test service and the example were
uninstalled, and the emulator was stopped.

**Not covered.** A value set before any field of the form was ever focused is still not reported,
because no autofill session exists yet to report it to. #45 stays open for the one-time code shown
above the keyboard, which needs a keyboard that shows inline suggestions and an SMS service.

## Tests

`autofill::tests::a_form_is_followed_after_focus_leaves_its_fields`: the focused field is the one
followed; with no focus, a stop of the group is; with the group gone, nothing is. The rest of
`sync_autofill` runs only on Android and was checked on the emulator.
