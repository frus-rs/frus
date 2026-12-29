# Push messages

A server reaches an application on a person's device, whether it is open or closed: a new chat
message, a parcel on its way. The `frus-push` crate is a plugin for it.

| Platform | Service |
| --- | --- |
| Android | Firebase Cloud Messaging (devices with Google Play services) |
| iOS, macOS, Windows, Linux, the web | not yet: every call answers an error |

## Setting it up

1. Add the crate: `cargo add frus-push`.
2. In [Firebase's console](https://console.firebase.google.com), add an Android application with
   your application's id (`package` in `[package.metadata.android]`), and put the
   `google-services.json` it gives beside your `Cargo.toml`. A flavor with an id of its own can
   have its own file, `google-services.<flavor>.json`.
3. Ask for the notifications' permission when it makes sense to the person
   (`frus::permissions`): Android 13 and later show nothing without it.

`frus build` and `frus run` fetch Firebase's library: there is no Gradle project to touch.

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

| Error | When |
| --- | --- |
| `not_configured` | the package was built without `google-services.json` |
| `service_unavailable` | no Google Play services, or no network |
| `failed` | anything else Firebase answers; the message says what |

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

`opened()` gives first the message whose tap started the application, then each later tap. Android
does not hand the title and the text back: put what you need, such as the conversation's id, in the
data.

## While the application is closed

A message with data only runs a headless entry point named `push`, with no window:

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

- It has about twenty seconds. For longer work, schedule a job from it (`frus::schedule_job`).
- What it leaves for the window goes through storage: the preferences, a file, a database.
- Without that entry point, a message that arrives behind another application goes to `messages()`
  if the application still runs, and is lost otherwise.
- Send such messages with `"android": {"priority": "high"}`, or Android may hold them while the
  phone sleeps.
- After *Force stop* in the settings, nothing arrives until the person opens the application again.
- Under hot reload (`frus run`), entry points do not run while the application is closed: use
  `frus run --no-hot` to try them.

## Sending one

From your server, with Firebase's HTTP API:

```json
{"message": {
  "token": "<the device's token>",
  "data": {"conversation": "42", "text": "See you at eight"},
  "android": {"priority": "high"}
}}
```

Firebase's console sends one with a notification, by hand, which is enough for a first try.
