// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>
//
// The service worker of frus-push: the browser starts it when a message arrives, with the
// page open or not. `frus_push.js` registers it.

const page = new URL(self.location.href).searchParams.get("page");

/** The application's windows, the one last looked at first. */
async function windows() {
  const all = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
  return all.filter((client) => client.url.startsWith(page));
}

const text = (value) => (value === undefined || value === null ? null : String(value));

/** What the server sent, as Rust's `Message`. Anything but JSON is the data's `text`. */
function read(data) {
  let sent = {};
  if (data) {
    try {
      sent = data.json();
    } catch {
      sent = { data: { text: data.text() } };
    }
    if (typeof sent !== "object" || sent === null) sent = { data: { text: String(sent) } };
  }
  const shown = sent.notification;
  const values = Object.entries(sent.data ?? {});
  return {
    id: text(sent.id),
    from: text(sent.from),
    sent_at: Number.isSafeInteger(sent.sent_at) ? sent.sent_at : null,
    collapse_key: text(sent.collapse_key),
    notification: shown
      ? { title: text(shown.title), body: text(shown.body), image: text(shown.image) }
      : null,
    data: Object.fromEntries(
      values.map(([k, v]) => [k, typeof v === "string" ? v : JSON.stringify(v)]),
    ),
  };
}

async function received(message) {
  const visible = (await windows()).filter((client) => client.visibilityState === "visible");
  if (visible.length) {
    for (const client of visible) client.postMessage({ frusPush: "messages", value: message });
    return;
  }
  // Browsers ask for something to be shown for every message, or they show their own text.
  const shown = message.notification;
  await self.registration.showNotification(shown?.title ?? self.location.host, {
    body: shown?.body ?? message.data.text ?? "",
    ...(shown?.image ? { image: shown.image } : {}),
    ...(message.collapse_key ? { tag: message.collapse_key, renotify: true } : {}),
    data: message,
  });
}

async function tapped(message) {
  const [client] = await windows();
  if (client) {
    client.postMessage({ frusPush: "opened", value: message });
    await client.focus();
    return;
  }
  // The page it opens finds the message there.
  const cache = await caches.open("frus-push");
  await cache.put(self.location.href, new Response(JSON.stringify(message)));
  await self.clients.openWindow(page);
}

/** The browser gave the subscription up: another, for the same server. */
async function changed(event) {
  const options = event.oldSubscription?.options ?? {};
  const made =
    event.newSubscription ??
    (await self.registration.pushManager.subscribe({
      userVisibleOnly: true,
      applicationServerKey: options.applicationServerKey,
    }));
  const token = JSON.stringify(made);
  for (const client of await windows()) client.postMessage({ frusPush: "token_changes", value: token });
}

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("push", (event) => event.waitUntil(received(read(event.data))));
self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(tapped(event.notification.data));
});
self.addEventListener("pushsubscriptionchange", (event) => event.waitUntil(changed(event)));
