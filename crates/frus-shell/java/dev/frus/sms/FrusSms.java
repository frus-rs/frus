// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.sms;

import android.app.Activity;
import android.app.Application;
import android.app.Fragment;
import android.app.FragmentManager;
import android.content.BroadcastReceiver;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Base64;

import com.google.android.gms.auth.api.phone.SmsRetriever;
import com.google.android.gms.auth.api.phone.SmsRetrieverClient;
import com.google.android.gms.common.GoogleApiAvailabilityLight;
import com.google.android.gms.common.api.CommonStatusCodes;
import com.google.android.gms.common.api.Status;
import com.google.android.gms.tasks.OnFailureListener;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.Arrays;

/**
 * frus's side of Google Play services' SMS APIs (milestone 1022): the SMS User Consent API,
 * which asks the person to hand over the next SMS that holds a code, and the SMS Retriever
 * API, which hands over, with no prompt, an SMS that ends with the application's hash.
 *
 * One request at a time: both APIs answer through the same broadcast. A request is started
 * on the main thread and answered once through {@link #nativeAnswer}, from the main thread.
 *
 * The libraries themselves are not in this dex: frus's command line puts them in the
 * package's own code when the application's library uses them, and this class finds them
 * through its parent class loader.
 */
public final class FrusSms {
    /** The message arrived; {@code text} is the whole SMS. */
    static final int RECEIVED = 0;
    /** The person refused to share the message. */
    static final int DECLINED = 1;
    /** No message came in the five minutes the APIs wait. */
    static final int TIMED_OUT = 2;
    /** Google Play services is missing, disabled or too old; {@code text} says which. */
    static final int UNAVAILABLE = 3;
    /** Anything else; {@code text} says what. */
    static final int FAILED = 4;

    /** The answer to request {@code request}. */
    static native void nativeAnswer(long request, int code, String text);

    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    /** The request being waited for, 0 for none. */
    private static long waiting;
    private static boolean consent;
    private static BroadcastReceiver receiver;

    private FrusSms() {}

    /**
     * Whether Google Play services can take a request: present, enabled and recent enough for
     * the libraries in the package. 0 when it can, the services' own result code otherwise.
     */
    public static int availability(Context context) {
        try {
            return GoogleApiAvailabilityLight.getInstance()
                    .isGooglePlayServicesAvailable(context.getApplicationContext());
        } catch (Throwable e) {
            return -1;
        }
    }

    /**
     * Waits for the next SMS that holds a code, then asks the person to share it. With a
     * {@code sender}, only that number's messages; with none, any number not in the contacts.
     */
    public static void consent(final Activity activity, final long request, final String sender) {
        MAIN.post(new Runnable() {
            @Override
            public void run() {
                start(activity, request, true, sender);
            }
        });
    }

    /** Waits for the next SMS that ends with the application's hash, and hands it over. */
    public static void retrieve(final Activity activity, final long request) {
        MAIN.post(new Runnable() {
            @Override
            public void run() {
                start(activity, request, false, null);
            }
        });
    }

    /** Stops waiting for request {@code request}: a message that comes later is dropped. */
    public static void cancel(final long request) {
        MAIN.post(new Runnable() {
            @Override
            public void run() {
                if (waiting == request) {
                    finish(null);
                }
            }
        });
    }

    private static void start(Activity activity, final long request, boolean asConsent,
            String sender) {
        if (waiting != 0) {
            // A newer request replaces the one waiting: the services keep only the last.
            long old = waiting;
            finish(null);
            nativeAnswer(old, FAILED, "replaced by a newer request");
        }
        int available = availability(activity);
        if (available != 0) {
            nativeAnswer(request, UNAVAILABLE, "Google Play services unavailable (" + available
                    + ")");
            return;
        }
        final Context app = activity.getApplicationContext();
        waiting = request;
        consent = asConsent;
        receiver = new Receiver(activity);
        IntentFilter filter = new IntentFilter(SmsRetriever.SMS_RETRIEVED_ACTION);
        try {
            if (Build.VERSION.SDK_INT >= 26) {
                // Exported, as the services send it, but only to a sender holding their
                // permission. RECEIVER_EXPORTED is 2 (API 33; ignored before).
                app.registerReceiver(receiver, filter, SmsRetriever.SEND_PERMISSION, MAIN, 2);
            } else {
                app.registerReceiver(receiver, filter, SmsRetriever.SEND_PERMISSION, MAIN);
            }
            SmsRetrieverClient client = SmsRetriever.getClient(app);
            OnFailureListener failed = new OnFailureListener() {
                @Override
                public void onFailure(Exception e) {
                    if (waiting == request) {
                        finish(app);
                        nativeAnswer(request, FAILED, String.valueOf(e));
                    }
                }
            };
            if (asConsent) {
                client.startSmsUserConsent(sender).addOnFailureListener(failed);
            } else {
                client.startSmsRetriever().addOnFailureListener(failed);
            }
        } catch (Throwable e) {
            finish(app);
            nativeAnswer(request, FAILED, String.valueOf(e));
        }
    }

    /** Forgets the request waiting, and stops listening. */
    private static void finish(Context app) {
        if (receiver != null) {
            try {
                Context context = app != null ? app : ((Receiver) receiver).activity
                        .getApplicationContext();
                context.unregisterReceiver(receiver);
            } catch (Throwable ignored) {
                // Already gone.
            }
        }
        receiver = null;
        waiting = 0;
    }

    /** The services' broadcast: a message, a consent to ask for, or the end of the wait. */
    private static final class Receiver extends BroadcastReceiver {
        final Activity activity;

        Receiver(Activity activity) {
            this.activity = activity;
        }

        @Override
        public void onReceive(Context context, Intent intent) {
            if (!SmsRetriever.SMS_RETRIEVED_ACTION.equals(intent.getAction()) || waiting == 0) {
                return;
            }
            long request = waiting;
            boolean asConsent = consent;
            Bundle extras = intent.getExtras();
            Object status = extras == null ? null : extras.get(SmsRetriever.EXTRA_STATUS);
            int code = status instanceof Status ? ((Status) status).getStatusCode()
                    : CommonStatusCodes.ERROR;
            finish(context.getApplicationContext());
            if (code == CommonStatusCodes.TIMEOUT) {
                nativeAnswer(request, TIMED_OUT, null);
            } else if (code != CommonStatusCodes.SUCCESS) {
                nativeAnswer(request, FAILED, "status " + code);
            } else if (asConsent) {
                Object prompt = extras.get(SmsRetriever.EXTRA_CONSENT_INTENT);
                if (prompt instanceof Intent && trusted(activity, (Intent) prompt)) {
                    ConsentFragment.start(activity, (Intent) prompt, request);
                } else {
                    nativeAnswer(request, FAILED, "the consent prompt is not Google's");
                }
            } else {
                nativeAnswer(request, RECEIVED, extras.getString(SmsRetriever.EXTRA_SMS_MESSAGE));
            }
        }
    }

    /**
     * Whether the consent prompt opens Google Play services' own screen, and grants nothing:
     * an intent from a broadcast is started only when it is the one expected.
     */
    static boolean trusted(Context context, Intent prompt) {
        ComponentName target = prompt.resolveActivity(context.getPackageManager());
        int grants = Intent.FLAG_GRANT_READ_URI_PERMISSION
                | Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION
                | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION;
        return target != null
                && GoogleApiAvailabilityLight.GOOGLE_PLAY_SERVICES_PACKAGE
                        .equals(target.getPackageName())
                && (prompt.getFlags() & grants) == 0;
    }

    /**
     * The hash an SMS must end with for the SMS Retriever API to hand it to this application:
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

    /**
     * Where the consent prompt's answer comes back. A NativeActivity cannot override
     * {@code onActivityResult}, but a fragment it holds can: one with no view is added for the
     * prompt, and taken away again once it is answered.
     */
    public static final class ConsentFragment extends Fragment {
        private static final String FRAGMENT = "dev.frus.sms";
        private static final int REQUEST = 0x7f2b;
        private static boolean guarded;
        private long request;

        /** Required of a fragment; never used to bring one back (see {@link #guard}). */
        public ConsentFragment() {}

        static void start(Activity activity, Intent prompt, long request) {
            try {
                guard(activity);
                FragmentManager manager = activity.getFragmentManager();
                Fragment old = manager.findFragmentByTag(FRAGMENT);
                ConsentFragment fragment = new ConsentFragment();
                fragment.request = request;
                android.app.FragmentTransaction transaction = manager.beginTransaction();
                if (old != null) {
                    transaction.remove(old);
                }
                transaction.add(fragment, FRAGMENT);
                transaction.commitNow();
                fragment.startActivityForResult(prompt, REQUEST);
            } catch (Throwable e) {
                nativeAnswer(request, FAILED, String.valueOf(e));
            }
        }

        @Override
        public void onActivityResult(int requestCode, int resultCode, Intent data) {
            if (requestCode != REQUEST) {
                return;
            }
            String message = data == null ? null
                    : data.getStringExtra(SmsRetriever.EXTRA_SMS_MESSAGE);
            if (resultCode == Activity.RESULT_OK && message != null) {
                nativeAnswer(request, RECEIVED, message);
            } else {
                nativeAnswer(request, DECLINED, null);
            }
            Activity activity = getActivity();
            if (activity != null && !activity.isFinishing()) {
                getFragmentManager().beginTransaction().remove(this).commitAllowingStateLoss();
            }
        }

        /**
         * This class lives in a dex the application's own class loader cannot see, so a
         * fragment the activity saved would fail to come back and take the activity down: the
         * saved fragments are taken out of the activity's state as it is saved.
         */
        private static void guard(Activity activity) {
            if (guarded) {
                return;
            }
            guarded = true;
            activity.getApplication().registerActivityLifecycleCallbacks(
                    new Application.ActivityLifecycleCallbacks() {
                        @Override
                        public void onActivitySaveInstanceState(Activity a, Bundle state) {
                            state.remove("android:fragments");
                        }

                        @Override
                        public void onActivityCreated(Activity a, Bundle state) {}

                        @Override
                        public void onActivityStarted(Activity a) {}

                        @Override
                        public void onActivityResumed(Activity a) {}

                        @Override
                        public void onActivityPaused(Activity a) {}

                        @Override
                        public void onActivityStopped(Activity a) {}

                        @Override
                        public void onActivityDestroyed(Activity a) {}
                    });
        }
    }
}
