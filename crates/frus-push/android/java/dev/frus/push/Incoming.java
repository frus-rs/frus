// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.push;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.os.Build;
import android.util.Log;
import dev.frus.plugin.Headless;
import org.json.JSONException;

/** Where a message goes, whatever service brought it. */
final class Incoming {
    private static final String ENTRY = "push";
    private static final String CHANNEL = "frus_push";
    /** The extra of the intent a notification of ours opens: the message, as JSON. */
    static final String TAPPED = "dev.frus.push.message";

    private Incoming() {}

    /**
     * Gives {@code message} to the window in front, shows it, or runs the entry point. Not on
     * the main thread: the entry point takes its time.
     */
    static void take(Context context, PushApi.Message message) {
        if (FrusPush.inFront()) {
            FrusPush.deliver(message);
            return;
        }
        try {
            // Firebase shows its own, and never brings one here.
            if (message.notification != null) {
                show(context, message);
                return;
            }
            int outcome = Headless.run(context, ENTRY, Payload.write(message));
            // No entry point: the window may still be there, behind another application's.
            if (outcome == Headless.NO_ENTRY) FrusPush.deliver(message);
        } catch (JSONException e) {
            Log.e("frus", "push: a message could not be read", e);
        }
    }

    private static void show(Context context, PushApi.Message message) throws JSONException {
        NotificationManager manager =
                (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
        if (manager == null) return;
        Notification.Builder builder;
        if (Build.VERSION.SDK_INT >= 26) {
            if (manager.getNotificationChannel(CHANNEL) == null) {
                manager.createNotificationChannel(new NotificationChannel(
                        CHANNEL, "Messages", NotificationManager.IMPORTANCE_DEFAULT));
            }
            builder = new Notification.Builder(context, CHANNEL);
        } else {
            builder = new Notification.Builder(context);
        }
        int icon = context.getApplicationInfo().icon;
        builder.setSmallIcon(icon != 0 ? icon : android.R.drawable.stat_notify_chat)
                .setContentTitle(message.notification.title)
                .setContentText(message.notification.body)
                .setStyle(new Notification.BigTextStyle().bigText(message.notification.body))
                .setAutoCancel(true);
        // One for each collapse key, else one for each message.
        String tag = tag(message.collapseKey != null ? message.collapseKey : message.id);
        Intent launch =
                context.getPackageManager().getLaunchIntentForPackage(context.getPackageName());
        if (launch != null) {
            launch.putExtra(TAPPED, Payload.write(message));
            launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
            int flags = PendingIntent.FLAG_UPDATE_CURRENT;
            if (Build.VERSION.SDK_INT >= 23) flags |= PendingIntent.FLAG_IMMUTABLE;
            builder.setContentIntent(
                    PendingIntent.getActivity(context, tag.hashCode(), launch, flags));
        }
        manager.notify(tag, 0, builder.build());
    }

    private static String tag(String key) {
        return "push:" + key;
    }

    /** Takes away the notification of the messages with this key. */
    static void dismiss(Context context, String key) {
        NotificationManager manager =
                (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
        manager.cancel(tag(key), 0);
        // One Firebase showed by itself has the tag the server gave it.
        manager.cancel(key, 0);
    }
}
