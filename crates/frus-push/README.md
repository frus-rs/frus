# frus-push

Push messages for [frus](https://github.com/frus-rs/frus) applications: what a server sends to an
application, open or closed. On Android they come through Firebase Cloud Messaging, in a
browser through its own Web Push; the other platforms answer an error for now.

```sh
cargo add frus-push
```

**Android:** put the `google-services.json` that Firebase's console gives for your application's id beside its
`Cargo.toml`. There is no Gradle project to touch: `frus build` and `frus run` fetch Firebase's
library and take the file in.

**The web:** make a pair of VAPID keys for your server, and give the application the public one
before anything else: `frus_push::set_web_key(key).await?`.

```rust,ignore
// The address your server sends to. Send it at each start: it changes at times.
let token = frus_push::token().await?;

// Messages that arrive while the application is in front.
let mut messages = frus_push::messages();
while let Some(Ok(message)) = messages.next().await {
    println!("{:?}", message.data);
}
```

On Android, a message with data only, while the application is behind or closed, runs the entry point named
`push`, with no window:

```rust,ignore
fn on_push(cx: &frus::HeadlessContext) -> frus::anyhow::Result<()> {
    let message = frus_push::received(cx)?;
    if let Some(text) = message.data.get("text") {
        cx.notify("New message", text)?;
    }
    Ok(())
}

frus::main!(app(), headless: { "push" => on_push });
```

A message with a notification is shown by the system; `frus_push::opened()` gives it when the person
taps it. In a browser every message that arrives with no page visible is shown. Android 13 and later show nothing before the person allows notifications: ask with
`frus::permissions`.
