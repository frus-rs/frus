// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.input;

import android.app.Activity;
import android.app.Application;
import android.app.Fragment;
import android.app.FragmentManager;
import android.content.ContentResolver;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.ContactsContract;
import android.util.Log;

import java.util.ArrayList;

/**
 * Picking a contact (milestone 935): the contacts application's own picker, through
 * {@code ACTION_PICK}. The entry the user picks comes with a grant to read it, so no permission
 * is needed; a whole contact's numbers and addresses are read only when the application holds
 * {@code READ_CONTACTS}.
 *
 * <p>The answer goes to {@link #nativePicked} as tagged values: {@code n:} the name, {@code p:}
 * a number, {@code e:} an email address, {@code a:} a postal address.
 */
public final class FrusContacts {
    private static final String TAG = "frus-contacts";

    /** What the picker lists, as {@code contacts::Mode} numbers them. */
    static final int CONTACT = 0;
    static final int PHONE = 1;
    static final int EMAIL = 2;

    /** What {@link #nativePicked} reports. */
    static final int CANCELLED = 0;
    static final int PICKED = 1;
    static final int FAILED = 2;

    private FrusContacts() {}

    private static native void nativePicked(int code, String[] values);

    /**
     * Opens the picker for {@code mode}. With no contacts application to take the intent, the
     * answer is a failure. (The intent is not resolved first: since Android 11 an application
     * sees only the packages its manifest queries, and frus declares none.)
     */
    public static boolean pick(final Activity activity, final int mode) {
        final Intent intent = new Intent(Intent.ACTION_PICK, listOf(mode));
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    PickFragment.start(activity, intent, mode);
                } catch (RuntimeException e) {
                    Log.w(TAG, "pick: " + e);
                    nativePicked(FAILED, new String[] {String.valueOf(e)});
                }
            }
        });
        return true;
    }

    private static Uri listOf(int mode) {
        switch (mode) {
            case PHONE:
                return ContactsContract.CommonDataKinds.Phone.CONTENT_URI;
            case EMAIL:
                return ContactsContract.CommonDataKinds.Email.CONTENT_URI;
            default:
                return ContactsContract.Contacts.CONTENT_URI;
        }
    }

    /** Reads the entry the picker answered, off the main thread, and hands it over. */
    static void answer(final Activity activity, final int mode, final Uri picked) {
        new Thread(new Runnable() {
            @Override
            public void run() {
                try {
                    ArrayList<String> values = new ArrayList<>();
                    read(activity, mode, picked, values);
                    nativePicked(PICKED, values.toArray(new String[0]));
                } catch (RuntimeException e) {
                    Log.w(TAG, "read: " + e);
                    nativePicked(FAILED, new String[] {String.valueOf(e)});
                }
            }
        }, "frus-contacts").start();
    }

    private static void read(Activity activity, int mode, Uri picked, ArrayList<String> values) {
        ContentResolver resolver = activity.getContentResolver();
        switch (mode) {
            case PHONE:
                row(resolver, picked, values, "n:", ContactsContract.Contacts.DISPLAY_NAME,
                        "p:", ContactsContract.CommonDataKinds.Phone.NUMBER);
                return;
            case EMAIL:
                row(resolver, picked, values, "n:", ContactsContract.Contacts.DISPLAY_NAME,
                        "e:", ContactsContract.CommonDataKinds.Email.ADDRESS);
                return;
            default:
                String id = contact(resolver, picked, values);
                if (id != null && mayRead(activity)) {
                    details(resolver, id, values);
                }
        }
    }

    /** One data row: its name and its value. */
    private static void row(ContentResolver resolver, Uri uri, ArrayList<String> values,
            String nameTag, String nameColumn, String valueTag, String valueColumn) {
        Cursor cursor = resolver.query(uri, new String[] {nameColumn, valueColumn}, null, null,
                null);
        if (cursor == null) {
            return;
        }
        try {
            if (cursor.moveToFirst()) {
                add(values, nameTag, cursor.getString(0));
                add(values, valueTag, cursor.getString(1));
            }
        } finally {
            cursor.close();
        }
    }

    /** The picked contact's name; answers its id. */
    private static String contact(ContentResolver resolver, Uri uri, ArrayList<String> values) {
        Cursor cursor = resolver.query(uri, new String[] {ContactsContract.Contacts._ID,
                ContactsContract.Contacts.DISPLAY_NAME}, null, null, null);
        if (cursor == null) {
            return null;
        }
        try {
            if (!cursor.moveToFirst()) {
                return null;
            }
            add(values, "n:", cursor.getString(1));
            return cursor.getString(0);
        } finally {
            cursor.close();
        }
    }

    private static boolean mayRead(Activity activity) {
        return Build.VERSION.SDK_INT < 23 || activity.checkSelfPermission(
                "android.permission.READ_CONTACTS") == PackageManager.PERMISSION_GRANTED;
    }

    /** A contact's numbers, email and postal addresses; needs {@code READ_CONTACTS}. */
    private static void details(ContentResolver resolver, String id, ArrayList<String> values) {
        Cursor cursor;
        try {
            cursor = resolver.query(ContactsContract.Data.CONTENT_URI,
                    new String[] {ContactsContract.Data.MIMETYPE, ContactsContract.Data.DATA1},
                    ContactsContract.Data.CONTACT_ID + "=?", new String[] {id}, null);
        } catch (SecurityException e) {
            Log.w(TAG, "details: " + e);
            return;
        }
        if (cursor == null) {
            return;
        }
        try {
            while (cursor.moveToNext()) {
                String kind = cursor.getString(0);
                String tag;
                if (ContactsContract.CommonDataKinds.Phone.CONTENT_ITEM_TYPE.equals(kind)) {
                    tag = "p:";
                } else if (ContactsContract.CommonDataKinds.Email.CONTENT_ITEM_TYPE.equals(kind)) {
                    tag = "e:";
                } else if (ContactsContract.CommonDataKinds.StructuredPostal.CONTENT_ITEM_TYPE
                        .equals(kind)) {
                    tag = "a:";
                } else {
                    continue;
                }
                add(values, tag, cursor.getString(1));
            }
        } finally {
            cursor.close();
        }
    }

    private static void add(ArrayList<String> values, String tag, String value) {
        if (value != null && !value.trim().isEmpty()) {
            values.add(tag + value);
        }
    }

    /**
     * Where the picker's answer comes back. A NativeActivity cannot override
     * {@code onActivityResult}, but a fragment it holds can: one with no view is added for the
     * pick, and taken away again once it is answered.
     */
    public static final class PickFragment extends Fragment {
        private static final String FRAGMENT = "dev.frus.contacts";
        private static final int REQUEST = 0x7f2a;
        private static boolean guarded;
        private int mode;

        /** Required of a fragment; never used to bring one back (see {@link #guard}). */
        public PickFragment() {}

        static void start(Activity activity, Intent intent, int mode) {
            guard(activity);
            FragmentManager manager = activity.getFragmentManager();
            Fragment old = manager.findFragmentByTag(FRAGMENT);
            PickFragment fragment = new PickFragment();
            fragment.mode = mode;
            android.app.FragmentTransaction transaction = manager.beginTransaction();
            if (old != null) {
                transaction.remove(old);
            }
            transaction.add(fragment, FRAGMENT);
            if (Build.VERSION.SDK_INT >= 24) {
                transaction.commitNow();
            } else {
                transaction.commit();
                manager.executePendingTransactions();
            }
            fragment.startActivityForResult(intent, REQUEST);
        }

        @Override
        public void onActivityResult(int requestCode, int resultCode, Intent data) {
            if (requestCode != REQUEST) {
                return;
            }
            Activity activity = getActivity();
            Uri picked = data == null ? null : data.getData();
            if (resultCode == Activity.RESULT_OK && picked != null && activity != null) {
                answer(activity, mode, picked);
            } else {
                nativePicked(CANCELLED, null);
            }
            if (activity != null && !activity.isFinishing()) {
                getFragmentManager().beginTransaction().remove(this).commitAllowingStateLoss();
            }
        }

        /**
         * This class lives in a dex the application's own class loader cannot see, so a fragment
         * the activity saved would fail to come back and take the activity down: the saved
         * fragments are taken out of the activity's state as it is saved. An answer that
         * arrives after the activity was made again is dropped.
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
