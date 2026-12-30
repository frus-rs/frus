/// <reference path="./PushApi.d.ts" />
// @ts-check
// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>
//
// The plugin's web side, over the browser's own Web Push. The service worker beside this file
// receives the messages, with the page open or not.
(() => {
  // This script's own address, <root>/frus-plugins/frus-push/web/: the service worker is beside
  // it, whatever the page's route.
  const here = /** @type {HTMLScriptElement} */ (document.currentScript).src;
  const worker = new URL("frus_push_worker.js", here);
  // The page a tap opens, and by which the worker knows this application's windows.
  worker.searchParams.set("page", new URL("../../../", here).href);

  /** @type {string | undefined} */
  let key;
  /** @type {Record<string, any>} */
  const sinks = {};
  /** Taps that came before anybody listened. @type {any[]} */
  const taps = [];

  const fail = (/** @type {string} */ code, /** @type {string} */ message) => ({ code, message });

  function supported() {
    if (!("serviceWorker" in navigator) || !("PushManager" in globalThis)) {
      const why = globalThis.isSecureContext
        ? "this browser has no Web Push (on an iPhone, only a site added to the home screen has it)"
        : "Web Push needs an https:// address, or localhost";
      throw fail("unsupported", why);
    }
  }

  /** The service worker's registration, once it runs. */
  async function registration() {
    supported();
    const made = await navigator.serviceWorker.register(worker).catch((error) => {
      throw fail("failed", `the service worker could not start: ${error.message}`);
    });
    const coming = made.active ? null : (made.installing ?? made.waiting);
    if (coming) {
      await new Promise((done, lost) => {
        const look = () => {
          if (coming.state === "activated") done(null);
          if (coming.state === "redundant") lost(fail("failed", "the service worker was refused"));
        };
        coming.addEventListener("statechange", look);
        look();
      });
    }
    return made;
  }

  /**
   * The subscription there is, or `null`. Firefox never answers a question asked while its push
   * service starts, and answers the next one: ask again.
   *
   * @param {PushManager} pushManager
   */
  async function current(pushManager) {
    for (let asked = 0; asked < 5; asked++) {
      const late = new Promise((done) => setTimeout(done, 2000, undefined));
      const found = await Promise.race([pushManager.getSubscription(), late]);
      if (found !== undefined) return found;
    }
    throw fail("service_unavailable", "the browser's push service does not answer");
  }

  /** @param {ArrayBuffer | null | undefined} bytes */
  const text = (bytes) =>
    btoa(String.fromCharCode(...new Uint8Array(bytes ?? new ArrayBuffer(0))))
      .replaceAll("+", "-")
      .replaceAll("/", "_")
      .replaceAll("=", "");

  /** @type {PushApi.Handler} */
  const push = {
    async set_web_key({ key: given }) {
      key = given.trim().replaceAll("=", "");
      return null;
    },

    async services() {
      try {
        supported();
      } catch {
        return [];
      }
      return [{ id: "web", name: "Web Push" }];
    },

    async use_service({ id }) {
      if (id !== null && id !== undefined && id !== "web") {
        throw fail("unsupported", `a browser has no service "${id}"`);
      }
      return null;
    },

    async token() {
      supported();
      if (!key) {
        throw fail("not_configured", "call frus_push::set_web_key with your server's public key");
      }
      const { pushManager } = await registration();
      const old = await current(pushManager);
      if (old) {
        if (text(old.options.applicationServerKey) === key) return JSON.stringify(old);
        // Made for another key: this server could not send to it.
        await old.unsubscribe();
      }
      try {
        const made = await pushManager.subscribe({
          userVisibleOnly: true,
          applicationServerKey: key,
        });
        return JSON.stringify(made);
      } catch (/** @type {any} */ error) {
        const code =
          error.name === "NotAllowedError"
            ? "denied"
            : error.name === "AbortError" || error.name === "NetworkError"
              ? "service_unavailable"
              : "failed";
        throw fail(code, error.message);
      }
    },

    async delete_token() {
      const { pushManager } = await registration();
      await (await current(pushManager))?.unsubscribe();
      return null;
    },

    async subscribe() {
      throw fail("unsupported", "Web Push has no topics: keep the list of tokens on your server");
    },

    async unsubscribe() {
      throw fail("unsupported", "Web Push has no topics: keep the list of tokens on your server");
    },

    async dismiss({ collapse_key: tag }) {
      if (!("serviceWorker" in navigator)) return null;
      // No worker, and so nothing it could have shown.
      const made = await navigator.serviceWorker.getRegistration(worker);
      for (const shown of (await made?.getNotifications({ tag })) ?? []) shown.close();
      return null;
    },

    listen(event, sink) {
      sinks[event] = sink;
      if (event === "opened") {
        for (const message of taps.splice(0)) sink.success(message);
        waiting().then((message) => message && opened(message));
      }
      return () => {
        if (sinks[event] === sink) delete sinks[event];
      };
    },
  };

  /** The message whose tap opened this page: the worker left it, no page being there. */
  async function waiting() {
    if (!("caches" in globalThis)) return null;
    const cache = await caches.open("frus-push");
    const left = await cache.match(worker);
    if (!left || !(await cache.delete(worker))) return null;
    return left.json();
  }

  /** @param {any} message */
  function opened(message) {
    if (sinks.opened) sinks.opened.success(message);
    else taps.push(message);
  }

  if ("serviceWorker" in navigator) {
    navigator.serviceWorker.addEventListener("message", ({ data }) => {
      const { frusPush: event, value } = data ?? {};
      if (event === "opened") opened(value);
      if (event === "messages" || event === "token_changes") sinks[event]?.success(value);
    });
    navigator.serviceWorker.startMessages();
  }

  /** @type {any} */ (globalThis).FrusPushWeb = push;
})();
