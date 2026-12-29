// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.push;

import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Base64;
import android.util.Log;
import dev.frus.plugin.Answer;
import java.security.GeneralSecurityException;
import java.security.KeyPair;
import java.security.SecureRandom;
import java.security.interfaces.ECPublicKey;
import java.util.ArrayList;
import java.util.List;
import java.util.Objects;
import java.util.UUID;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * UnifiedPush (its Android specification 3.1): another application, the distributor, keeps the
 * one connection to a push server and hands each application its messages. The registration is
 * kept in the preferences, for the receiver to read in a new process.
 */
final class UnifiedPush {
    private static final String TO = "org.unifiedpush.android.distributor.";
    private static final int URL = Base64.URL_SAFE | Base64.NO_WRAP | Base64.NO_PADDING;
    private static final long PATIENCE_MS = 10_000;
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    /** The calls to {@link #token} not answered yet, on the main thread only. */
    private static final List<Answer<String>> WAITING = new ArrayList<>();

    private final Context context;
    private final SharedPreferences kept;

    UnifiedPush(Context context) {
        this.context = context;
        kept = context.getSharedPreferences("dev.frus.push", Context.MODE_PRIVATE);
    }

    // --- The distributors ---

    /** The packages of the installed distributors. */
    List<String> distributors() {
        List<String> found = new ArrayList<>();
        for (ResolveInfo info : context.getPackageManager()
                .queryBroadcastReceivers(new Intent(TO + "REGISTER"), 0)) {
            String name = info.activityInfo.packageName;
            if (!found.contains(name)) found.add(name);
        }
        return found;
    }

    /** The one the person made the default for UnifiedPush's links, of {@code installed}. */
    String preferred(List<String> installed) {
        if (installed.size() == 1) return installed.get(0);
        ResolveInfo link = context.getPackageManager().resolveActivity(
                new Intent(Intent.ACTION_VIEW, Uri.parse("unifiedpush://link")),
                PackageManager.MATCH_DEFAULT_ONLY);
        // Without a default one, it is the system's chooser.
        String name = link == null ? null : link.activityInfo.packageName;
        return installed.contains(name) ? name : null;
    }

    /** The distributor of the registration there is, or null. */
    String current() {
        return kept.getString("distributor", null);
    }

    boolean knows(String token) {
        return token != null && token.equals(kept.getString("token", null));
    }

    // --- The registration ---

    /**
     * Registers with {@code distributor}, again if it is done already, as the specification
     * asks at each start, and answers the subscription.
     */
    void token(final String distributor, String serverKey, final Answer<String> answer) {
        if (kept.getString("token", null) == null || !distributor.equals(current())
                || !Objects.equals(serverKey, kept.getString("vapid", null))) {
            unregister();
            try {
                start(distributor, serverKey);
            } catch (GeneralSecurityException e) {
                answer.error("failed", "no keys could be made: " + e.getMessage(), null);
                return;
            }
        }
        WAITING.add(answer);
        register();
        MAIN.postDelayed(new Runnable() {
            @Override
            public void run() {
                if (!WAITING.remove(answer)) return;
                String known = subscription();
                if (known != null) {
                    answer.success(known);
                } else {
                    answer.error("service_unavailable", distributor + " did not answer", null);
                }
            }
        }, PATIENCE_MS);
    }

    /** Writes a registration with keys of its own. */
    private void start(String distributor, String serverKey) throws GeneralSecurityException {
        KeyPair keys = WebPush.keys();
        byte[] auth = new byte[16];
        new SecureRandom().nextBytes(auth);
        kept.edit()
                .putString("distributor", distributor)
                .putString("token", UUID.randomUUID().toString())
                .putString("vapid", serverKey)
                .putString("private", text(keys.getPrivate().getEncoded()))
                .putString("public", text(WebPush.point((ECPublicKey) keys.getPublic())))
                .putString("auth", text(auth))
                .remove("endpoint")
                .commit();
    }

    private void register() {
        Intent intent = to("REGISTER");
        String serverKey = kept.getString("vapid", null);
        if (serverKey != null) intent.putExtra("vapid", serverKey);
        CharSequence label = context.getApplicationInfo().loadLabel(context.getPackageManager());
        String name = label.toString();
        // 100 bytes at most, of four a character at most.
        intent.putExtra("message", name.length() > 25 ? name.substring(0, 25) : name);
        send(intent);
    }

    /** Gives the registration up, if there is one. */
    void unregister() {
        if (kept.getString("token", null) == null) return;
        send(to("UNREGISTER"));
        forget();
    }

    private void forget() {
        kept.edit().remove("distributor").remove("token").remove("vapid").remove("private")
                .remove("public").remove("auth").remove("endpoint").commit();
    }

    void acknowledge(String id) {
        if (id != null) send(to("MESSAGE_ACK").putExtra("id", id));
    }

    private Intent to(String action) {
        return new Intent(TO + action).setPackage(current())
                .putExtra("token", kept.getString("token", null));
    }

    /** Sends {@code intent} with what proves who sends it. */
    private void send(Intent intent) {
        intent.addFlags(Intent.FLAG_INCLUDE_STOPPED_PACKAGES);
        if (Build.VERSION.SDK_INT >= 34) {
            try {
                // BroadcastOptions, by name: the build may compile against an older Android.
                Class<?> options = Class.forName("android.app.BroadcastOptions");
                Object made = options.getMethod("makeBasic").invoke(null);
                options.getMethod("setShareIdentityEnabled", boolean.class).invoke(made, true);
                context.sendBroadcast(
                        intent, null, (Bundle) options.getMethod("toBundle").invoke(made));
                return;
            } catch (ReflectiveOperationException e) {
                Log.e("frus", "push: the application's identity could not be shared", e);
            }
        }
        int flags = Build.VERSION.SDK_INT >= 23 ? PendingIntent.FLAG_IMMUTABLE : 0;
        intent.putExtra("pi", PendingIntent.getBroadcast(
                context, 0, new Intent("org.unifiedpush.dummy_app"), flags));
        context.sendBroadcast(intent);
    }

    // --- What the distributor answers, on the main thread ---

    void endpoint(String endpoint) {
        if (endpoint == null) return;
        boolean same = endpoint.equals(kept.getString("endpoint", null));
        kept.edit().putString("endpoint", endpoint).commit();
        String all = subscription();
        if (WAITING.isEmpty()) {
            if (!same) FrusPush.tokenChanged(all);
            return;
        }
        for (Answer<String> answer : taken()) answer.success(all);
    }

    void failed(String reason) {
        // Refused after it was accepted: the specification says to go on with it.
        if (kept.getString("endpoint", null) != null) return;
        String who = current();
        // The next registration needs another token.
        forget();
        String code = "service_unavailable";
        String text = who + " could not register: " + reason;
        if ("VAPID_REQUIRED".equals(reason)) {
            code = "not_configured";
            text = who + " needs your server's public key: call frus_push::set_web_key";
        } else if ("ACTION_REQUIRED".equals(reason)) {
            code = "action_required";
            text = who + " needs the person to open it";
        }
        for (Answer<String> answer : taken()) answer.error(code, text, null);
    }

    /** The registration ended; {@code next} is the distributor to go on with, or null. */
    void unregistered(String next) {
        String serverKey = kept.getString("vapid", null);
        forget();
        if (next == null || !distributors().contains(next)) return;
        try {
            start(next, serverKey);
            register();
        } catch (GeneralSecurityException e) {
            Log.e("frus", "push: no keys could be made", e);
        }
    }

    private static List<Answer<String>> taken() {
        List<Answer<String>> all = new ArrayList<>(WAITING);
        WAITING.clear();
        return all;
    }

    // --- The subscription ---

    /** What a server's Web Push library takes, as a browser writes it; null without endpoint. */
    private String subscription() {
        String endpoint = kept.getString("endpoint", null);
        if (endpoint == null) return null;
        try {
            return new JSONObject()
                    .put("endpoint", endpoint)
                    .put("keys", new JSONObject()
                            .put("p256dh", kept.getString("public", null))
                            .put("auth", kept.getString("auth", null)))
                    // org.json writes "/" as "\\/", which is right but no browser does.
                    .toString().replace("\\/", "/");
        } catch (JSONException impossible) {
            throw new IllegalStateException(impossible);
        }
    }

    /** What {@code body} says, encrypted for this registration. */
    byte[] open(byte[] body) throws GeneralSecurityException {
        String own = kept.getString("private", null);
        if (own == null) throw new GeneralSecurityException("no registration");
        return WebPush.open(body, bytes(own), bytes(kept.getString("public", "")),
                bytes(kept.getString("auth", "")));
    }

    /** {@code id}, or one of our own: a tap is told from the next by it. */
    static String id(String id) {
        return id != null ? id : UUID.randomUUID().toString();
    }

    private static String text(byte[] bytes) {
        return Base64.encodeToString(bytes, URL);
    }

    private static byte[] bytes(String text) {
        return Base64.decode(text, URL);
    }
}
