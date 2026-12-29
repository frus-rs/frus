// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.push;

import android.util.Log;
import com.google.firebase.messaging.FirebaseMessagingService;
import com.google.firebase.messaging.RemoteMessage;
import dev.frus.plugin.Headless;
import org.json.JSONException;
import org.json.JSONObject;

/** What Firebase starts when a message arrives, in a process of the application's. */
public final class FrusPushService extends FirebaseMessagingService {
    private static final String ENTRY = "push";

    /** On a thread of Firebase's, which waits for the answer. */
    @Override
    public void onMessageReceived(RemoteMessage from) {
        PushApi.Message message = FrusPush.message(from);
        if (FrusPush.inFront()) {
            FrusPush.deliver(message);
            return;
        }
        int outcome;
        try {
            outcome = Headless.run(getApplicationContext(), ENTRY, json(message));
        } catch (JSONException e) {
            Log.e("frus", "push: a message could not be read", e);
            return;
        }
        // No entry point: the window may still be there, behind another application's.
        if (outcome == Headless.NO_ENTRY) FrusPush.deliver(message);
    }

    @Override
    public void onNewToken(String token) {
        FrusPush.tokenChanged(token);
    }

    /** {@code message} as Rust reads it. */
    static String json(PushApi.Message message) throws JSONException {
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
}
