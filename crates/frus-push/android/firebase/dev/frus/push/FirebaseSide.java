// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.push;

import android.content.Context;
import com.google.android.gms.tasks.OnCompleteListener;
import com.google.android.gms.tasks.Task;
import com.google.firebase.FirebaseApp;
import com.google.firebase.messaging.FirebaseMessaging;
import dev.frus.plugin.Answer;

/** Firebase Cloud Messaging. {@link FrusPush} finds it by its name. */
final class FirebaseSide implements Firebase {
    @Override
    public boolean configured(Context context) {
        return !FirebaseApp.getApps(context).isEmpty();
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

    @Override
    public void token(Answer<String> answer) {
        answer(FirebaseMessaging.getInstance().getToken(), answer);
    }

    @Override
    public void deleteToken(Answer<Void> answer) {
        answer(FirebaseMessaging.getInstance().deleteToken(), answer);
    }

    @Override
    public void subscribe(String topic, Answer<Void> answer) {
        answer(FirebaseMessaging.getInstance().subscribeToTopic(topic), answer);
    }

    @Override
    public void unsubscribe(String topic, Answer<Void> answer) {
        answer(FirebaseMessaging.getInstance().unsubscribeFromTopic(topic), answer);
    }
}
