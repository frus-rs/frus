# Milestone 1028: checking the device's owner on Linux

`frus::local_auth` answered `Unsupported` on Linux. A Linux desktop has no single service for this
check, so frus uses the two it does have.

## polkit: the desktop's own dialog

polkit is what a desktop asks for a password with. Its dialog takes the person's own password, or a
finger where the system is set up for it, and the password never reaches the application.

It only knows actions declared in a file, installed by root. An application that declares
`biometrics = "…"` in `[package.metadata.frus.permissions]` now gets that file in the `.deb` and the
`.rpm` of `frus build installer`: the action `dev.frus.<program>.check-owner`, always asked
(`auth_self`), with the declared reason as its message. An ordinary program cannot choose the words
of the dialog, so the reason given to the call is not shown there. An AppImage installs nothing, and
neither does `frus run`.

polkit lets some callers through without a question, root for one. That says nothing about who is
there, so frus first asks polkit whether it *would* ask, and does not use it otherwise.

polkit 124 keeps only what follows the last escaped character of a message: `your friend&apos;s
cards` is shown as "s cards". The file holds the text as CDATA, on one line.

## fprintd: the fingerprint reader

With `biometric_only`, or without the file above, the reader is asked directly. Nothing has to be
installed for it, but it has no dialog: a notification gives the title, the subtitle and the reason,
says when the finger must be placed again, and has a button to cancel. Without a notification server
the reader is not used, since nobody would know what it waits for. Three fingers that do not match
end the check, as with PAM.

Any program on the bus may send a signal that looks like the reader's "it matches". Only the one
sent by the reader's own service is heard.

## The other way considered

PAM can check the person's password without root, but the application would have to ask for it and
hold it. That is what this API promises not to do.

## Also

A caller that stopped waiting for a check left every later one `Busy`, on every platform. The check
now frees the place itself.

## Dependencies

`zbus` 5, with the features AccessKit already brings to every Linux build: nothing more is compiled.

## Tests

- Eight tests against a polkit, a reader and a notification server written for them, on a private
  bus, run by CI on Linux.
- The real polkit, in WSL, with the file frus writes and its text agent: the right password, a wrong
  one, the check called off, no agent, no file, and root.

Not checked: a desktop's own dialog (GNOME, KDE), and a real fingerprint reader.
