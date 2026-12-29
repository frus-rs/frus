// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.push;

import com.google.firebase.messaging.FirebaseMessagingService;
import com.google.firebase.messaging.RemoteMessage;
import java.util.HashMap;

/** What Firebase starts when a message arrives, in a process of the application's. */
public final class FrusPushService extends FirebaseMessagingService {
    /** On a thread of Firebase's, which waits for the answer. */
    @Override
    public void onMessageReceived(RemoteMessage from) {
        Incoming.take(getApplicationContext(), message(from));
    }

    @Override
    public void onNewToken(String token) {
        FrusPush.firebaseToken(getApplicationContext(), token);
    }

    private static PushApi.Message message(RemoteMessage from) {
        RemoteMessage.Notification shown = from.getNotification();
        return new PushApi.Message(from.getMessageId(), from.getFrom(),
                from.getSentTime() == 0 ? null : from.getSentTime(), from.getCollapseKey(),
                shown == null ? null : new PushApi.Notification(shown.getTitle(), shown.getBody(),
                        shown.getImageUrl() == null ? null : shown.getImageUrl().toString()),
                new HashMap<>(from.getData()));
    }
}
