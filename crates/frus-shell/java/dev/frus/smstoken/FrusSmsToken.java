// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.smstoken;

import android.app.Activity;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.provider.Telephony;
import android.telephony.SmsManager;
import android.telephony.SmsMessage;
import android.util.Base64;

import java.math.BigInteger;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.util.Arrays;

/**
 * Android's own application-specific SMS (milestone 1023): the system hands an SMS that holds
 * a token to the application that asked for it, with no permission, no prompt and no Google
 * Play services. The token is made for one request (Android 8), or is the application's hash,
 * the same one the SMS Retriever API uses (Android 10).
 *
 * The system keeps one request per application, so does this class. A request is answered once
 * through {@link #nativeAnswer}, from the main thread.
 */
public final class FrusSmsToken {
    /** The message arrived; {@code text} is the whole SMS. */
    static final int RECEIVED = 0;
    /** No message came in time. */
    static final int TIMED_OUT = 2;
    /** Anything else; {@code text} says what. */
    static final int FAILED = 4;

    /** What an answer of {@link #create} that is not a token starts with: no token holds it. */
    private static final String ERROR = "!";
    /** How long the system keeps a request made with the application's hash. */
    private static final long HASH_WAIT_MILLIS = 5 * 60 * 1000;

    /** The answer to request {@code request}. */
    static native void nativeAnswer(long request, int code, String text);

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    /** The request being waited for. */
    private static Wait waiting;

    private FrusSmsToken() {}

    /**
     * The tokens this device can make: 0 for none, 1 for a token made for one request, 2 for
     * the application's hash as well.
     */
    public static int support(Context context) {
        if (Build.VERSION.SDK_INT < 26 || !context.getPackageManager()
                .hasSystemFeature(PackageManager.FEATURE_TELEPHONY)) {
            return 0;
        }
        return Build.VERSION.SDK_INT >= 29 ? 2 : 1;
    }

    /**
     * Asks the system for the next SMS that holds the token answered. With {@code hash}, the
     * token is the application's hash and the SMS must start with one of {@code prefixes}
     * (separated by commas; null for any start). An answer starting with "!" is an error.
     */
    public static synchronized String create(Activity activity, long request, boolean hash,
            String prefixes) {
        if (waiting != null) {
            waiting.stop();
        }
        Wait wait = new Wait(activity.getApplicationContext(), request);
        try {
            wait.listen();
            SmsManager manager = SmsManager.getDefault();
            String token = hash
                    ? manager.createAppSpecificSmsTokenWithPackageInfo(prefixes, wait.answer)
                    : manager.createAppSpecificSmsToken(wait.answer);
            if (token == null || token.isEmpty()) {
                wait.stop();
                return ERROR + "the system made no token";
            }
            waiting = wait;
            if (hash) {
                // The system tells a request is over only when another SMS comes.
                MAIN.postDelayed(wait, HASH_WAIT_MILLIS);
            }
            return token;
        } catch (Throwable e) {
            wait.stop();
            return ERROR + e;
        }
    }

    /** Stops waiting for request {@code request}: its SMS goes to the inbox as any other. */
    public static synchronized void cancel(long request) {
        if (waiting != null && waiting.request == request) {
            waiting.stop();
        }
    }

    /** Ends {@code wait}; false when it was over already. */
    static synchronized boolean end(Wait wait) {
        if (waiting != wait) {
            return false;
        }
        wait.stop();
        return true;
    }

    /** One request: the broadcast the system sends for it, and its end if none comes. */
    private static final class Wait extends BroadcastReceiver implements Runnable {
        final Context app;
        final long request;
        final String action;
        PendingIntent answer;

        Wait(Context app, long request) {
            this.app = app;
            this.request = request;
            // Before Android 13 any application can send to a receiver registered here: a name
            // none can guess keeps a made-up SMS out.
            this.action = "dev.frus.smstoken."
                    + new BigInteger(128, new SecureRandom()).toString(16);
        }

        void listen() {
            IntentFilter filter = new IntentFilter(action);
            if (Build.VERSION.SDK_INT >= 33) {
                app.registerReceiver(this, filter, null, MAIN, Context.RECEIVER_NOT_EXPORTED);
            } else {
                app.registerReceiver(this, filter, null, MAIN);
            }
            // The system adds the message to the intent, so it has to be mutable; that it names
            // the package is what Android 14 asks of a mutable one.
            int flags = PendingIntent.FLAG_ONE_SHOT;
            if (Build.VERSION.SDK_INT >= 31) {
                flags |= PendingIntent.FLAG_MUTABLE;
            }
            answer = PendingIntent.getBroadcast(app, 0,
                    new Intent(action).setPackage(app.getPackageName()), flags);
        }

        /** Stops listening. With the answer cancelled, the system delivers the SMS as usual. */
        void stop() {
            MAIN.removeCallbacks(this);
            if (answer != null) {
                answer.cancel();
            }
            try {
                app.unregisterReceiver(this);
            } catch (IllegalArgumentException ignored) {
                // Never registered.
            }
            if (waiting == this) {
                waiting = null;
            }
        }

        @Override
        public void run() {
            if (end(this)) {
                nativeAnswer(request, TIMED_OUT, null);
            }
        }

        @Override
        public void onReceive(Context context, Intent intent) {
            if (!action.equals(intent.getAction()) || !end(this)) {
                return;
            }
            // Android 10 adds a status and the whole text; before, only the message's parts.
            if (intent.getIntExtra("android.telephony.extra.STATUS", 0) != 0) {
                nativeAnswer(request, TIMED_OUT, null);
                return;
            }
            String text = intent.getStringExtra("android.telephony.extra.SMS_MESSAGE");
            if (text == null) {
                text = parts(intent);
            }
            if (text == null) {
                nativeAnswer(request, FAILED, "the system's answer holds no message");
            } else {
                nativeAnswer(request, RECEIVED, text);
            }
        }

        private static String parts(Intent intent) {
            try {
                SmsMessage[] messages = Telephony.Sms.Intents.getMessagesFromIntent(intent);
                if (messages == null || messages.length == 0) {
                    return null;
                }
                StringBuilder text = new StringBuilder();
                for (SmsMessage message : messages) {
                    if (message != null && message.getMessageBody() != null) {
                        text.append(message.getMessageBody());
                    }
                }
                return text.toString();
            } catch (Throwable e) {
                return null;
            }
        }
    }

    /**
     * The hash an SMS must end with for {@link #create} with
     * {@code hash}, or the SMS Retriever API, to hand it to this application:
     * eleven characters made from the package's name and its signing certificate. Null when
     * the certificate cannot be read.
     */
    public static String appHash(Context context) {
        try {
            String name = context.getPackageName();
            PackageManager manager = context.getPackageManager();
            Signature[] signatures;
            if (Build.VERSION.SDK_INT >= 28) {
                PackageInfo info = manager.getPackageInfo(name,
                        PackageManager.GET_SIGNING_CERTIFICATES);
                signatures = info.signingInfo == null ? null
                        : info.signingInfo.getApkContentsSigners();
            } else {
                signatures = manager.getPackageInfo(name, PackageManager.GET_SIGNATURES)
                        .signatures;
            }
            if (signatures == null || signatures.length == 0) {
                return null;
            }
            String text = name + " " + signatures[0].toCharsString();
            MessageDigest sha = MessageDigest.getInstance("SHA-256");
            byte[] digest = Arrays.copyOf(sha.digest(text.getBytes(StandardCharsets.UTF_8)), 9);
            String hash = Base64.encodeToString(digest, Base64.NO_PADDING | Base64.NO_WRAP);
            return hash.substring(0, 11);
        } catch (Throwable e) {
            return null;
        }
    }
}
