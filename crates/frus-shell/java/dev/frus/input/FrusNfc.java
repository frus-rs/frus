// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.input;

import android.app.Activity;
import android.app.Application;
import android.content.Intent;
import android.nfc.FormatException;
import android.nfc.NdefMessage;
import android.nfc.NfcAdapter;
import android.nfc.Tag;
import android.nfc.TagLostException;
import android.nfc.tech.Ndef;
import android.nfc.tech.NdefFormatable;
import android.os.Bundle;
import android.provider.Settings;
import android.util.Log;

import java.io.IOException;

/**
 * NFC tags (milestone 934): the adapter's reader mode while frus listens, each tag handed to
 * {@link #nativeTag} from the system's thread, and a pending message written to the next tag.
 *
 * <p>Reader mode lasts while the activity is in front: Android turns it off when the activity
 * pauses, so it is turned back on when the activity resumes, for as long as frus listens.
 */
public final class FrusNfc implements NfcAdapter.ReaderCallback,
        Application.ActivityLifecycleCallbacks {
    private static final String TAG = "frus-nfc";

    /** Every kind of tag, with the system's NDEF check (so the message comes read). */
    private static final int FLAGS = NfcAdapter.FLAG_READER_NFC_A | NfcAdapter.FLAG_READER_NFC_B
            | NfcAdapter.FLAG_READER_NFC_F | NfcAdapter.FLAG_READER_NFC_V
            | NfcAdapter.FLAG_READER_NFC_BARCODE;

    /** What {@link #nativeWritten} reports. */
    static final int WRITTEN = 0;
    static final int NOT_NDEF = 1;
    static final int READ_ONLY = 2;
    static final int TOO_LARGE = 3;
    static final int LOST = 4;
    static final int FAILED = 5;

    private static FrusNfc instance;

    private final Activity activity;
    private final NfcAdapter adapter;
    private boolean listening;
    private byte[] pending;

    private FrusNfc(Activity activity, NfcAdapter adapter) {
        this.activity = activity;
        this.adapter = adapter;
        activity.getApplication().registerActivityLifecycleCallbacks(this);
    }

    /**
     * A tag, from the system's thread: its id, its technologies, its NDEF message as stored
     * (null when it has none), whether it is NDEF (-1 no, 0 locked, 1 writable) and its NDEF
     * capacity.
     */
    static native void nativeTag(byte[] id, String[] technologies, byte[] message, int ndef,
            int capacity);

    /** The pending write's outcome, one of the codes above, with the tag's capacity. */
    static native void nativeWritten(int code, int capacity, String why);

    private static synchronized FrusNfc of(Activity activity) {
        if (instance == null) {
            NfcAdapter adapter = NfcAdapter.getDefaultAdapter(activity);
            if (adapter == null) {
                return null;
            }
            instance = new FrusNfc(activity, adapter);
        }
        return instance;
    }

    /** -1: no NFC; 0: switched off; 1: on. */
    public static int state(Activity activity) {
        NfcAdapter adapter = NfcAdapter.getDefaultAdapter(activity);
        if (adapter == null) {
            return -1;
        }
        return adapter.isEnabled() ? 1 : 0;
    }

    /** Opens the system's NFC switch. */
    public static boolean openSettings(Activity activity) {
        try {
            Intent intent = new Intent(Settings.ACTION_NFC_SETTINGS);
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            activity.startActivity(intent);
            return true;
        } catch (RuntimeException e) {
            Log.w(TAG, "no NFC settings to open: " + e);
            return false;
        }
    }

    /** Starts or stops listening for tags. */
    public static void listen(Activity activity, boolean on) {
        FrusNfc nfc = of(activity);
        if (nfc == null) {
            return;
        }
        synchronized (nfc) {
            nfc.listening = on;
        }
        nfc.apply();
    }

    /** The message to write to the next tag, or null to write nothing. */
    public static void setPending(Activity activity, byte[] message) {
        FrusNfc nfc = of(activity);
        if (nfc == null) {
            return;
        }
        synchronized (nfc) {
            nfc.pending = message;
        }
    }

    /** Turns reader mode on or off as frus wants it, on the interface's thread. */
    private void apply() {
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                boolean on;
                synchronized (FrusNfc.this) {
                    on = listening;
                }
                try {
                    if (on) {
                        Bundle extras = new Bundle();
                        adapter.enableReaderMode(activity, FrusNfc.this, FLAGS, extras);
                    } else {
                        adapter.disableReaderMode(activity);
                    }
                } catch (RuntimeException e) {
                    // The activity is not in front: resuming turns it on.
                    Log.w(TAG, "reader mode not changed now: " + e);
                }
            }
        });
    }

    @Override
    public void onTagDiscovered(Tag tag) {
        byte[] message;
        synchronized (this) {
            message = pending;
            pending = null;
        }
        Ndef ndef = Ndef.get(tag);
        byte[] stored = null;
        int state = -1;
        int capacity = 0;
        if (ndef != null) {
            NdefMessage cached = ndef.getCachedNdefMessage();
            stored = cached == null ? null : cached.toByteArray();
            state = ndef.isWritable() ? 1 : 0;
            capacity = ndef.getMaxSize();
        }
        if (message != null) {
            int code = write(tag, ndef, message, capacity);
            if (code == WRITTEN) {
                stored = message;
                if (ndef == null) {
                    // A blank tag just formatted: it is NDEF now.
                    state = 1;
                    capacity = message.length;
                }
            }
        }
        try {
            nativeTag(tag.getId(), tag.getTechList(), stored, state, capacity);
        } catch (UnsatisfiedLinkError e) {
            Log.w(TAG, "frus is not listening: " + e);
        }
    }

    /** Writes {@code bytes} to the tag, formatting a blank one; reports and answers the code. */
    private static int write(Tag tag, Ndef ndef, byte[] bytes, int capacity) {
        int code;
        String why = null;
        try {
            NdefMessage message = new NdefMessage(bytes);
            if (ndef != null) {
                if (!ndef.isWritable()) {
                    code = READ_ONLY;
                } else if (bytes.length > capacity) {
                    code = TOO_LARGE;
                } else {
                    ndef.connect();
                    try {
                        ndef.writeNdefMessage(message);
                    } finally {
                        ndef.close();
                    }
                    code = WRITTEN;
                }
            } else {
                NdefFormatable formatable = NdefFormatable.get(tag);
                if (formatable == null) {
                    code = NOT_NDEF;
                } else {
                    formatable.connect();
                    try {
                        formatable.format(message);
                    } finally {
                        formatable.close();
                    }
                    code = WRITTEN;
                }
            }
        } catch (TagLostException e) {
            code = LOST;
        } catch (IOException e) {
            code = LOST;
            why = e.toString();
        } catch (FormatException e) {
            code = FAILED;
            why = e.toString();
        } catch (RuntimeException e) {
            code = FAILED;
            why = e.toString();
        }
        try {
            nativeWritten(code, capacity, why);
        } catch (UnsatisfiedLinkError e) {
            Log.w(TAG, "frus is not listening: " + e);
        }
        return code;
    }

    @Override
    public void onActivityResumed(Activity resumed) {
        if (resumed == activity) {
            boolean on;
            synchronized (this) {
                on = listening;
            }
            if (on) {
                apply();
            }
        }
    }

    @Override
    public void onActivityCreated(Activity created, Bundle state) {}

    @Override
    public void onActivityStarted(Activity started) {}

    @Override
    public void onActivityPaused(Activity paused) {}

    @Override
    public void onActivityStopped(Activity stopped) {}

    @Override
    public void onActivitySaveInstanceState(Activity saved, Bundle state) {}

    @Override
    public void onActivityDestroyed(Activity destroyed) {}
}
