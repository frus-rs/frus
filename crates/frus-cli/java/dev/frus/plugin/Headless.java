// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.plugin;

import android.content.Context;
import android.util.Log;
import java.lang.reflect.InvocationTargetException;

/**
 * Runs one of the application's headless entry points ({@code frus::main!(app, headless: {
 * "push" => on_push })}) from a plugin's service or receiver, whether the application is open
 * or not (milestone 1032).
 */
public final class Headless {
    /** The entry point ended well. */
    public static final int DONE = 0;
    /** The entry point failed, and may be run again later. */
    public static final int RETRY = 1;
    /** The application declares no entry point of that name. */
    public static final int NO_ENTRY = 2;

    private Headless() {}

    /**
     * Runs the entry point {@code name} with {@code input} and waits for it: never on the main
     * thread. Answers {@link #DONE}, {@link #RETRY} or {@link #NO_ENTRY}.
     */
    public static int run(Context context, String name, String input) {
        try {
            // In the package only when the application declares entry points.
            Class<?> service = Class.forName(
                    "dev.frus.FrusJobService", true, context.getClassLoader());
            return (Integer) service.getMethod("run", Context.class, String.class, String.class)
                    .invoke(null, context.getApplicationContext(), name, input);
        } catch (ClassNotFoundException none) {
            return NO_ENTRY;
        } catch (InvocationTargetException failure) {
            Log.e("frus", "the entry point " + name + " could not run", failure.getCause());
            return RETRY;
        } catch (ReflectiveOperationException failure) {
            Log.e("frus", "the entry point " + name + " could not run", failure);
            return RETRY;
        }
    }
}
