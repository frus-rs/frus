// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.plugin;

import android.app.Activity;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.os.Handler;
import android.os.Looper;
import java.util.HashMap;
import java.util.Map;

/**
 * What Rust calls (frus_shell::plugin, through JNI): finds each plugin's {@link FrusPlugin},
 * named by the application's meta-data {@code dev.frus.plugin.<plugin>} that frus writes from
 * the plugin's {@code handler}, and runs its calls on Android's main thread.
 *
 * <p>A call waits for the main thread: one busy for long delays the answer, and Rust's future
 * waits with it (there is no timeout, as on the other platforms). A call posted while the
 * main looper is quitting is answered {@code cancelled} at once.
 */
public final class PluginRuntime {
    /** The prefix of the meta-data naming each plugin's handler class. */
    public static final String META_DATA = "dev.frus.plugin.";

    /** The plugins made so far, by name. Main thread only. */
    private static final Map<String, FrusPlugin> PLUGINS = new HashMap<>();
    private static Handler main;

    private PluginRuntime() {}

    static native void nativeReply(long call, boolean ok, byte[] payload);

    static native void nativeEvent(String plugin, String event, int kind, byte[] payload);

    private static synchronized Handler main() {
        if (main == null) main = new Handler(Looper.getMainLooper());
        return main;
    }

    /** A call from Rust, on Rust's thread: run on the main thread. */
    public static void invoke(final Activity activity, final String plugin, final String method,
            final long call, final byte[] args) {
        boolean posted = main().post(new Runnable() {
            @Override
            public void run() {
                PluginResult result = new PluginResult(call);
                Object arguments;
                try {
                    arguments = PluginCodec.decode(args);
                } catch (IllegalArgumentException e) {
                    result.error("codec", e.getMessage(), null);
                    return;
                }
                FrusPlugin handler;
                try {
                    handler = plugin(activity, plugin);
                } catch (Exception e) {
                    result.error("unavailable", e.getMessage(), e.getClass().getName());
                    return;
                }
                try {
                    handler.onCall(new PluginCall(method, arguments), result);
                } catch (Throwable t) {
                    result.error("exception", t.toString(), t.getClass().getName());
                }
            }
        });
        if (!posted) {
            new PluginResult(call).error("cancelled", "Android's main looper is quitting", null);
        }
    }

    /** A subscription starting ({@code on}) or ending, from Rust: run on the main thread. */
    public static void listen(final Activity activity, final String plugin, final String event,
            final boolean on) {
        main().post(new Runnable() {
            @Override
            public void run() {
                PluginEventSink sink = new PluginEventSink(plugin, event);
                FrusPlugin handler;
                try {
                    handler = plugin(activity, plugin);
                } catch (Exception e) {
                    if (on) {
                        sink.error("unavailable", e.getMessage(), e.getClass().getName());
                        sink.endOfStream();
                    }
                    return;
                }
                try {
                    if (on) handler.onListen(event, sink);
                    else handler.onCancel(event);
                } catch (Throwable t) {
                    if (on) {
                        sink.error("exception", t.toString(), t.getClass().getName());
                        sink.endOfStream();
                    }
                }
            }
        });
    }

    private static FrusPlugin plugin(Activity activity, String name) throws Exception {
        FrusPlugin made = PLUGINS.get(name);
        if (made == null) {
            ApplicationInfo info = activity.getPackageManager()
                    .getApplicationInfo(activity.getPackageName(), PackageManager.GET_META_DATA);
            String className = info.metaData == null ? null : info.metaData.getString(META_DATA + name);
            if (className == null) {
                throw new ClassNotFoundException("the plugin " + name + " declares no Android handler"
                        + " ([package.metadata.frus.plugin.android] handler)");
            }
            Class<?> type = Class.forName(className, true, activity.getClassLoader());
            if (!FrusPlugin.class.isAssignableFrom(type)) {
                throw new ClassCastException(className + " does not extend dev.frus.plugin.FrusPlugin");
            }
            made = (FrusPlugin) type.getDeclaredConstructor().newInstance();
            PLUGINS.put(name, made);
        }
        made.attach(activity);
        return made;
    }
}
