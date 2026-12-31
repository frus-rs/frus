// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.push;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.service.notification.StatusBarNotification;
import android.util.Log;
import dev.frus.plugin.Headless;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.List;
import org.json.JSONException;

/** Where a message goes, whatever service brought it. */
final class Incoming {
    private static final String ENTRY = "push";
    private static final String CHANNEL = "frus_push";
    /** The extra of the intent a notification of ours opens: the message, as JSON. */
    static final String TAPPED = "dev.frus.push.message";

    /**
     * The group of the notifications, the tag of the heading they are gathered under, and the
     * extra of the intent it opens (milestone 1061). Android's own heading opens the application
     * without the messages.
     */
    static final String GROUP = "dev.frus.push.all";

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
        Bitmap picture = picture(message.notification.image);
        if (picture != null) {
            builder.setLargeIcon(picture)
                    .setStyle(new Notification.BigPictureStyle()
                            .bigPicture(picture)
                            .setSummaryText(message.notification.body));
        }
        // One for each collapse key, else one for each message.
        String tag = tag(message);
        Intent launch =
                context.getPackageManager().getLaunchIntentForPackage(context.getPackageName());
        if (launch != null) {
            String written = Payload.write(message);
            builder.setContentIntent(opening(context, launch.putExtra(TAPPED, written), tag));
            Bundle extras = new Bundle();
            extras.putString(TAPPED, written);
            builder.addExtras(extras).setGroup(GROUP);
        }
        manager.notify(tag, 0, builder.build());
        // The system takes a moment to show it.
        SystemClock.sleep(300);
        if (shown(manager).size() > 1) manager.notify(GROUP, 0, heading(context));
    }

    private static PendingIntent opening(Context context, Intent launch, String tag) {
        launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        int flags = PendingIntent.FLAG_UPDATE_CURRENT;
        if (Build.VERSION.SDK_INT >= 23) flags |= PendingIntent.FLAG_IMMUTABLE;
        return PendingIntent.getActivity(context, tag.hashCode(), launch, flags);
    }

    /** What several notifications are gathered under. It makes no sound: they did. */
    private static Notification heading(Context context) {
        Notification.Builder builder;
        if (Build.VERSION.SDK_INT >= 26) {
            builder = new Notification.Builder(context, CHANNEL)
                    .setGroupAlertBehavior(Notification.GROUP_ALERT_CHILDREN);
        } else {
            builder = new Notification.Builder(context);
        }
        int icon = context.getApplicationInfo().icon;
        Intent launch =
                context.getPackageManager().getLaunchIntentForPackage(context.getPackageName());
        // It stays until its tap is read: gone, it would take the messages with it.
        return builder.setSmallIcon(icon != 0 ? icon : android.R.drawable.stat_notify_chat)
                .setContentTitle(context.getPackageManager()
                        .getApplicationLabel(context.getApplicationInfo()))
                .setGroup(GROUP)
                .setGroupSummary(true)
                .setContentIntent(opening(context, launch.putExtra(GROUP, System.currentTimeMillis()), GROUP))
                .build();
    }

    /** The notifications shown here, oldest first, without their heading. */
    private static List<StatusBarNotification> shown(NotificationManager manager) {
        List<StatusBarNotification> shown = new ArrayList<>();
        for (StatusBarNotification one : manager.getActiveNotifications()) {
            if (GROUP.equals(one.getNotification().getGroup()) && !GROUP.equals(one.getTag())) {
                shown.add(one);
            }
        }
        Collections.sort(shown, new Comparator<StatusBarNotification>() {
            @Override
            public int compare(StatusBarNotification a, StatusBarNotification b) {
                return Long.compare(a.getPostTime(), b.getPostTime());
            }
        });
        return shown;
    }

    /** The messages under the heading, which was tapped: they leave the shade with it. */
    static List<PushApi.Message> takeAll(Context context) {
        NotificationManager manager =
                (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
        List<PushApi.Message> messages = new ArrayList<>();
        for (StatusBarNotification one : shown(manager)) {
            String written = one.getNotification().extras.getString(TAPPED);
            if (written != null) {
                messages.add(Payload.read(written.getBytes(StandardCharsets.UTF_8), ""));
            }
            manager.cancel(one.getTag(), one.getId());
        }
        manager.cancel(GROUP, 0);
        return messages;
    }

    /** Takes the heading away when nothing but {@code gone} is under it. */
    static void tidy(Context context, String gone) {
        NotificationManager manager =
                (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
        for (StatusBarNotification one : shown(manager)) {
            if (!one.getTag().equals(gone)) return;
        }
        manager.cancel(GROUP, 0);
    }

    /** The picture at {@code address}, or null: the message is shown without it. */
    private static Bitmap picture(String address) {
        // The process has little time for a message, and a notification little room for a picture.
        final int patience = 5000;
        final int largest = 3 << 20;
        final int widest = 1024;
        if (address == null || !(address.startsWith("https://") || address.startsWith("http://"))) {
            return null;
        }
        HttpURLConnection connection = null;
        try {
            long until = System.currentTimeMillis() + patience;
            connection = (HttpURLConnection) new URL(address).openConnection();
            connection.setConnectTimeout(patience);
            connection.setReadTimeout(patience);
            ByteArrayOutputStream bytes = new ByteArrayOutputStream();
            try (InputStream in = connection.getInputStream()) {
                byte[] buffer = new byte[16 * 1024];
                int read;
                while ((read = in.read(buffer)) >= 0) {
                    bytes.write(buffer, 0, read);
                    if (bytes.size() > largest || System.currentTimeMillis() > until) {
                        throw new IOException("too large, or too long to come");
                    }
                }
            }
            byte[] all = bytes.toByteArray();
            BitmapFactory.Options options = new BitmapFactory.Options();
            options.inJustDecodeBounds = true;
            BitmapFactory.decodeByteArray(all, 0, all.length, options);
            options.inJustDecodeBounds = false;
            options.inSampleSize = 1;
            while (Math.max(options.outWidth, options.outHeight) / options.inSampleSize > widest) {
                options.inSampleSize *= 2;
            }
            return BitmapFactory.decodeByteArray(all, 0, all.length, options);
        } catch (IOException | RuntimeException e) {
            Log.w("frus", "push: a message is shown without its picture: " + e);
            return null;
        } finally {
            if (connection != null) connection.disconnect();
        }
    }

    static String tag(PushApi.Message message) {
        return tag(message.collapseKey != null ? message.collapseKey : message.id);
    }

    private static String tag(String key) {
        return "push:" + key;
    }

    /** Takes away the notification of the messages with this key. */
    static void dismiss(Context context, String key) {
        NotificationManager manager =
                (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
        manager.cancel(tag(key), 0);
        tidy(context, tag(key));
        // One Firebase showed by itself has the tag the server gave it.
        manager.cancel(key, 0);
    }
}
