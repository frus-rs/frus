package dev.frus.input;

import android.app.Activity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.service.notification.StatusBarNotification;

import org.json.JSONArray;
import org.json.JSONException;

import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.Random;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * The system's notifications (milestone 703), posted for the native side and answered back
 * to it.
 *
 * <p>A click on a notification opens the application through its launch intent, directly:
 * since Android 12 a notification may not start an activity from a broadcast. Its buttons and
 * its dismissal are broadcasts to a receiver registered here, which records the answer for the
 * native side to collect. A notification that has left the shade with no answer recorded was
 * therefore clicked: the dismissal has its own broadcast, and a click does not.
 *
 * <p>A notification outlives the process that posted it (milestone 1060). Each intent carries the
 * run it comes from: one of an earlier run has nobody waiting for its answer, which goes to the
 * application's {@code on_notification} instead. A button then reaches the package's own
 * receiver ({@code dev.frus.FrusNotificationReceiver}, which {@code frus build} declares), as a
 * receiver registered here is gone with the process.
 *
 * <p>Several notifications are gathered under a heading. Left to itself the system makes one,
 * whose click opens the application without a word and takes them all away; the heading posted
 * here says what it held.
 *
 * <p>No call needs the UI thread but {@link #ask}, which runs itself there.
 */
public final class FrusNotifications extends BroadcastReceiver {
    private static final String CHANNEL = "frus.notifications";
    private static final String QUIET_CHANNEL = "frus.notifications.silent";
    private static final String PERMISSION = "android.permission.POST_NOTIFICATIONS";
    /** What a button or a dismissal answers; read by the native side. */
    private static final ConcurrentHashMap<Integer, String> ANSWERS = new ConcurrentHashMap<>();
    /**
     * The next notification's number, from a random one: those of an earlier run may still be in
     * the shade, and must not be replaced. Below 2^27, as an intent's number is 16 times it.
     */
    private static final AtomicInteger NEXT = new AtomicInteger(1 + new Random().nextInt(1 << 26));
    /** This run of the application. */
    private static final String RUN = UUID.randomUUID().toString();
    private static final String STORE = "dev.frus.notifications";
    private static final String TOLD = "told";
    private static final int MOST = 50;
    /** The group of the notifications, and the tag of its heading. Also in the package's receiver. */
    private static final String GROUP = "dev.frus.notifications";
    /** The extra that holds a notification's key, a background job's too. */
    private static final String KEY = "dev.frus.notification.key";
    /** The last notification of this run with each key: it may not be in the shade yet. */
    private static final ConcurrentHashMap<String, Integer> KEYED = new ConcurrentHashMap<>();
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static Runnable gathering;
    private static FrusNotifications receiver;
    /** The package's own receiver, or null when its manifest declares none. */
    private static ComponentName declared;

    private FrusNotifications() {}

    private static String action(Context context) {
        return context.getPackageName() + ".frus.NOTIFICATION";
    }

    /**
     * Registers the receiver of the answers, once, and gives the application the buttons pressed
     * while it was closed. {@code name} is the package's own receiver.
     */
    public static synchronized void listen(Activity activity, String name) {
        if (receiver != null) {
            return;
        }
        receiver = new FrusNotifications();
        Context app = activity.getApplicationContext();
        IntentFilter filter = new IntentFilter(action(app));
        if (Build.VERSION.SDK_INT >= 33) {
            app.registerReceiver(receiver, filter, Context.RECEIVER_NOT_EXPORTED);
        } else {
            app.registerReceiver(receiver, filter);
        }
        ComponentName own = new ComponentName(app.getPackageName(), name);
        try {
            app.getPackageManager().getReceiverInfo(own, 0);
            Object kept = activity.getClassLoader().loadClass(name)
                    .getMethod("attach", Context.class, BroadcastReceiver.class)
                    .invoke(null, app, receiver);
            declared = own;
            String[] presses = (String[]) kept;
            for (int i = 0; i + 1 < presses.length; i += 2) {
                FrusIntents.notification(presses[i], presses[i + 1]);
            }
        } catch (PackageManager.NameNotFoundException none) {
            // Not made by `frus build`: its buttons are heard while the process lives.
        } catch (ReflectiveOperationException e) {
            android.util.Log.w("frus", "the buttons of notifications: " + e);
        }
        gather(app);
    }

    /** The application's notifications in the shade, oldest first, without their heading. */
    private static ArrayList<StatusBarNotification> shown(NotificationManager manager) {
        ArrayList<StatusBarNotification> shown = new ArrayList<>();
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

    /**
     * Gives several notifications their heading, and takes it away once none is left. In a
     * moment: the system takes one to show or remove a notification, and several may come at once.
     */
    private static synchronized void gather(final Context app) {
        if (gathering != null) {
            MAIN.removeCallbacks(gathering);
        }
        gathering = new Runnable() {
            @Override
            public void run() {
                NotificationManager manager =
                        (NotificationManager) app.getSystemService(Context.NOTIFICATION_SERVICE);
                if (manager == null) {
                    return;
                }
                int count = shown(manager).size();
                boolean headed = false;
                for (StatusBarNotification one : manager.getActiveNotifications()) {
                    headed |= GROUP.equals(one.getTag());
                }
                if (count == 0 && headed) {
                    manager.cancel(GROUP, 0);
                } else if (count > 1 && !headed) {
                    manager.notify(GROUP, 0, heading(app));
                }
            }
        };
        MAIN.postDelayed(gathering, 400);
    }

    /** Takes away the notification with this key, whoever showed it (milestone 1061). */
    public static void dismiss(Context context, String key) {
        NotificationManager manager =
                (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
        if (manager == null) {
            return;
        }
        Integer last = KEYED.remove(key);
        if (last != null) {
            ANSWERS.put(last, "closed");
            manager.cancel(last);
        }
        for (StatusBarNotification one : manager.getActiveNotifications()) {
            if (key.equals(one.getNotification().extras.getString(KEY))) {
                manager.cancel(one.getTag(), one.getId());
            }
        }
        gather(context.getApplicationContext());
    }

    @SuppressWarnings("deprecation")
    private static Notification heading(Context app) {
        Notification.Builder builder;
        if (Build.VERSION.SDK_INT >= 26) {
            // Those it holds make their own sound.
            builder = new Notification.Builder(app, channel(app, true))
                    .setGroupAlertBehavior(Notification.GROUP_ALERT_CHILDREN);
        } else {
            builder = new Notification.Builder(app);
        }
        // It stays until its click is read: gone, it would take them with it.
        return builder.setSmallIcon(icon(app))
                .setContentTitle(app.getPackageManager().getApplicationLabel(
                        app.getApplicationInfo()))
                .setGroup(GROUP)
                .setGroupSummary(true)
                .setContentIntent(opening(app, NEXT.getAndIncrement(), 0, null, null, true))
                .build();
    }

    /** The system refuses a notification without an icon, and an application may have none. */
    private static int icon(Context app) {
        int icon = app.getApplicationInfo().icon;
        return icon != 0 ? icon : android.R.drawable.stat_notify_chat;
    }

    /** The channel of the notifications, or of the silent ones, made the first time. */
    private static String channel(Context app, boolean silent) {
        NotificationManager manager =
                (NotificationManager) app.getSystemService(Context.NOTIFICATION_SERVICE);
        String channel = silent ? QUIET_CHANNEL : CHANNEL;
        if (manager.getNotificationChannel(channel) == null) {
            NotificationChannel made = silent
                    ? new NotificationChannel(channel, "Silent notifications",
                            NotificationManager.IMPORTANCE_LOW)
                    : new NotificationChannel(channel, "Notifications",
                            NotificationManager.IMPORTANCE_DEFAULT);
            manager.createNotificationChannel(made);
        }
        return channel;
    }

    /**
     * The heading was clicked: all it held go away, and those of an earlier run are told to the
     * application together. Whoever waits for one of this run sees it gone, as for a click.
     */
    private static void openedAll(Context context) {
        NotificationManager manager =
                (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
        if (manager == null) {
            return;
        }
        ArrayList<String> gathered = new ArrayList<>();
        for (StatusBarNotification one : shown(manager)) {
            Bundle extras = one.getNotification().extras;
            if (!RUN.equals(extras.getString("dev.frus.notification.run"))) {
                String data = extras.getString("dev.frus.notification.data");
                gathered.add(data == null ? "" : data);
            }
            manager.cancel(one.getId());
        }
        manager.cancel(GROUP, 0);
        if (!gathered.isEmpty()) {
            FrusIntents.notifications(gathered);
        }
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        int id = intent.getIntExtra("id", 0);
        if (id == 0) {
            return;
        }
        String button = intent.getStringExtra("button");
        if (button != null) {
            pressed(context, id, intent.getStringExtra("run"), intent.getStringExtra("data"),
                    button);
        } else if (RUN.equals(intent.getStringExtra("run"))) {
            ANSWERS.put(id, "closed");
        }
        gather(context.getApplicationContext());
    }

    /** A button: the answer of whoever waits in this run, or the application's to hear. */
    private static void pressed(Context context, int id, String run, String data, String button) {
        if (RUN.equals(run)) {
            ANSWERS.put(id, "button:" + button);
        } else {
            FrusIntents.notification(data, button);
        }
        // A button leaves the notification in the shade unless it is taken away.
        NotificationManager manager =
                (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
        if (manager != null) {
            manager.cancel(id);
        }
    }

    /**
     * Whether {@code intent}, which opens the application, is one of a notification's: a click,
     * or a button that opens it. One of this run is answered by {@link #active} or
     * {@link #answer}; one of an earlier run goes to the application, once: the system gives an
     * activity it makes again the intent it was first opened with.
     */
    static boolean opened(Context context, Intent intent) {
        String run = intent.getStringExtra("dev.frus.notification.run");
        if (run == null) {
            return false;
        }
        int id = intent.getIntExtra("dev.frus.notification.id", 0);
        String button = intent.getStringExtra("dev.frus.notification.button");
        String data = intent.getStringExtra("dev.frus.notification.data");
        if (!first(context, run + "/" + id)) {
            return true;
        }
        if (intent.getBooleanExtra("dev.frus.notification.heading", false)) {
            openedAll(context);
            return true;
        }
        gather(context.getApplicationContext());
        if (button != null) {
            pressed(context, id, run, data, button);
        } else if (!RUN.equals(run)) {
            FrusIntents.notification(data, null);
        }
        return true;
    }

    /** Whether {@code notification} opens the application for the first time. */
    private static synchronized boolean first(Context context, String notification) {
        SharedPreferences store = context.getSharedPreferences(STORE, Context.MODE_PRIVATE);
        JSONArray told;
        try {
            told = new JSONArray(store.getString(TOLD, "[]"));
        } catch (JSONException unreadable) {
            told = new JSONArray();
        }
        JSONArray kept = new JSONArray();
        for (int i = 0; i < told.length(); i++) {
            String one = told.optString(i);
            if (one.equals(notification)) {
                return false;
            }
            if (i > told.length() - MOST) {
                kept.put(one);
            }
        }
        kept.put(notification);
        store.edit().putString(TOLD, kept.toString()).apply();
        return true;
    }

    /**
     * Whether notifications may be shown: 1 they may, 0 the person has not said (on Android 13
     * and later, until they answer the question {@link #ask} puts), -1 they may not — turned off
     * for the application, or the permission is missing from its manifest.
     */
    public static int allowed(Activity activity) {
        NotificationManager manager =
                (NotificationManager) activity.getSystemService(Context.NOTIFICATION_SERVICE);
        if (manager == null) {
            return -1;
        }
        if (Build.VERSION.SDK_INT >= 33
                && activity.checkSelfPermission(PERMISSION) != PackageManager.PERMISSION_GRANTED) {
            return declared(activity) ? 0 : -1;
        }
        return manager.areNotificationsEnabled() ? 1 : -1;
    }

    /** Whether the application's manifest asks for the permission to post notifications. */
    private static boolean declared(Activity activity) {
        try {
            String[] wanted = activity.getPackageManager()
                    .getPackageInfo(activity.getPackageName(), PackageManager.GET_PERMISSIONS)
                    .requestedPermissions;
            if (wanted != null) {
                for (String permission : wanted) {
                    if (PERMISSION.equals(permission)) {
                        return true;
                    }
                }
            }
        } catch (PackageManager.NameNotFoundException e) {
            // Its own package is always found; nothing to do.
        }
        return false;
    }

    /**
     * Whether the activity's window has the focus: lost while the permission's question is up,
     * given back once it is answered — the one sign of a refusal, which leaves the permission
     * as it was before the question.
     */
    public static boolean focused(Activity activity) {
        return activity.hasWindowFocus();
    }

    /** Asks the person for the permission to post notifications (Android 13 and later). */
    public static void ask(final Activity activity) {
        if (Build.VERSION.SDK_INT < 33) {
            return;
        }
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                activity.requestPermissions(new String[] {PERMISSION}, 0x7f01);
            }
        });
    }

    /**
     * Posts a notification; its number, which {@link #active} and {@link #answer} take, or 0
     * when it could not be. {@code opens} says which buttons open the application. It takes the
     * place of the one with its {@code key}, unless that is null.
     */
    @SuppressWarnings("deprecation")
    public static int post(Activity activity, String title, String body, String[] buttonIds,
            String[] buttonLabels, boolean[] opens, String image, boolean silent, String data,
            String key) {
        Context app = activity.getApplicationContext();
        NotificationManager manager =
                (NotificationManager) app.getSystemService(Context.NOTIFICATION_SERVICE);
        if (manager == null) {
            return 0;
        }
        if (key != null) {
            dismiss(app, key);
        }
        int id = NEXT.getAndIncrement();
        Notification.Builder builder;
        if (Build.VERSION.SDK_INT >= 26) {
            builder = new Notification.Builder(app, channel(app, silent));
        } else {
            builder = new Notification.Builder(app);
            if (!silent) {
                builder.setDefaults(Notification.DEFAULT_ALL);
            }
        }
        // What the heading's click reads.
        Bundle own = new Bundle();
        own.putString("dev.frus.notification.run", RUN);
        own.putString("dev.frus.notification.data", data);
        own.putString(KEY, key);
        builder.setSmallIcon(icon(app))
                .setGroup(GROUP)
                .addExtras(own)
                .setContentTitle(title)
                .setAutoCancel(true)
                .setDeleteIntent(dismissing(app, id));
        if (body != null && !body.isEmpty()) {
            builder.setContentText(body);
        }
        PendingIntent open = opening(app, id, 0, data, null, false);
        if (open != null) {
            builder.setContentIntent(open);
        }
        for (int i = 0; i < buttonIds.length && i < 3; i++) {
            PendingIntent press =
                    opens[i] ? opening(app, id, i + 1, data, buttonIds[i], false) : null;
            if (press == null) {
                press = pressing(app, id, i + 1, data, buttonIds[i]);
            }
            builder.addAction(
                    new Notification.Action.Builder(0, buttonLabels[i], press).build());
        }
        if (image != null) {
            Bitmap picture = BitmapFactory.decodeFile(image);
            if (picture != null) {
                builder.setLargeIcon(picture)
                        .setStyle(new Notification.BigPictureStyle().bigPicture(picture));
            }
        }
        if (key != null) {
            KEYED.put(key, id);
        }
        manager.notify(id, builder.build());
        gather(app);
        return id;
    }

    /** Opens the application for notification `id`, for its `button`, or for the heading. */
    private static PendingIntent opening(Context app, int id, int slot, String data,
            String button, boolean heading) {
        Intent launch = app.getPackageManager().getLaunchIntentForPackage(app.getPackageName());
        if (launch == null) {
            return null;
        }
        // Into the running activity, never beside it: a second NativeActivity in the same
        // process cannot start (its event loop cannot be made twice). The launcher's own
        // intent only reaches the running one when the application was started from the
        // launcher; these flags make it do so however it was started.
        launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP)
                .putExtra("dev.frus.notification.run", RUN)
                .putExtra("dev.frus.notification.id", id)
                .putExtra("dev.frus.notification.heading", heading)
                .putExtra("dev.frus.notification.data", data)
                .putExtra("dev.frus.notification.button", button);
        return PendingIntent.getActivity(app, id * 16 + slot, launch, flags());
    }

    /**
     * A broadcast to the receiver here that notification `id` was dismissed: never to the
     * package's, which would start the application's process for nothing.
     */
    private static PendingIntent dismissing(Context app, int id) {
        Intent intent = new Intent(action(app))
                .setPackage(app.getPackageName())
                .putExtra("run", RUN)
                .putExtra("id", id);
        return PendingIntent.getBroadcast(app, id * 16, intent, flags());
    }

    /** A broadcast that `button` was pressed, to the package's receiver when it has one. */
    private static PendingIntent pressing(Context app, int id, int slot, String data,
            String button) {
        Intent intent = new Intent(action(app))
                .putExtra("run", RUN)
                .putExtra("id", id)
                .putExtra("data", data)
                .putExtra("button", button);
        if (declared != null) {
            intent.setComponent(declared);
        } else {
            intent.setPackage(app.getPackageName());
        }
        return PendingIntent.getBroadcast(app, id * 16 + slot, intent, flags());
    }

    /** An intent that happens to have the number of one left from an earlier run replaces it. */
    private static int flags() {
        return PendingIntent.FLAG_CANCEL_CURRENT
                | (Build.VERSION.SDK_INT >= 23 ? PendingIntent.FLAG_IMMUTABLE : 0);
    }

    /** Whether notification `id` is still in the shade. */
    public static boolean active(Activity activity, int id) {
        NotificationManager manager =
                (NotificationManager) activity.getSystemService(Context.NOTIFICATION_SERVICE);
        if (manager == null) {
            return false;
        }
        for (StatusBarNotification shown : manager.getActiveNotifications()) {
            if (shown.getId() == id) {
                return true;
            }
        }
        return false;
    }

    /** The answer recorded for notification `id`, taken once; {@code null} when none is. */
    public static String answer(int id) {
        return ANSWERS.remove(id);
    }
}
