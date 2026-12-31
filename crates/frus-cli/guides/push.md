# Push messages

A server reaches an application on a person's device, whether it is open or closed: a new chat
message, a parcel on its way. The `frus-push` crate is a plugin for it.

| Platform | Service |
| --- | --- |
| Android | Firebase Cloud Messaging (devices with Google Play services), or UnifiedPush (any device, nothing of Google's) |
| The web | the browser's own Web Push, with no account to open |
| Windows | Windows' own service, WNS (Windows 11, with an application registered in Azure), or a UnifiedPush server of your own |
| Linux | a UnifiedPush server of your own, such as ntfy: no account to open |
| iOS, macOS | not yet: every call answers an error |

## Setting it up on Android with Firebase

1. Add the crate: `cargo add frus-push`.
2. In [Firebase's console](https://console.firebase.google.com), add an Android application with
   your application's id (`package` in `[package.metadata.android]`), and put the
   `google-services.json` it gives beside your `Cargo.toml`. A flavor with an id of its own can
   have its own file, `google-services.<flavor>.json`.
3. Ask for the notifications' permission when it makes sense to the person
   (`frus::permissions`): Android 13 and later show nothing without it.

`frus build` and `frus run` fetch Firebase's library: there is no Gradle project to touch.

## Setting it up on Android with UnifiedPush

With [UnifiedPush](https://unifiedpush.org), an application the person installed, the *distributor*
(ntfy or Sunup, for example), keeps the one connection to a push server and hands each application
its messages. It takes no account of yours, and works on a phone without Google Play services.

1. Add the crate: `cargo add frus-push`. For a package with nothing of Google's in it, such as one
   for F-Droid: `cargo add frus-push --no-default-features`.
2. Make your server's keys and call `set_web_key`, as for the web below: some distributors need it.

Both services can be in one application. `token()` takes the one chosen with `use_service`; else
Firebase, when the package has a project and the device has Google Play services; else the
distributor already in use, the only one, or the person's default one. With several and no default,
it answers `choose_service`: show the person the list.

```rust,ignore
for service in frus_push::services().await? {
    // service.name for the person ("ntfy"), service.id for `use_service`.
}
frus_push::use_service(Some(id)).await?;
let token = frus_push::token().await?; // another service, another token
```

A person without a distributor gets `not_configured`: say that notifications need one.

## Setting it up on the web

1. Add the crate: `cargo add frus-push`. `frus build web` and `frus run` serve its service worker,
   the script a browser starts when a message arrives.
2. Make a pair of keys (VAPID) for your server, once: `npx web-push generate-vapid-keys`. The
   private key stays on the server.
3. Give the application the public one before it asks for the token:

```rust,ignore
frus_push::set_web_key("BGYQ…".into()).await?;
let token = frus_push::token().await?;
```

- The browser asks the person for permission at that `token()`. Firefox and Safari ask only after a
  click or a key, so call it from a button.
- The page needs an `https://` address; `localhost` works too.
- On an iPhone or an iPad, only a site the person added to the home screen has Web Push.

## Setting it up on Windows with WNS

Windows keeps the connection, and starts your application for a message that comes while it is
closed: nothing of yours stays running.

1. Add the crate: `cargo add frus-push`.
2. In [Azure's portal](https://portal.azure.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade),
   register an application for *accounts in any organizational directory* (multitenant). Note its
   application (client) id and its directory (tenant) id, and make a client secret: these three are
   for your server, never for the application.
3. On the registration's page, follow the link under *Managed application in local directory*, and
   take the **object id** of that page. The registration has another, which does not work.
4. Give the application that object id at each start, and the entry point Windows starts it with:

```rust,ignore
frus::main!(app(), headless: { "push" => on_push, "push-listen" => frus_push::listen });

frus_push::set_wns_app("0f8fad5b-d9cb-469f-a165-70867728950e")?;
let token = frus_push::token().await?;
```

- It takes Windows 11 and the Windows App Runtime, which many computers have already. An installer
  adds it with `winget install Microsoft.WindowsAppRuntime.1.8`. Without them `token()` answers
  `service_unavailable`, and says which is missing.
- With `set_server` called too (below), a computer without WNS, on Windows 10 for example, receives
  through your server.
  `services()` and `use_service` choose, as on Android.
- WNS does not keep the messages of a computer that is off, unless the server asks
  (`X-WNS-Cache-Policy: cache`).
- Microsoft reads a message sent in clear. Encrypt it for the device, as [below](#sending-one), and
  it cannot.
- An application in an MSIX package names the registration in its `Cargo.toml` too, this time by its
  *application (client) id*, for Windows to start it when it is closed:

  ```toml
  [package.metadata.frus.windows]
  push_app_id = "1c3f7a52-…"
  ```

  Microsoft also [asks for a mail](https://learn.microsoft.com/windows/apps/develop/notifications/push-notifications/push-quickstart)
  that ties the package to the registration. Messages came without it when this was tried, on a
  computer in developer mode; send it before you publish.

## Setting it up on Windows and Linux with a server of your own

Messages come from a server you run, or a public one: any that speaks as [ntfy](https://ntfy.sh)
does. ntfy is one free program; run it with a `base-url` people's computers can reach, and with a
`cache-file`, so that messages wait for a computer that is off (twelve hours, unless you say more).

1. Add the crate: `cargo add frus-push`.
2. Name the server at each start, before anything else:

```rust,ignore
frus_push::set_server("https://push.example.com")?;
let token = frus_push::token().await?;
```

Messages are encrypted for the device: the server in between cannot read them.

A server that only lets known people read asks for an access. Give it once the person has signed in:

```rust,ignore
use frus_push::ServerAccess;

frus_push::set_server_access(Some(ServerAccess::Token(from_my_server))).await?;
let token = frus_push::token().await?;
```

- `ServerAccess::Password { user, password }` is for a name and a password, and `ServerAccess::Headers` for a proxy
  in front of the server that asks for headers of its own.
- The Credential Manager of Windows or the keyring of the Linux desktop keeps it, for the next starts and while the
  application is closed. On a Linux without a keyring, give it at each start: nothing is received while the
  application is closed.
- Give each person an access of their own, made by your server. One written in the application can be read by
  anyone who has the application.
- Use an `https://` address: over `http://`, the network can read the access.
- `set_server_access(None)` forgets it, at sign-out.

On ntfy, with `auth-default-access: deny-all`, let everyone write to the devices' addresses, which nobody can
guess, and only the people you know read them:

```sh
ntfy access everyone 'up*' write-only
ntfy user add ana
ntfy access ana 'up*' read-only
ntfy token add ana
```

With such a server, an application that is closed receives nothing; what was sent meanwhile arrives at its next start.
To receive while it is closed, a process of it with no window has to run. Add its entry point, and
turn it on when the person agrees, in the settings for example:

```rust,ignore
frus::main!(app(), headless: { "push" => on_push, "push-listen" => frus_push::listen });

frus_push::receive_when_closed(true)?;
```

It starts at once, and each time the person signs in (in an MSIX package on Windows, once the person
has opened the application). `receive_when_closed(false)` ends it within a
few seconds. While it runs on Windows, the program's file cannot be replaced: turn it off before an
update.

## The device's address

Your server sends to a **token**. Send it the token at each start, since it changes at times, and
again when it changes while the application runs:

```rust,ignore
async fn register() -> Result<(), frus_push::PluginError> {
    send_to_my_server(&frus_push::token().await?).await;
    let mut changes = frus_push::token_changes();
    while let Some(Ok(token)) = changes.next().await {
        send_to_my_server(&token).await;
    }
    Ok(())
}
```

`delete_token()` gives it up, at sign-out for example. `subscribe("news")` receives what the server
sends to a topic, without the server keeping a list of tokens.

On the web, on Windows and Linux, and with UnifiedPush the token is a subscription as JSON (`endpoint` and `keys`), which
the Web Push libraries of every server language take as it is. Firebase's is a plain text, which does not
start with `{`. A subscription whose `endpoint` is on a host that ends in `.notify.windows.com` is
WNS': the message is encrypted the same way, and posted differently ([below](#sending-one)). Only
Firebase has topics: elsewhere `subscribe` answers `unsupported`, and the server keeps its list of tokens.

| Error | When |
| --- | --- |
| `not_configured` | Android: no `google-services.json` in the package and no distributor installed. The web, and some distributors: `set_web_key` was not called. Windows and Linux: neither `set_server` nor `set_wns_app` was called |
| `choose_service` | Android: several distributors, and none is the default one |
| `action_required` | the distributor waits for the person: ask them to open it |
| `access_refused` | Windows and Linux: the server asks for an access, or no longer takes the one it was given (`set_server_access`) |
| `denied` | the web: the person refused the notifications |
| `service_unavailable` | Android: no Google Play services, or the distributor did not answer. Windows and Linux: the server or WNS did not answer, or this computer does not have WNS. Any: no network |
| `unsupported` | a topic without Firebase, a service the device does not have, or a browser or an address without Web Push |
| `failed` | anything else the service answers; the message says what |

## Where a message goes

A server sends a message with a *notification* (a title and a text, for the system to show), with
*data* (values for the application), or both.

| The application is | With a notification | With data only |
| --- | --- | --- |
| in front | `messages()` | `messages()` |
| behind, or closed | the system shows it; `opened()` gives the message when the person taps it | the `push` entry point |

```rust,ignore
let mut messages = frus_push::messages();
while let Some(Ok(message)) = messages.next().await {
    // message.notification: title, body, image. message.data: the server's values.
}
```

**On Windows** a click counts while the notification is on the screen and later, from the
notification centre, with the application open or closed. Windows keeps the last twenty. On Linux, a
click counts while the desktop shows it.

**The image** is an `https://` address (`http://` works on Windows and Linux). The device fetches it before it
shows the notification: 3 MB at most, in PNG, JPEG, GIF or WebP. A picture that is missing, too heavy or too slow
is left out, and the notification is shown without it.

**On Android**, several notifications are gathered under one heading. A tap on it opens the application, and
`opened()` gives each of their messages, oldest first. This is for UnifiedPush; those Firebase shows by itself are
gathered by Android, and a tap on that heading opens the application without a message.

**On the web** a browser wants something shown for each message that arrives while no page of yours
is visible. So one with data only is shown too, with the site's name as its title and the data's
`text`, if there is one, as its text; the `push` entry point does not run there. A tap brings the
page to the front, or opens it, and `opened()` gives the message.

`opened()` gives first the message whose tap started the application, then each later tap. Firebase
does not hand the title and the text back: put what you need, such as the conversation's id, in the
data.

`dismiss(key)` takes away the notification of the messages with this `collapse_key`: call it when
the person has read them in the application.

## While the application is closed

On Android, Windows and Linux, a message with data only runs a headless entry point named `push`,
with no window:

```rust,ignore
use frus::JobNotification;

fn on_push(cx: &frus::HeadlessContext) -> frus::anyhow::Result<()> {
    let message = frus_push::received(cx)?;
    if let Some(text) = message.data.get("text") {
        cx.post(
            JobNotification::new("New message")
                .body(text)
                // One notification per conversation, and what a tap opens.
                .key(&message.data["conversation"])
                .link(format!("myapp://conversation/{}", message.data["conversation"])),
        )?;
    }
    Ok(())
}

frus::main!(app(), headless: { "push" => on_push });
```

- On Windows and Linux it runs with the application behind another one, and with the application
  closed through WNS, or when `receive_when_closed` is on.
- On Android it has about twenty seconds. For longer work, schedule a job from it (`frus::schedule_job`).
- What it leaves for the window goes through storage: the preferences, a file, a database.
- Without that entry point, a message that arrives behind another application goes to `messages()`
  if the application still runs, and is lost otherwise.
- On Android, send such messages with `"android": {"priority": "high"}`, or Android may hold them while the
  phone sleeps.
- After *Force stop* in the settings, nothing arrives until the person opens the application again.
- Some phones do not let a closed application start. On Huawei's (EMUI), UnifiedPush messages wait
  until the application is next opened, and at times while it is behind another one. The person
  allows it in Settings, Battery, App launch: *Manage manually*, with the three switches on, for
  your application and for the distributor.
- Under hot reload (`frus run`), entry points do not run while the application is closed: use
  `frus run --no-hot` to try them.

## Sending one

**With Firebase**, from your server, with Firebase's HTTP API:

```json
{"message": {
  "token": "<the device's token>",
  "data": {"conversation": "42", "text": "See you at eight"},
  "android": {"priority": "high"}
}}
```

Firebase's console sends one with a notification, by hand, which is enough for a first try.

**To a browser, to Windows or Linux, or with UnifiedPush**, with a Web Push library for your server's language, which encrypts and signs. In
Node:

```js
webpush.setVapidDetails("mailto:you@example.com", publicKey, privateKey);
await webpush.sendNotification(JSON.parse(token), JSON.stringify({
  notification: { title: "Ana", body: "See you at eight" },
  data: { conversation: "42" },
  collapse_key: "conversation-42",
}));
```

The text sent is JSON with any of `id`, `from`, `sent_at`, `collapse_key`, `notification` (`title`,
`body`, `image`) and `data`. Two notifications with one `collapse_key` replace each other. Anything
but a JSON object arrives as the data's `text`. The service answers 404 or 410 once a token is no
longer good: forget it.

**With WNS**, your server asks Microsoft for an access token, good for a day, then posts the same JSON
to the `endpoint`, encrypted by the same library and written in base64:

```js
const { access_token } = await (await fetch(
  `https://login.microsoftonline.com/${TENANT_ID}/oauth2/v2.0/token`,
  { method: "POST", body: new URLSearchParams({
    grant_type: "client_credentials", client_id: APPLICATION_ID,
    client_secret: CLIENT_SECRET, scope: "https://wns.windows.com/.default",
  }) },
)).json();

const subscription = JSON.parse(token);
const { body } = webpush.generateRequestDetails(subscription, JSON.stringify(message));
await fetch(subscription.endpoint, {
  method: "POST",
  headers: {
    "Authorization": `Bearer ${access_token}`,
    "X-WNS-Type": "wns/raw",
    "Content-Type": "application/octet-stream",
  },
  body: body.toString("base64"),
});
```

- Send it raw with a notification too: frus shows it.
- Check the host of `endpoint` before you post: a token comes from a device, and the request carries
  your access token.
- WNS takes 5,000 bytes, which is about 3,600 bytes of JSON once encrypted.
- The JSON in clear, as the body, arrives too. Microsoft can then read it.

The `messenger` example does the Web Push part without a library: `server/src/push.rs` is the encryption
and the signature in Rust, and `src/services/alerts.rs` the application's side.
