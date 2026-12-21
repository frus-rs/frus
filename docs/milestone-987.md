# Milestone 987 — Autofill seen end to end, and a hardware keyboard that types

Issue #45 ("A field cannot say what it is for, so autofill never happens") was implemented in
milestone 512. Its "Done when" was not met, because no offer ever appeared on the test phone.
Huawei's service and Google's both received the form, neither showed anything, and neither
logs why. This milestone checks the frus side on a device whose service says what it
decides. It found two things to fix on the way.

## A service that says what it decides

`scripts/android-autofill-test/` builds a test-only autofill service, `FixedAutofillService`:
about a hundred lines of Java, compiled with `javac`, `d8`, `aapt2` and `apksigner`, with no
Gradle. For every form with an account, password or one-time-code field, it offers one made-up
credential: `tester@example.com` and `test-password-123`, or `123456` for a code. It logs under
`FrusTestAutofill` what it was shown and what it decided, never a value.

```
bash scripts/android-autofill-test/build.sh out.apk
adb install -r out.apk
adb shell settings put secure autofill_service dev.frus.testautofill/.FixedAutofillService
```

It must never be installed on a phone someone uses, since it offers its credential to every
application.

## The sign-in screen was not one form

The `authentication` example's sign-in page declared hints on its two fields (`emailAddress`,
`password`) but did not group them. A field outside an `AutofillGroup` is a form of its own
(`Ui::form_of`), so a service saw the account alone, or the password alone. It could not fill
both from one credential, and it could not save a credential it never saw whole. This is the
"demo sign-in screen with username and password in one step" that #45 asked for. The sign-in
page now wraps its two fields in an `AutofillGroup`, and so does the sign-up page with its four.

## A hardware keyboard typed nothing on Android

Typing into the emulator's fields with `adb shell input text` did nothing, and neither did a
single key event such as `KEYCODE_E` or Backspace. Only the on-screen keyboard typed. F12 did
open the inspector, so the keys did reach `key_down`.

`key_down` returned before the editing keys whenever the input bridge was installed. Milestone
81 added that guard, expecting the bridge's view to receive the hardware keys as well, so that
each key would otherwise arrive twice. It does not receive them: `FrusActivity` is a
`NativeActivity`, which takes the window's input queue, so a hardware key reaches the native
side through winit and never reaches a view. What an input method types comes through the
bridge's `InputConnection` (keys it sends included), never through that queue. The duplication
was never observed; the loss was. On every Android device with the bridge installed, a
Bluetooth keyboard, a Chromebook keyboard or an emulator's keyboard typed nothing.

The guard is removed. The comment on the Java bridge's `onKeyDown` now says which keys come
there.

## The run

On an Android 14 emulator (stock, no Google services), with the test service enabled:

- **Offer.** Tapping the Email field produced `fill request … 2 fields: emailAddress password`
  and `decision: offer one dataset filling 2 fields`. The offer "Test credential
  (tester@example.com)" showed directly under the field.
- **Fill.** Picking it filled both fields: the account in the Email field, and seventeen dots,
  the length of `test-password-123`, in the Password field.
- **Typing.** After the fix, the account and password typed through `adb shell input text`
  arrived whole, a first letter typed on the on-screen keyboard arrived once, not twice, and
  Backspace deleted.
- **Save.** Signing in with the typed demo account took the form off the screen. Android asked
  "Save username and password to frus test autofill?", and Save produced `save request: 2
  fields`.

While the offer shows, the platform gives key focus to its "Autofill UI" window, so keys that
`adb` injects go there and not to the field. A person typing on the keyboard is not affected:
an input method writes through the field's connection.

## Left on #45

- **The one-time code above the keyboard.** That is an inline suggestion: the keyboard shows it,
  and only keyboards that support inline suggestions can (the emulator's AOSP keyboard does
  not). It also needs the code to arrive by SMS to a service that reads it. A device with such a
  keyboard and service has to show this.
- **A value the application sets** in a field without focus, as the example's "Use it" button
  does, is still reported only when the form's next field takes the focus. Signing in that
  way showed no save prompt.
- iOS (#19).
