// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.push;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.util.Log;
import java.security.GeneralSecurityException;

/**
 * What a UnifiedPush distributor sends. Any application can send here: only the one that knows
 * the registration's token is listened to, and only the server that has its keys can write a
 * message.
 */
public final class UnifiedPushReceiver extends BroadcastReceiver {
    private static final String PREFIX = "org.unifiedpush.android.connector.";

    @Override
    public void onReceive(Context received, Intent intent) {
        final Context context = received.getApplicationContext();
        String action = intent.getAction();
        final UnifiedPush push = new UnifiedPush(context);
        if (action == null || !push.knows(intent.getStringExtra("token"))) return;
        final String id = intent.getStringExtra("id");
        switch (action) {
            case PREFIX + "NEW_ENDPOINT":
                push.endpoint(intent.getStringExtra("endpoint"));
                push.acknowledge(id);
                break;
            case PREFIX + "REGISTRATION_FAILED":
                push.failed(intent.getStringExtra("reason"));
                break;
            case PREFIX + "UNREGISTERED":
                push.unregistered(intent.getStringExtra("useDistributor"));
                break;
            case PREFIX + "MESSAGE":
                message(context, push, intent.getByteArrayExtra("bytesMessage"), id);
                break;
            default:
                Log.i("frus", "push: " + action + " from the UnifiedPush application");
        }
    }

    private void message(
            final Context context, final UnifiedPush push, final byte[] body, final String id) {
        if (body == null) return;
        final PendingResult result = goAsync();
        new Thread("frus-push") {
            @Override
            public void run() {
                try {
                    PushApi.Message message = Payload.read(push.open(body), UnifiedPush.id(id));
                    push.acknowledge(id);
                    Incoming.take(context, message);
                } catch (GeneralSecurityException unreadable) {
                    Log.w("frus", "push: a message that is not encrypted for this device was"
                            + " left out: " + unreadable.getMessage());
                } finally {
                    result.finish();
                }
            }
        }.start();
    }
}
