package dev.frus.input;

import android.app.Activity;
import android.app.KeyguardManager;
import android.content.Context;
import android.content.pm.PackageManager;
import android.hardware.biometrics.BiometricManager;
import android.hardware.biometrics.BiometricPrompt;
import android.os.Build;
import android.os.CancellationSignal;

import java.util.concurrent.Executor;

/**
 * The system's own check that the person holding the device is its owner (milestone 900):
 * a fingerprint, a face, or the screen lock, through the platform's {@code BiometricPrompt}
 * (Android 9 and up; no support library).
 *
 * <p>A pipe, not a policy: the native side decides what to ask and maps each answer. The
 * prompt is shown on the UI thread; its answer is left in {@link #result()} for the native
 * side to read, as the other bridges do.
 */
public final class FrusBiometrics {
    private FrusBiometrics() {}

    // What availability() answers.
    public static final int AVAILABLE = 0;
    public static final int NO_HARDWARE = 1;
    public static final int NOT_ENROLLED = 2;
    public static final int UNAVAILABLE = 3;
    public static final int UNSUPPORTED = 4;

    // What result() answers.
    public static final int PENDING = -1;
    public static final int SUCCEEDED = 0;
    public static final int CANCELLED = 1;
    public static final int NOT_AVAILABLE = 2;
    public static final int NONE_ENROLLED = 3;
    public static final int LOCKED_OUT = 4;
    public static final int LOCKED_OUT_PERMANENTLY = 5;
    public static final int TIMEOUT = 6;
    public static final int FAILED = 7;

    private static volatile int result = SUCCEEDED;
    private static volatile String message = "";
    private static CancellationSignal signal;

    /**
     * Whether the check can be made now.
     *
     * @param allowCredential whether the screen lock may stand in for a biometric
     */
    public static int availability(Activity activity, boolean allowCredential) {
        if (Build.VERSION.SDK_INT < 28) {
            return UNSUPPORTED;
        }
        KeyguardManager keyguard =
                (KeyguardManager) activity.getSystemService(Context.KEYGUARD_SERVICE);
        boolean secure = keyguard != null && keyguard.isDeviceSecure();
        if (Build.VERSION.SDK_INT >= 30) {
            BiometricManager manager = activity.getSystemService(BiometricManager.class);
            if (manager == null) {
                return NO_HARDWARE;
            }
            int wanted = BiometricManager.Authenticators.BIOMETRIC_WEAK
                    | (allowCredential ? BiometricManager.Authenticators.DEVICE_CREDENTIAL : 0);
            return fromManager(manager.canAuthenticate(wanted));
        }
        int biometric;
        if (Build.VERSION.SDK_INT >= 29) {
            BiometricManager manager = activity.getSystemService(BiometricManager.class);
            biometric = manager == null ? NO_HARDWARE : fromManager(manager.canAuthenticate());
        } else {
            // Android 9 has no question to ask: the hardware is all it says. A finger never
            // enrolled is the prompt's own error then.
            biometric = kinds(activity).length > 0 ? AVAILABLE : NO_HARDWARE;
        }
        // The screen lock stands in from Android 10, where the prompt can offer it.
        if (biometric != AVAILABLE && allowCredential && secure && Build.VERSION.SDK_INT >= 29) {
            return AVAILABLE;
        }
        return biometric;
    }

    private static int fromManager(int answer) {
        switch (answer) {
            case BiometricManager.BIOMETRIC_SUCCESS:
                return AVAILABLE;
            case BiometricManager.BIOMETRIC_ERROR_NONE_ENROLLED:
                return NOT_ENROLLED;
            case BiometricManager.BIOMETRIC_ERROR_HW_UNAVAILABLE:
                return UNAVAILABLE;
            case BiometricManager.BIOMETRIC_ERROR_NO_HARDWARE:
                return NO_HARDWARE;
            default:
                // Android 11's "security update required" and "unsupported".
                return UNAVAILABLE;
        }
    }

    /** Whether the device has a screen lock: a PIN, a pattern or a password. */
    public static boolean deviceSecure(Activity activity) {
        KeyguardManager keyguard =
                (KeyguardManager) activity.getSystemService(Context.KEYGUARD_SERVICE);
        return keyguard != null && keyguard.isDeviceSecure();
    }

    /** The kinds of biometric sensor the device has: 0 fingerprint, 1 face, 2 iris. */
    public static int[] kinds(Activity activity) {
        PackageManager pm = activity.getPackageManager();
        int[] found = new int[3];
        int n = 0;
        if (pm.hasSystemFeature(PackageManager.FEATURE_FINGERPRINT)) {
            found[n++] = 0;
        }
        if (Build.VERSION.SDK_INT >= 29) {
            if (pm.hasSystemFeature(PackageManager.FEATURE_FACE)) {
                found[n++] = 1;
            }
            if (pm.hasSystemFeature(PackageManager.FEATURE_IRIS)) {
                found[n++] = 2;
            }
        }
        int[] out = new int[n];
        System.arraycopy(found, 0, out, 0, n);
        return out;
    }

    /** The last check's answer: {@link #PENDING} while the prompt is up. */
    public static int result() {
        return result;
    }

    /** The system's words for the last check's error, or empty. */
    public static String message() {
        return message;
    }

    /**
     * Shows the prompt.
     *
     * @param title the prompt's title
     * @param subtitle under the title, or null
     * @param description the reason, or null
     * @param cancel the button that calls it off, when the screen lock is not offered
     * @param allowCredential whether the screen lock may stand in (Android 10 and up)
     * @param confirmationRequired whether a face recognised must still be confirmed by a tap
     */
    public static void authenticate(final Activity activity, final String title,
            final String subtitle, final String description, final String cancel,
            final boolean allowCredential, final boolean confirmationRequired) {
        result = PENDING;
        message = "";
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    show(activity, title, subtitle, description, cancel, allowCredential,
                            confirmationRequired);
                } catch (RuntimeException e) {
                    finish(FAILED, String.valueOf(e.getMessage()));
                }
            }
        });
    }

    private static void show(Activity activity, String title, String subtitle,
            String description, String cancel, boolean allowCredential,
            boolean confirmationRequired) {
        if (Build.VERSION.SDK_INT < 28) {
            finish(NOT_AVAILABLE, "Android 9 or later is needed");
            return;
        }
        Executor executor = activity.getMainExecutor();
        BiometricPrompt.Builder builder = new BiometricPrompt.Builder(activity).setTitle(title);
        if (subtitle != null) {
            builder.setSubtitle(subtitle);
        }
        if (description != null) {
            builder.setDescription(description);
        }
        boolean credential = allowCredential && Build.VERSION.SDK_INT >= 29;
        if (Build.VERSION.SDK_INT >= 30) {
            builder.setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_WEAK
                    | (credential ? BiometricManager.Authenticators.DEVICE_CREDENTIAL : 0));
        } else if (credential) {
            builder.setDeviceCredentialAllowed(true);
        }
        if (Build.VERSION.SDK_INT >= 29) {
            builder.setConfirmationRequired(confirmationRequired);
        }
        if (!credential) {
            // A prompt without the screen lock must have a way out of its own.
            builder.setNegativeButton(cancel, executor, (dialog, which) ->
                    finish(CANCELLED, ""));
        }
        signal = new CancellationSignal();
        builder.build().authenticate(signal, executor,
                new BiometricPrompt.AuthenticationCallback() {
                    @Override
                    public void onAuthenticationSucceeded(
                            BiometricPrompt.AuthenticationResult answer) {
                        finish(SUCCEEDED, "");
                    }

                    @Override
                    public void onAuthenticationError(int code, CharSequence why) {
                        finish(fromError(code), why == null ? "" : why.toString());
                    }

                    // A finger or a face not recognised: the prompt says so and waits for
                    // another try, so it is not an answer.
                });
    }

    private static int fromError(int code) {
        switch (code) {
            case BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED:
            case BiometricPrompt.BIOMETRIC_ERROR_CANCELED:
                return CANCELLED;
            case BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT:
                return LOCKED_OUT;
            case BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT_PERMANENT:
                return LOCKED_OUT_PERMANENTLY;
            case BiometricPrompt.BIOMETRIC_ERROR_NO_BIOMETRICS:
            case BiometricPrompt.BIOMETRIC_ERROR_NO_DEVICE_CREDENTIAL:
                return NONE_ENROLLED;
            case BiometricPrompt.BIOMETRIC_ERROR_HW_NOT_PRESENT:
            case BiometricPrompt.BIOMETRIC_ERROR_HW_UNAVAILABLE:
                return NOT_AVAILABLE;
            case BiometricPrompt.BIOMETRIC_ERROR_TIMEOUT:
                return TIMEOUT;
            default:
                return FAILED;
        }
    }

    private static synchronized void finish(int code, String why) {
        if (result != PENDING) {
            return;
        }
        message = why;
        signal = null;
        result = code;
    }

    /** Calls off the prompt that is up, if one is. */
    public static void cancel(final Activity activity) {
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                CancellationSignal up = signal;
                if (up != null) {
                    up.cancel();
                }
            }
        });
    }
}
