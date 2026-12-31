# Milestone 1056: push messages through Windows' own service

J1055 brought push messages to Windows through a server of the developer's own. This adds WNS, the service
Windows itself keeps a connection to.

## What changed

- `frus_push::set_wns_app(object_id)` names the Azure application that sends. `token()` then gives WNS'
  address for the device, renewed at each start and each day.
- While the application is closed, Windows starts it for each message, with the message among its arguments.
  frus reads it before any window and runs the entry point `push-listen`, which shows the notification or runs
  `push`. No process stays.
- `services()` and `use_service` choose between WNS and `set_server`'s server, and the choice is kept. WNS comes
  first where the computer has it. A device has one address at a time: asking for one gives the other up.

## Decisions

- **Windows 11's own function loads the Windows App Runtime**, not Microsoft's bootstrap library, which each
  application would have had to ship. Windows 10 is left to the other service.
- **Bindings for the few methods that are called**, written by `windows-bindgen` and kept in the crate, where
  the Windows App SDK has no Rust crate that is maintained.
- **Raw messages only.** WNS can show a notification by itself, but would not say which was clicked in the form
  the other services use.
- **An application without entry points ends at once** when Windows starts it for a message. It would otherwise
  open its window each time.

## How it was checked

Through WNS, with a real Azure application, on Windows 11: the window in front, minimised and closed, the click on
the notification in both cases, a message of accents, quotes and percent signs, the change to the other service
and back, and the address given up. In the last two, Windows started nothing for a message sent to the old address.

## Not done

- An application in an MSIX package: Microsoft maps it to the Azure application on request, by mail.
- A computer without the Windows App Runtime, and Windows 10: only the error's text is there.
- The change of address after thirty days was not waited for.
- An application in Azure can send to its own devices only from a server: `frus-push` sends nothing.
