// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.push;

import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Iterator;
import java.util.Map;
import org.json.JSONException;
import org.json.JSONObject;

/** Messages as JSON: what a server sends through Web Push, and what Rust reads. */
final class Payload {
    private Payload() {}

    private static String text(JSONObject from, String key) {
        return from.isNull(key) ? null : from.optString(key);
    }

    /** {@code message} as Rust reads it. */
    static String write(PushApi.Message message) throws JSONException {
        JSONObject out = new JSONObject();
        out.put("id", message.id);
        out.put("from", message.from);
        out.put("sent_at", message.sentAt);
        out.put("collapse_key", message.collapseKey);
        if (message.notification != null) {
            out.put("notification", new JSONObject()
                    .put("title", message.notification.title)
                    .put("body", message.notification.body)
                    .put("image", message.notification.image));
        }
        out.put("data", new JSONObject(message.data));
        return out.toString();
    }

    /**
     * What a server sent. Anything but a JSON object is the data's {@code text}, as in a
     * browser; {@code id} is the message's when it gives none.
     */
    static PushApi.Message read(byte[] sent, String id) {
        String all = new String(sent, StandardCharsets.UTF_8);
        try {
            return read(new JSONObject(all), id);
        } catch (JSONException notAnObject) {
            Map<String, String> data = new HashMap<>();
            if (!all.isEmpty()) data.put("text", all);
            return new PushApi.Message(id, null, null, null, null, data);
        }
    }

    static PushApi.Message read(JSONObject from, String id) {
        Map<String, String> data = new HashMap<>();
        JSONObject values = from.optJSONObject("data");
        if (values != null) {
            for (Iterator<String> keys = values.keys(); keys.hasNext();) {
                String key = keys.next();
                data.put(key, String.valueOf(values.opt(key)));
            }
        }
        JSONObject shown = from.optJSONObject("notification");
        String own = text(from, "id");
        Object at = from.opt("sent_at");
        return new PushApi.Message(own == null ? id : own, text(from, "from"),
                at instanceof Number ? Long.valueOf(((Number) at).longValue()) : null,
                text(from, "collapse_key"),
                shown == null ? null : new PushApi.Notification(
                        text(shown, "title"), text(shown, "body"), text(shown, "image")),
                data);
    }
}
