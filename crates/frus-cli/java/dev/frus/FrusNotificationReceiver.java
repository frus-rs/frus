// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus;

import android.app.NotificationManager;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.service.notification.StatusBarNotification;
import android.util.Log;
import java.lang.reflect.InvocationTargetException;
import org.json.JSONArray;
import org.json.JSONException;

/**
 * Hears the buttons of the application's notifications, whether it runs or not (milestone 1060).
 *
 * <p>With the application's window there, the press is handed to it. Otherwise the system started
 * the process for the press alone, and may not show a window for it (since Android 12): the
 * headless entry point {@code notification} runs, when the application declares it, or the press
 * is kept for the next start.
 *
 * <p>{@code frus build} and {@code frus run} compile this class into the package, and declare it
 * in the manifest of an application that shows notifications. It has no intent filter: only the
 * notifications' own intents, which name it, reach it.
 */
public final class FrusNotificationReceiver extends BroadcastReceiver {
    private static final String TAG = "frus";
    private static final String ENTRY = "notification";
    private static final String STORE = "dev.frus.notifications";
    private static final String KEPT = "kept";
    /** The group of the notifications, and the tag of its heading: FrusNotifications's. */
    private static final String GROUP = "dev.frus.notifications";
    /** More presses than a shade holds. */
    private static final int MOST = 50;

    /** The receiver of the running window, in the code it loaded; null without a window. */
    private static BroadcastReceiver window;

    /**
     * The window's receiver, from now on handed every press. Answers those kept since the last
     * window, oldest first: the data, the button, the next one's data... Called by name.
     */
    public static synchronized String[] attach(Context context, BroadcastReceiver receiver) {
        window = receiver;
        SharedPreferences store = context.getSharedPreferences(STORE, Context.MODE_PRIVATE);
        String kept = store.getString(KEPT, null);
        if (kept == null) {
            return new String[0];
        }
        store.edit().remove(KEPT).apply();
        try {
            JSONArray presses = new JSONArray(kept);
            String[] fields = new String[presses.length()];
            for (int i = 0; i < fields.length; i++) {
                fields[i] = presses.getString(i);
            }
            return fields;
        } catch (JSONException unreadable) {
            return new String[0];
        }
    }

    private static synchronized BroadcastReceiver window() {
        return window;
    }

    /** Keeps a press for the next window, or answers the one that came meanwhile. */
    private static synchronized BroadcastReceiver keep(Context context, Intent press) {
        if (window != null) {
            return window;
        }
        SharedPreferences store = context.getSharedPreferences(STORE, Context.MODE_PRIVATE);
        JSONArray presses;
        try {
            presses = new JSONArray(store.getString(KEPT, "[]"));
        } catch (JSONException unreadable) {
            presses = new JSONArray();
        }
        if (presses.length() < 2 * MOST) {
            presses.put(data(press));
            presses.put(press.getStringExtra("button"));
            // The process may end at once.
            store.edit().putString(KEPT, presses.toString()).commit();
        }
        return null;
    }

    private static String data(Intent press) {
        String data = press.getStringExtra("data");
        return data == null ? "" : data;
    }

    @Override
    public void onReceive(final Context context, final Intent intent) {
        BroadcastReceiver running = window();
        if (running != null) {
            running.onReceive(context, intent);
            return;
        }
        if (intent.getStringExtra("button") == null) {
            return;
        }
        NotificationManager manager =
                (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
        if (manager != null) {
            int id = intent.getIntExtra("id", 0);
            manager.cancel(id);
            boolean last = true;
            for (StatusBarNotification one : manager.getActiveNotifications()) {
                last &= one.getId() == id || GROUP.equals(one.getTag())
                        || !GROUP.equals(one.getNotification().getGroup());
            }
            if (last) {
                manager.cancel(GROUP, 0);
            }
        }
        final PendingResult pending = goAsync();
        final Context app = context.getApplicationContext();
        new Thread(new Runnable() {
            @Override
            public void run() {
                try {
                    BroadcastReceiver opened = handled(app, intent) ? null : keep(app, intent);
                    if (opened != null) {
                        opened.onReceive(app, intent);
                    }
                } finally {
                    pending.finish();
                }
            }
        }, "frus-notification").start();
    }

    /** Whether the application's entry point took the press. */
    private static boolean handled(Context app, Intent press) {
        String button = press.getStringExtra("button");
        // The button's length, the button, the data.
        String input = button.codePointCount(0, button.length()) + ";" + button + data(press);
        try {
            // In the package only when the application declares entry points.
            Class<?> service = Class.forName("dev.frus.FrusJobService");
            Object outcome = service.getMethod("run", Context.class, String.class, String.class)
                    .invoke(null, app, ENTRY, input);
            return Integer.valueOf(0).equals(outcome);
        } catch (ClassNotFoundException none) {
            return false;
        } catch (InvocationTargetException failure) {
            Log.e(TAG, "the entry point " + ENTRY + " could not run", failure.getCause());
            return false;
        } catch (ReflectiveOperationException failure) {
            Log.e(TAG, "the entry point " + ENTRY + " could not run", failure);
            return false;
        }
    }
}
