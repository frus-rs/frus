# Milestone 1062: a push server that asks who reads

On Windows and Linux, `frus-push` receives from a server the developer names (J1055). It could only be one open to
everyone: a server closed to strangers, as ntfy is with `auth-default-access: deny-all`, answered 401 or 403 and
`token()` said `service_unavailable`.

## What changed

- `set_server_access` gives the server named with `set_server` an access: a token, a name and a password, or headers.
- `token()` answers `access_refused` when the server refuses this device, also later, once a kept access no longer
  works. The log says it once.
- `set_server` refuses an address with a name and a password in it, which would have ended up in the device's token,
  so on the server that sends.

## Decisions

- **The system's secure store keeps the access.** The process that listens while the application is closed never runs
  the application's own code, so nobody can give it the access again.
- **A file beside it holds a random number**, new for each access. The other process sees that there is a new one
  without asking the store, which on Linux may show a prompt to unlock the keyring. Without the file the store is not
  asked at all.
- **A store that does not answer is asked three times**, then no more until a new access is given: a prompt that comes
  back every few minutes would be worse than no message.
- **Without a keyring the access lasts until the application ends**, with a warning. A file in the clear was the other
  way, and it is not for a library to choose that for a person's password.
- **An access is for one server.** With another address in `set_server`, nothing is shown to it.
- **A function apart from `set_server`**: the address is known at the start, and the access once the person has signed
  in. Giving the same one again changes nothing and does not cut the connection.
- **The secret is in no log**: `Debug` leaves it out, and so do the errors.

- **A new access counts at once.** The old connection says goodbye on its own while the new one opens. It used to be
  waited for, up to five seconds with a server that does not answer. With one that never does, the new connection now
  opens 3 to 4 ms after the change. A connection still being made is left at once too.

## How it was checked

With ntfy 2.41 closed to everyone but one user, and messages sent without any access, as a Web Push library does:

- **Windows 11**: no access, a wrong token, the right one, another start that gives nothing, a token taken back on the
  server, then the password. With the application closed: a message, a new access given by the window meanwhile, and
  the server started again. Then the access forgotten, with nothing left in the Credential Manager.
- **Linux** (WSL): no access, the right token, another start that gives nothing, and a message
  with the application closed, the token read from GNOME Keyring; then without a keyring.
- No file of the application held the token or the password.

## Not done

- The process that listens while the application is closed sees a new access within ten seconds. The window receives
  meanwhile, and what comes in between is read afterwards: no message is lost.
- The image of a message is fetched without the access: it may be on any server.
- On Android the distributor has the account, not the application: there is nothing to give.
