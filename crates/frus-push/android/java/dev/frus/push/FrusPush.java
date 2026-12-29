// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.push;

import android.app.Activity;
import android.app.ActivityManager;
import android.app.Application;
import android.content.Intent;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import com.google.android.gms.tasks.OnCompleteListener;
import com.google.android.gms.tasks.Task;
import com.google.firebase.FirebaseApp;
import com.google.firebase.messaging.FirebaseMessaging;
import com.google.firebase.messaging.RemoteMessage;
import dev.frus.plugin.Answer;
import dev.frus.plugin.Emitter;
import java.util.HashMap;
import java.util.Map;

/** The plugin's Android side, over Firebase Cloud Messaging. */
public final class FrusPush extends PushApi implements Application.ActivityLifecycleCallbacks {
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    /** Who listens, on the main thread only. */
    private static Emitter<PushApi.Message> messages;
    private static Emitter<String> tokens;

    private Emitter<PushApi.Message> opened;
    /** The id of the last message given to {@code opened}: its intent stays the activity's. */
    private String lastOpened;

    @Override
    public void onAttach() {
        ((Application) getContext()).registerActivityLifecycleCallbacks(this);
    }

    private boolean configured(Answer<?> answer) {
        if (!FirebaseApp.getApps(getContext()).isEmpty()) return true;
        answer.error("not_configured", "the package has no Firebase project: put"
                + " google-services.json beside the application's Cargo.toml", null);
        return false;
    }

    private static <T> void answer(Task<T> task, final Answer<T> answer) {
        task.addOnCompleteListener(new OnCompleteListener<T>() {
            @Override
            public void onComplete(Task<T> done) {
                if (done.isSuccessful()) {
                    answer.success(done.getResult());
                    return;
                }
                Exception why = done.getException();
                String text = String.valueOf(why == null ? null : why.getMessage());
                // Google Play services are missing, or cannot reach the network.
                boolean away = text.contains("SERVICE_NOT_AVAILABLE")
                        || text.contains("MISSING_INSTANCEID_SERVICE");
                answer.error(away ? "service_unavailable" : "failed", text, null);
            }
        });
    }

    /** The web's alone. */
    @Override
    public void setWebKey(String key, Answer<Void> answer) {
        answer.success(null);
    }

    @Override
    public void token(Answer<String> answer) {
        if (configured(answer)) answer(FirebaseMessaging.getInstance().getToken(), answer);
    }

    @Override
    public void deleteToken(Answer<Void> answer) {
        if (configured(answer)) answer(FirebaseMessaging.getInstance().deleteToken(), answer);
    }

    @Override
    public void subscribe(String topic, Answer<Void> answer) {
        if (configured(answer)) {
            answer(FirebaseMessaging.getInstance().subscribeToTopic(topic), answer);
        }
    }

    @Override
    public void unsubscribe(String topic, Answer<Void> answer) {
        if (configured(answer)) {
            answer(FirebaseMessaging.getInstance().unsubscribeFromTopic(topic), answer);
        }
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

    static PushApi.Message message(RemoteMessage from) {
        RemoteMessage.Notification shown = from.getNotification();
        return new PushApi.Message(from.getMessageId(), from.getFrom(),
                from.getSentTime() == 0 ? null : from.getSentTime(), from.getCollapseKey(),
                shown == null ? null : new PushApi.Notification(shown.getTitle(), shown.getBody(),
                        shown.getImageUrl() == null ? null : shown.getImageUrl().toString()),
                new HashMap<>(from.getData()));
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
        PushApi.Message message = tapped(activity.getIntent());
        if (message == null || message.id.equals(lastOpened)) return;
        lastOpened = message.id;
        opened.success(message);
    }

    /** The message whose notification {@code intent} comes from: Firebase puts it in extras. */
    static PushApi.Message tapped(Intent intent) {
        Bundle extras = intent == null ? null : intent.getExtras();
        // Brought back from the list of recent applications: the same intent, not a new tap.
        if (extras == null || (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) {
            return null;
        }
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
