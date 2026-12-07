// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.picker;

import android.app.Activity;
import android.app.Application;
import android.app.Fragment;
import android.app.FragmentManager;
import android.content.ClipData;
import android.content.ContentResolver;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import android.webkit.MimeTypeMap;

import java.io.ByteArrayOutputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;

/**
 * The system's file and photo pickers for frus (milestone 907). A NativeActivity cannot
 * override {@code onActivityResult}, so a fragment with no view asks and takes the answer, then
 * goes; the picked files come back to Rust through {@link #nativePicked}.
 */
public final class FrusPicker {
    private FrusPicker() {}

    static final int ANY = 0;
    static final int IMAGES = 1;
    static final int VIDEOS = 2;
    static final int MEDIA = 3;

    /** Every array null when the person cancelled. */
    static native void nativePicked(long id, String[] uris, String[] names, long[] sizes,
            String[] types);

    /** Shows the picker, on the activity's thread. */
    public static void pick(final Activity activity, final long id, final int kind,
            final String[] extensions, final boolean multiple) {
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                try {
                    ResultFragment.start(activity, id, intent(kind, extensions, multiple));
                } catch (RuntimeException e) {
                    android.util.Log.w("frus", "picker: " + e);
                    nativePicked(id, null, null, null, null);
                }
            }
        });
    }

    private static Intent intent(int kind, String[] extensions, boolean multiple) {
        // The photo picker from Android 13: no permission, and the person sees only their
        // pictures and videos.
        if (kind != ANY && Build.VERSION.SDK_INT >= 33) {
            Intent intent = new Intent(MediaStore.ACTION_PICK_IMAGES);
            if (kind == IMAGES) {
                intent.setType("image/*");
            } else if (kind == VIDEOS) {
                intent.setType("video/*");
            }
            if (multiple) {
                intent.putExtra(MediaStore.EXTRA_PICK_IMAGES_MAX, MediaStore.getPickImagesMaxLimit());
            }
            return intent;
        }
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.addCategory(Intent.CATEGORY_OPENABLE);
        List<String> types = new ArrayList<>();
        if (kind == IMAGES || kind == MEDIA) {
            types.add("image/*");
        }
        if (kind == VIDEOS || kind == MEDIA) {
            types.add("video/*");
        }
        if (kind == ANY && extensions != null) {
            MimeTypeMap map = MimeTypeMap.getSingleton();
            for (String extension : extensions) {
                String type = map.getMimeTypeFromExtension(extension.toLowerCase());
                if (type != null && !types.contains(type)) {
                    types.add(type);
                }
            }
        }
        if (types.size() == 1) {
            intent.setType(types.get(0));
        } else {
            intent.setType("*/*");
            if (!types.isEmpty()) {
                intent.putExtra(Intent.EXTRA_MIME_TYPES, types.toArray(new String[0]));
            }
        }
        intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multiple);
        return intent;
    }

    private static void answer(Activity activity, long id, int resultCode, Intent data) {
        if (resultCode != Activity.RESULT_OK || data == null) {
            nativePicked(id, null, null, null, null);
            return;
        }
        List<Uri> picked = new ArrayList<>();
        ClipData clip = data.getClipData();
        if (clip != null) {
            for (int i = 0; i < clip.getItemCount(); i++) {
                picked.add(clip.getItemAt(i).getUri());
            }
        } else if (data.getData() != null) {
            picked.add(data.getData());
        }
        ContentResolver resolver = activity.getContentResolver();
        int n = picked.size();
        String[] uris = new String[n];
        String[] names = new String[n];
        long[] sizes = new long[n];
        String[] types = new String[n];
        for (int i = 0; i < n; i++) {
            Uri uri = picked.get(i);
            uris[i] = uri.toString();
            names[i] = uri.getLastPathSegment();
            sizes[i] = -1;
            types[i] = resolver.getType(uri);
            try (Cursor cursor = resolver.query(uri, new String[] {
                    OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE}, null, null, null)) {
                if (cursor != null && cursor.moveToFirst()) {
                    if (!cursor.isNull(0)) {
                        names[i] = cursor.getString(0);
                    }
                    if (!cursor.isNull(1)) {
                        sizes[i] = cursor.getLong(1);
                    }
                }
            } catch (RuntimeException e) {
                // The name stays the address's last part, the size unknown.
            }
        }
        nativePicked(id, uris, names, sizes, types);
    }

    /** A picked file's bytes. */
    public static byte[] read(Activity activity, String uri) throws IOException {
        try (InputStream in = activity.getContentResolver().openInputStream(Uri.parse(uri))) {
            if (in == null) {
                throw new IOException(uri + " cannot be opened");
            }
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            copy(in, out);
            return out.toByteArray();
        }
    }

    /** Copies a picked file to {@code path}, without holding it in memory. */
    public static void save(Activity activity, String uri, String path) throws IOException {
        try (InputStream in = activity.getContentResolver().openInputStream(Uri.parse(uri));
                OutputStream out = new FileOutputStream(path)) {
            if (in == null) {
                throw new IOException(uri + " cannot be opened");
            }
            copy(in, out);
        }
    }

    private static void copy(InputStream in, OutputStream out) throws IOException {
        byte[] buffer = new byte[64 * 1024];
        int read;
        while ((read = in.read(buffer)) != -1) {
            out.write(buffer, 0, read);
        }
    }

    /**
     * Where the picker's answer comes back: added for the request, taken away once answered.
     */
    public static final class ResultFragment extends Fragment {
        private static final String TAG = "dev.frus.picker";
        private static final int REQUEST = 0x7f2a;
        private static boolean guarded;
        private long id;

        /** Required of a fragment; never used to bring one back (see {@link #guard}). */
        public ResultFragment() {}

        static void start(Activity activity, long id, Intent intent) {
            guard(activity);
            FragmentManager manager = activity.getFragmentManager();
            android.app.FragmentTransaction transaction = manager.beginTransaction();
            Fragment old = manager.findFragmentByTag(TAG);
            if (old != null) {
                transaction.remove(old);
            }
            ResultFragment fragment = new ResultFragment();
            fragment.id = id;
            transaction.add(fragment, TAG);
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
            if (activity != null) {
                answer(activity, id, resultCode, data);
                if (!activity.isFinishing()) {
                    getFragmentManager().beginTransaction().remove(this)
                            .commitAllowingStateLoss();
                }
            } else {
                nativePicked(id, null, null, null, null);
            }
        }

        /**
         * This class lives in a dex the application's own class loader cannot see, so a
         * fragment the activity saved would fail to come back and take the activity with it:
         * the saved fragments are taken out of the activity's state as it is saved.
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
