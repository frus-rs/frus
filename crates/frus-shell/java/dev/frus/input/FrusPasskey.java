// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.input;

import android.app.Activity;
import android.content.Context;
import android.credentials.CreateCredentialException;
import android.credentials.CreateCredentialRequest;
import android.credentials.CreateCredentialResponse;
import android.credentials.CredentialManager;
import android.credentials.CredentialOption;
import android.credentials.GetCredentialException;
import android.credentials.GetCredentialRequest;
import android.credentials.GetCredentialResponse;
import android.os.Build;
import android.os.Bundle;
import android.os.CancellationSignal;
import android.os.OutcomeReceiver;
import android.util.Log;

import org.json.JSONObject;

/**
 * Passkeys (milestone 938): the system's {@link CredentialManager} (Android 14 and later),
 * which asks the person's password manager to create a passkey or sign in with one.
 *
 * <p>The requests carry the bundles the androidx credentials library makes for the same
 * calls, so that every password manager reads them as it reads that library's. The outcome
 * goes to {@link #nativePasskey} once the sheet closes.
 */
public final class FrusPasskey {
    private static final String TAG = "frus-passkey";

    /** What {@link #nativePasskey} reports. */
    static final int DONE = 0;
    static final int CANCELLED = 1;
    static final int ALREADY_REGISTERED = 2;
    static final int NO_CREDENTIAL = 3;
    static final int UNSUPPORTED = 4;
    static final int FAILED = 5;

    static final String TYPE = "androidx.credentials.TYPE_PUBLIC_KEY_CREDENTIAL";
    static final String KEY_SUBTYPE = "androidx.credentials.BUNDLE_KEY_SUBTYPE";
    static final String KEY_REQUEST_JSON = "androidx.credentials.BUNDLE_KEY_REQUEST_JSON";
    static final String SUBTYPE_CREATE =
            "androidx.credentials.BUNDLE_VALUE_SUBTYPE_CREATE_PUBLIC_KEY_CREDENTIAL_REQUEST";
    static final String SUBTYPE_GET =
            "androidx.credentials.BUNDLE_VALUE_SUBTYPE_GET_PUBLIC_KEY_CREDENTIAL_OPTION";
    static final String KEY_AUTO_SELECT = "androidx.credentials.BUNDLE_KEY_IS_AUTO_SELECT_ALLOWED";
    static final String KEY_PREFER_IMMEDIATE =
            "androidx.credentials.BUNDLE_KEY_PREFER_IMMEDIATELY_AVAILABLE_CREDENTIALS";
    static final String KEY_DISPLAY_INFO = "androidx.credentials.BUNDLE_KEY_REQUEST_DISPLAY_INFO";
    static final String KEY_USER_ID = "androidx.credentials.BUNDLE_KEY_USER_ID";
    static final String KEY_USER_DISPLAY_NAME = "androidx.credentials.BUNDLE_KEY_USER_DISPLAY_NAME";
    static final String KEY_REGISTRATION_JSON =
            "androidx.credentials.BUNDLE_KEY_REGISTRATION_RESPONSE_JSON";
    static final String KEY_AUTHENTICATION_JSON =
            "androidx.credentials.BUNDLE_KEY_AUTHENTICATION_RESPONSE_JSON";

    private FrusPasskey() {}

    private static native void nativePasskey(int code, String text);

    /** Whether this Android has the system's credential manager. */
    public static boolean supported(Activity activity) {
        return Build.VERSION.SDK_INT >= 34 && Api34.manager(activity) != null;
    }

    /** Opens the sheet that creates a passkey from {@code json}, creation options. */
    public static boolean create(final Activity activity, final String json) {
        if (Build.VERSION.SDK_INT < 34) {
            return false;
        }
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    Api34.create(activity, json);
                } catch (Throwable e) {
                    Log.w(TAG, "create", e);
                    nativePasskey(FAILED, String.valueOf(e));
                }
            }
        });
        return true;
    }

    /** Opens the sheet that signs in with a passkey from {@code json}, request options. */
    public static boolean get(final Activity activity, final String json) {
        if (Build.VERSION.SDK_INT < 34) {
            return false;
        }
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    Api34.get(activity, json);
                } catch (Throwable e) {
                    Log.w(TAG, "get", e);
                    nativePasskey(FAILED, String.valueOf(e));
                }
            }
        });
        return true;
    }

    /** What an exception's type means here; the DOM exceptions end with their own name. */
    static int code(String type) {
        if (type == null) {
            return FAILED;
        }
        if (type.endsWith("TYPE_USER_CANCELED")
                || type.endsWith("TYPE_NOT_ALLOWED_ERROR")
                || type.endsWith("TYPE_ABORT_ERROR")
                || type.endsWith("TYPE_INTERRUPTED")) {
            return CANCELLED;
        }
        if (type.endsWith("TYPE_INVALID_STATE_ERROR")) {
            return ALREADY_REGISTERED;
        }
        if (type.endsWith("TYPE_NO_CREDENTIAL")) {
            return NO_CREDENTIAL;
        }
        if (type.endsWith("TYPE_NO_CREATE_OPTIONS")
                || type.endsWith("UNSUPPORTED_EXCEPTION")
                || type.endsWith("TYPE_NOT_SUPPORTED_ERROR")) {
            return UNSUPPORTED;
        }
        return FAILED;
    }

    /** The calls only Android 14 has, kept apart so that older ones never load them. */
    static final class Api34 {
        private Api34() {}

        static CredentialManager manager(Activity activity) {
            return (CredentialManager) activity.getSystemService(Context.CREDENTIAL_SERVICE);
        }

        static Bundle request(String subtype, String json) {
            Bundle bundle = new Bundle();
            bundle.putString(KEY_SUBTYPE, subtype);
            bundle.putString(KEY_REQUEST_JSON, json);
            bundle.putBoolean(KEY_AUTO_SELECT, false);
            bundle.putBoolean(KEY_PREFER_IMMEDIATE, false);
            return bundle;
        }

        static void create(Activity activity, String json) throws Exception {
            CredentialManager manager = manager(activity);
            if (manager == null) {
                nativePasskey(UNSUPPORTED, "no credential manager");
                return;
            }
            // The account the sheet names: the user's name, and their display name if any.
            JSONObject user = new JSONObject(json).getJSONObject("user");
            Bundle display = new Bundle();
            display.putCharSequence(KEY_USER_ID, user.getString("name"));
            String displayName = user.optString("displayName", "");
            if (!displayName.isEmpty()) {
                display.putCharSequence(KEY_USER_DISPLAY_NAME, displayName);
            }
            Bundle data = request(SUBTYPE_CREATE, json);
            data.putBundle(KEY_DISPLAY_INFO, display);
            CreateCredentialRequest request =
                    new CreateCredentialRequest.Builder(TYPE, data, request(SUBTYPE_CREATE, json))
                            .setIsSystemProviderRequired(false)
                            .setAlwaysSendAppInfoToProvider(true)
                            .build();
            manager.createCredential(activity, request, new CancellationSignal(),
                    activity.getMainExecutor(),
                    new OutcomeReceiver<CreateCredentialResponse, CreateCredentialException>() {
                        @Override
                        public void onResult(CreateCredentialResponse response) {
                            String answer = response.getData().getString(KEY_REGISTRATION_JSON);
                            if (answer == null) {
                                nativePasskey(FAILED, "the answer carries no registration");
                            } else {
                                nativePasskey(DONE, answer);
                            }
                        }

                        @Override
                        public void onError(CreateCredentialException error) {
                            Log.i(TAG, "create: " + error.getType() + " " + error.getMessage());
                            nativePasskey(code(error.getType()),
                                    error.getType() + ": " + error.getMessage());
                        }
                    });
        }

        static void get(Activity activity, String json) {
            CredentialManager manager = manager(activity);
            if (manager == null) {
                nativePasskey(UNSUPPORTED, "no credential manager");
                return;
            }
            CredentialOption option =
                    new CredentialOption.Builder(TYPE, request(SUBTYPE_GET, json),
                            request(SUBTYPE_GET, json))
                            .setIsSystemProviderRequired(false)
                            .build();
            GetCredentialRequest request =
                    new GetCredentialRequest.Builder(new Bundle()).addCredentialOption(option).build();
            manager.getCredential(activity, request, new CancellationSignal(),
                    activity.getMainExecutor(),
                    new OutcomeReceiver<GetCredentialResponse, GetCredentialException>() {
                        @Override
                        public void onResult(GetCredentialResponse response) {
                            String answer = response.getCredential().getData()
                                    .getString(KEY_AUTHENTICATION_JSON);
                            if (answer == null) {
                                nativePasskey(FAILED, "the answer carries no passkey");
                            } else {
                                nativePasskey(DONE, answer);
                            }
                        }

                        @Override
                        public void onError(GetCredentialException error) {
                            Log.i(TAG, "get: " + error.getType() + " " + error.getMessage());
                            nativePasskey(code(error.getType()),
                                    error.getType() + ": " + error.getMessage());
                        }
                    });
        }
    }
}
