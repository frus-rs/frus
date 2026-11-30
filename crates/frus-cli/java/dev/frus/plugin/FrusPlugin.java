// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.plugin;

import android.app.Activity;
import android.content.Context;

/**
 * A plugin's Android side: the class its {@code [package.metadata.frus.plugin.android]
 * handler} names. frus makes one instance, with the public no-argument constructor, the first
 * time Rust calls the plugin, and keeps it for the process.
 *
 * <p>Every method here runs on Android's main thread. A call is answered once, through its
 * {@link PluginResult}, from any thread; long work goes to a thread of its own and answers
 * from there.
 *
 * <pre>
 * public final class BatteryPlugin extends FrusPlugin {
 *     public void onCall(PluginCall call, PluginResult result) {
 *         if (call.method.equals("level")) result.success(0.42);
 *         else result.notImplemented();
 *     }
 * }
 * </pre>
 */
public abstract class FrusPlugin {
    private Context context;
    private volatile Activity activity;

    final void attach(Activity activity) {
        this.activity = activity;
        if (context == null) {
            context = activity.getApplicationContext();
            onAttach();
        }
    }

    /** The application's context, for system services: set before the first call. */
    public final Context getContext() {
        return context;
    }

    /** The activity frus runs in: for what needs one (dialogs, permissions). */
    public final Activity getActivity() {
        return activity;
    }

    /** Called once, before the first call or subscription, with the context set. */
    public void onAttach() {}

    /** Answers one call from Rust, now or later, through {@code result}. */
    public abstract void onCall(PluginCall call, PluginResult result);

    /**
     * The first Rust subscriber to {@code event} arrived: send what happens to {@code events}
     * until {@link #onCancel}. Unimplemented by default.
     */
    public void onListen(String event, PluginEventSink events) {
        events.error("unimplemented", "no event " + event, null);
        events.endOfStream();
    }

    /** The last Rust subscriber to {@code event} left: stop sending it. */
    public void onCancel(String event) {}
}
