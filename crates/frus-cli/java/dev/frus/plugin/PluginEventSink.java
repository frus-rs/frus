// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.plugin;

/** Where one event stream's values go: every Rust subscriber's. Any thread. */
public final class PluginEventSink {
    private final String plugin;
    private final String event;

    PluginEventSink(String plugin, String event) {
        this.plugin = plugin;
        this.event = event;
    }

    /** Sends {@code value} to every subscriber. */
    public void success(Object value) {
        byte[] bytes;
        try {
            bytes = PluginCodec.encode(value);
        } catch (IllegalArgumentException e) {
            error("codec", e.getMessage(), null);
            return;
        }
        PluginRuntime.nativeEvent(plugin, event, 0, bytes);
    }

    /** Sends an error to every subscriber; the stream goes on. */
    public void error(String code, String message, Object details) {
        PluginRuntime.nativeEvent(plugin, event, 1, PluginCodec.encodeError(code, message, details));
    }

    /** Ends the stream for every subscriber. */
    public void endOfStream() {
        PluginRuntime.nativeEvent(plugin, event, 2, new byte[0]);
    }
}
