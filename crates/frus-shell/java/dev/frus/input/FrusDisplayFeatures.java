// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.input;

import android.app.Activity;
import android.graphics.Rect;
import android.os.Build;
import android.view.DisplayCutout;
import android.view.View;
import android.view.WindowInsets;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;

/**
 * What splits the screen (milestone 1020, #594): a foldable's hinge or fold, from the window
 * manager's extensions, and the display's cut-outs.
 *
 * <p>The extensions are the system library the window manager's Jetpack library is built on,
 * {@code androidx.window.extensions}, declared in the manifest as an optional library. They
 * are reached by reflection, so that a device without them (most phones that do not fold)
 * costs nothing: {@link #start} answers that there is nothing to listen to, and only the
 * cut-outs are reported.
 *
 * <p>Every report hands the native side the whole list, six numbers a feature: the bounds in
 * the window's pixels (left, top, width, height), the kind (1 fold, 2 hinge, 3 cut-out), and
 * the posture (1 flat, 2 half opened, 0 unknown).
 */
public final class FrusDisplayFeatures {
    /** Hands the native side the list; registered by it before {@link #start}. */
    private static native void nativeFeatures(int[] packed);

    /** The folds and hinges last reported, packed. */
    private static int[] folds = new int[0];
    /** The cut-outs last seen, packed. */
    private static int[] cutouts = new int[0];
    /** The listener given to the extensions, kept so that it is not collected. */
    private static Consumer<Object> listener;

    private FrusDisplayFeatures() {}

    /** Starts listening; whether the window manager's extensions answered. */
    public static boolean start(final Activity activity) {
        final View decor = activity.getWindow().getDecorView();
        // The cut-outs move with the window (a rotation): read again after each layout.
        decor.addOnLayoutChangeListener(
                (v, l, t, r, b, ol, ot, or, ob) -> {
                    if (readCutouts(decor)) {
                        report();
                    }
                });
        readCutouts(decor);
        report();
        try {
            Class<?> provider =
                    Class.forName("androidx.window.extensions.WindowExtensionsProvider");
            Object extensions = provider.getMethod("getWindowExtensions").invoke(null);
            Class<?> extensionsType =
                    Class.forName("androidx.window.extensions.WindowExtensions");
            Object component =
                    extensionsType.getMethod("getWindowLayoutComponent").invoke(extensions);
            if (component == null) {
                return false;
            }
            Class<?> componentType =
                    Class.forName("androidx.window.extensions.layout.WindowLayoutComponent");
            Method add =
                    componentType.getMethod(
                            "addWindowLayoutInfoListener", Activity.class, Consumer.class);
            listener = FrusDisplayFeatures::layoutChanged;
            add.invoke(component, activity, listener);
            return true;
        } catch (Throwable missing) {
            // No extensions on this device, or a version without this call.
            return false;
        }
    }

    /** A new window layout: its folds and hinges replace the last ones. */
    private static void layoutChanged(Object info) {
        try {
            Class<?> infoType =
                    Class.forName("androidx.window.extensions.layout.WindowLayoutInfo");
            List<?> features = (List<?>) infoType.getMethod("getDisplayFeatures").invoke(info);
            Class<?> featureType =
                    Class.forName("androidx.window.extensions.layout.DisplayFeature");
            Class<?> foldingType =
                    Class.forName("androidx.window.extensions.layout.FoldingFeature");
            Method bounds = featureType.getMethod("getBounds");
            Method type = foldingType.getMethod("getType");
            Method state = foldingType.getMethod("getState");
            List<int[]> out = new ArrayList<>();
            for (Object feature : features) {
                Rect r = (Rect) bounds.invoke(feature);
                int kind = 0;
                int posture = 0;
                if (foldingType.isInstance(feature)) {
                    // FoldingFeature: TYPE_FOLD 1, TYPE_HINGE 2; STATE_FLAT 1, STATE_HALF_OPENED 2.
                    kind = (Integer) type.invoke(feature);
                    posture = (Integer) state.invoke(feature);
                }
                out.add(new int[] {r.left, r.top, r.width(), r.height(), kind, posture});
            }
            folds = pack(out);
        } catch (Throwable unreadable) {
            folds = new int[0];
        }
        report();
    }

    /** Reads the cut-outs; whether they changed. */
    private static boolean readCutouts(View decor) {
        int[] now = new int[0];
        if (Build.VERSION.SDK_INT >= 28) {
            WindowInsets insets = decor.getRootWindowInsets();
            DisplayCutout cutout = insets == null ? null : insets.getDisplayCutout();
            if (cutout != null) {
                List<int[]> out = new ArrayList<>();
                for (Rect r : cutout.getBoundingRects()) {
                    out.add(new int[] {r.left, r.top, r.width(), r.height(), 3, 0});
                }
                now = pack(out);
            }
        }
        if (java.util.Arrays.equals(now, cutouts)) {
            return false;
        }
        cutouts = now;
        return true;
    }

    private static int[] pack(List<int[]> features) {
        int[] packed = new int[features.size() * 6];
        for (int i = 0; i < features.size(); i++) {
            System.arraycopy(features.get(i), 0, packed, i * 6, 6);
        }
        return packed;
    }

    private static void report() {
        int[] all = new int[folds.length + cutouts.length];
        System.arraycopy(folds, 0, all, 0, folds.length);
        System.arraycopy(cutouts, 0, all, folds.length, cutouts.length);
        try {
            nativeFeatures(all);
        } catch (UnsatisfiedLinkError notYet) {
            // Registered before start; nothing to do if it is not.
        }
    }
}
