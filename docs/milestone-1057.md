# Milestone 1057: the limits of push messages through WNS

J1056 left three limits: Microsoft could read the messages, an application in an MSIX package did not receive
them, and a computer without WNS had only been reasoned about.

## What changed

- **The token for WNS is a Web Push subscription**, `endpoint` and `keys`, as those of the other services. A
  server encrypts with the Web Push library it already has and posts the result in base64. A message in clear
  is still read.
- **An application in an MSIX package receives while it is closed.** `push_app_id` in
  `[package.metadata.frus.windows]` makes `frus build installer --format msix` declare the COM server Windows
  starts. The message is not in the arguments then: the process registers, asks for it, and stays for the next
  ones while a notification is shown.
- **Notifications of a packaged application** go out under the package's identity, and a click no longer opens
  the application twice.

## Decisions

- **Base64, and not the bytes.** Windows hands a closed application a text in its arguments, and bytes that
  are not one would be lost.
- **The keys stay when the address changes**, since a server may be behind by one.
- **`push_app_id` is in `Cargo.toml`**, where the package is made, and is another identifier than the one
  given to `set_wns_app`: Microsoft asks for the application id in the manifest and for the object id at run
  time.
- **A toast of our own in packages.** Windows starts a packaged application for each click, unless the toast
  says `activationType="background"`, which the library used elsewhere cannot write.

## How it was checked

- With a real Azure application, messages encrypted by the `web-push` library of Node: in front, closed, and the
  click. 3,420 characters of text are 4,700 bytes sent.
- With a package made by `frus build installer --format msix`, registered in developer mode: in front, closed, a
  message while a notification is shown, and the click, which opens one window. Each message arrived once.
- A computer without the runtime, and one without Windows 11's function, imitated by builds changed for it:
  the server named with `set_server` is taken, and without one the error says what is missing.

## Not done

- The mail Microsoft asks for before a package is published was not sent. Messages came without it here, which
  its guide does not promise.
- The package was registered from its folder: installing it signed takes a certificate the computer trusts.
- No real Windows 10 was tried.
- In a package, the listener of `receive_when_closed` is not started at sign-in, only by the application: a
  package cannot write the registry key that would.
- A click on a notification left in Windows' notification centre, once its process has ended, does nothing.
