# Milestone 1033: push messages in the browser

`frus-push` received a server's messages on Android only. It now receives them in browsers too,
with the page open or closed, through Web Push: a standard, with no account to open. The guide is
[push.md](guide/push.md).

## How it works

The browser starts a service worker when a message arrives, whether a page is open or not.

- **A page is visible:** the worker hands the message to it, and `messages()` gives it.
- **None is:** the worker shows a notification. Browsers require one for each message, or they show a
  text of their own, so a message with data only is shown as well.
- **A tap** brings the page to the front and `opened()` gives the message. With no page left, the
  worker leaves the message in the site's cache and opens the application, which finds it there, once.

The token is the browser's subscription as JSON, as every server library for Web Push takes it. It is
made for the server's public key, given by `set_web_key`; a subscription made for another key is
replaced.

## Where the service worker lives

A service worker usually sits at the root of a site, to control its pages. This one controls none: it
only finds them, which a browser allows for any page of the same site. So it stays beside the
plugin's script, nothing is added to the application's own folder, and an application with a service
worker of its own keeps it.

A plugin could only name scripts for the page to load. The new `files` key of
`[package.metadata.frus.plugin.web]` serves a file without loading it, for any plugin.

## What was checked

Headless Edge, with the application built by `frus build web`: a subscription from Microsoft's push
service, and messages encrypted and sent through it from Node, with the page visible, hidden and
closed; a changed key, a renewed subscription, a refused permission. Eighteen mutations of the two
scripts were all caught. Headless Firefox, with the plugin's script on a bare page: a subscription
and a message through Mozilla's service.

Firefox showed a fault: it never answers a question about the subscription asked while its push
service starts, and `token()` waited for ever. The script asks again after two seconds.

Not checked: a real click on a notification, which a headless browser cannot make (the worker's
handling of it was called directly), and Safari. The scripts have no test in the repository: the
checks above need a push service on the network.

## Left out

- **The `push` entry point** does not run in a browser: the worker is a script, and the application's
  WebAssembly is not started for a message.
- **Topics**: Web Push has none, and `subscribe` says so.
- **Apple's push** needs a Mac; Windows and Linux are not done.
