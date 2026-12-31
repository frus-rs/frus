// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.push;

import android.app.Activity;
import android.app.ActivityManager;
import android.app.Application;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import dev.frus.plugin.Answer;
import dev.frus.plugin.Emitter;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** The plugin's Android side, over Firebase Cloud Messaging or UnifiedPush. */
public final class FrusPush extends PushApi implements Application.ActivityLifecycleCallbacks {
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    /** Who listens, on the main thread only. */
    private static Emitter<PushApi.Message> messages;
    private static Emitter<String> tokens;

    private static final String FIREBASE = "firebase";
    /** The server's public key, for a registration with UnifiedPush. */
    private String serverKey;

    private Emitter<PushApi.Message> opened;
    /** The id of the last message given to {@code opened}: its intent stays the activity's. */
    private String lastOpened;

    @Override
    public void onAttach() {
        ((Application) getContext()).registerActivityLifecycleCallbacks(this);
    }

    // --- The service ---

    /** Firebase, or null when the crate is built without it. */
    private static Firebase firebase() {
        try {
            return (Firebase) Class.forName("dev.frus.push.FirebaseSide")
                    .getDeclaredConstructor().newInstance();
        } catch (ReflectiveOperationException none) {
            return null;
        }
    }

    /** Firebase when it can work here: a project in the package, and Google Play services. */
    private static Firebase firebase(Context context) {
        Firebase firebase = firebase();
        if (firebase == null || !firebase.configured(context)) return null;
        try {
            return context.getPackageManager()
                    .getApplicationInfo("com.google.android.gms", 0).enabled ? firebase : null;
        } catch (PackageManager.NameNotFoundException none) {
            return null;
        }
    }

    private static SharedPreferences kept(Context context) {
        return context.getSharedPreferences("dev.frus.push", Context.MODE_PRIVATE);
    }

    /**
     * The service to use: the one chosen, while it is there; else Firebase, the distributor
     * registered with, or the person's default one. Null, once {@code answer} has the reason,
     * when there is none.
     */
    private String service(UnifiedPush push, Answer<?> answer) {
        Context context = getContext();
        List<String> installed = push.distributors();
        boolean firebase = firebase(context) != null;
        String chosen = kept(context).getString("service", null);
        if (FIREBASE.equals(chosen) ? firebase : installed.contains(chosen)) return chosen;
        if (firebase) return FIREBASE;
        if (installed.contains(push.current())) return push.current();
        if (!installed.isEmpty()) {
            String preferred = push.preferred(installed);
            if (preferred == null) {
                answer.error("choose_service", "several UnifiedPush applications are installed:"
                        + " let the person choose among frus_push::services()", null);
            }
            return preferred;
        }
        Firebase without = firebase();
        // Firebase says itself that Google Play services are missing.
        if (without != null && without.configured(context)) return FIREBASE;
        answer.error("not_configured", without == null
                ? "no UnifiedPush application (such as ntfy) is installed"
                : "the package has no Firebase project (google-services.json beside the"
                        + " application's Cargo.toml), and no UnifiedPush application (such as"
                        + " ntfy) is installed", null);
        return null;
    }

    @Override
    public void services(Answer<List<PushApi.Service>> answer) {
        Context context = getContext();
        List<PushApi.Service> all = new ArrayList<>();
        if (firebase(context) != null) {
            all.add(new PushApi.Service(FIREBASE, "Firebase Cloud Messaging"));
        }
        PackageManager packages = context.getPackageManager();
        for (String name : new UnifiedPush(context).distributors()) {
            String label = name;
            try {
                label = packages.getApplicationInfo(name, 0).loadLabel(packages).toString();
            } catch (PackageManager.NameNotFoundException gone) {
                // Its package's name will do.
            }
            all.add(new PushApi.Service(name, label));
        }
        answer.success(all);
    }

    @Override
    public void useService(String id, Answer<Void> answer) {
        Context context = getContext();
        if (id != null && !(FIREBASE.equals(id) ? firebase(context) != null
                : new UnifiedPush(context).distributors().contains(id))) {
            answer.error("unsupported", "this device has no service \"" + id + "\"", null);
            return;
        }
        kept(context).edit().putString("service", id).commit();
        answer.success(null);
    }

    /** For UnifiedPush, whose addresses are Web Push's. */
    @Override
    public void setWebKey(String key, Answer<Void> answer) {
        serverKey = key.trim().replace("=", "");
        answer.success(null);
    }

    @Override
    public void token(Answer<String> answer) {
        UnifiedPush push = new UnifiedPush(getContext());
        String service = service(push, answer);
        if (service == null) return;
        if (FIREBASE.equals(service)) {
            push.unregister();
            firebase().token(answer);
        } else {
            push.token(service, serverKey, answer);
        }
    }

    @Override
    public void deleteToken(Answer<Void> answer) {
        UnifiedPush push = new UnifiedPush(getContext());
        if (push.current() != null) {
            push.unregister();
            answer.success(null);
            return;
        }
        String service = service(push, answer);
        if (FIREBASE.equals(service)) {
            firebase().deleteToken(answer);
        } else if (service != null) {
            // Never registered.
            answer.success(null);
        }
    }

    /** Firebase for a topic, or null once {@code answer} says there is none. */
    private Firebase topics(Answer<?> answer) {
        String service = service(new UnifiedPush(getContext()), answer);
        if (FIREBASE.equals(service)) return firebase();
        if (service != null) {
            answer.error("unsupported",
                    "UnifiedPush has no topics: keep the list of tokens on your server", null);
        }
        return null;
    }

    @Override
    public void subscribe(String topic, Answer<Void> answer) {
        Firebase firebase = topics(answer);
        if (firebase != null) firebase.subscribe(topic, answer);
    }

    @Override
    public void unsubscribe(String topic, Answer<Void> answer) {
        Firebase firebase = topics(answer);
        if (firebase != null) firebase.unsubscribe(topic, answer);
    }

    @Override
    public void dismiss(String collapseKey, Answer<Void> answer) {
        Incoming.dismiss(getContext(), collapseKey);
        answer.success(null);
    }

    // --- What arrives ---

    @Override
    public void listenMessages(Emitter<PushApi.Message> events) {
        messages = events;
    }

    @Override
    public void cancelMessages() {
        messages = null;
    }

    @Override
    public void listenTokenChanges(Emitter<String> events) {
        tokens = events;
    }

    @Override
    public void cancelTokenChanges() {
        tokens = null;
    }

    /** Whether the application is what the person looks at. */
    static boolean inFront() {
        ActivityManager.RunningAppProcessInfo state = new ActivityManager.RunningAppProcessInfo();
        ActivityManager.getMyMemoryState(state);
        return state.importance <= ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND;
    }

    /** Gives {@code message} to who listens, from any thread. */
    static void deliver(final PushApi.Message message) {
        MAIN.post(new Runnable() {
            @Override
            public void run() {
                if (messages != null) messages.success(message);
            }
        });
    }

    static void tokenChanged(final String token) {
        MAIN.post(new Runnable() {
            @Override
            public void run() {
                if (tokens != null) tokens.success(token);
            }
        });
    }

    /** Firebase's new address, unless messages come through another service. */
    static void firebaseToken(Context context, String token) {
        if (new UnifiedPush(context).current() == null) tokenChanged(token);
    }

    // --- A notification tapped ---

    @Override
    public void listenOpened(Emitter<PushApi.Message> events) {
        opened = events;
        look(getActivity());
    }

    @Override
    public void cancelOpened() {
        opened = null;
    }

    /** The message in the intent that opened {@code activity}, given once. */
    private void look(Activity activity) {
        if (opened == null || activity == null) return;
        Intent intent = activity.getIntent();
        long heading = intent == null ? 0 : intent.getLongExtra(Incoming.GROUP, 0);
        if (heading != 0) {
            // The intent stays the activity's, even one the system makes again: the messages that
            // came since are not under the heading the person tapped.
            SharedPreferences kept = kept(activity);
            if (heading <= kept.getLong("heading", 0)) return;
            kept.edit().putLong("heading", heading).apply();
            for (PushApi.Message one : Incoming.takeAll(activity)) opened.success(one);
            return;
        }
        PushApi.Message message = tapped(intent);
        if (message == null || message.id.equals(lastOpened)) return;
        lastOpened = message.id;
        opened.success(message);
        // Its own notification may still be leaving the shade.
        Incoming.tidy(activity, Incoming.tag(message));
    }

    /** The message whose notification {@code intent} comes from: Firebase puts it in extras, and so do we. */
    static PushApi.Message tapped(Intent intent) {
        Bundle extras = intent == null ? null : intent.getExtras();
        // Brought back from the list of recent applications: the same intent, not a new tap.
        if (extras == null || (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) {
            return null;
        }
        String ours = extras.getString(Incoming.TAPPED);
        if (ours != null) return Payload.read(ours.getBytes(StandardCharsets.UTF_8), "");
        String id = extras.getString("google.message_id", extras.getString("message_id"));
        if (id == null) return null;
        Map<String, String> data = new HashMap<>();
        for (String key : extras.keySet()) {
            Object value = extras.get(key);
            boolean own = key.startsWith("google.") || key.startsWith("gcm.") || key.equals("from")
                    || key.equals("message_id") || key.equals("message_type")
                    || key.equals("collapse_key");
            if (!own && value instanceof String) data.put(key, (String) value);
        }
        Object sent = extras.get("google.sent_time");
        Long at = null;
        try {
            if (sent != null) at = Long.valueOf(sent.toString());
        } catch (NumberFormatException unknown) {
            // Left out.
        }
        return new PushApi.Message(id, extras.getString("from"), at,
                extras.getString("collapse_key"), null, data);
    }

    @Override
    public void onActivityResumed(Activity activity) {
        look(activity);
    }

    @Override
    public void onActivityCreated(Activity activity, Bundle state) {}

    @Override
    public void onActivityStarted(Activity activity) {}

    @Override
    public void onActivityPaused(Activity activity) {}

    @Override
    public void onActivityStopped(Activity activity) {}

    @Override
    public void onActivitySaveInstanceState(Activity activity, Bundle state) {}

    @Override
    public void onActivityDestroyed(Activity activity) {}
}
