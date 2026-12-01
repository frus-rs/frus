// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.plugin;

/**
 * Where a declared event's values go, typed: every Rust subscriber's. Any thread. What the
 * base class {@code frus plugins stubs} writes hands each event's {@code listen} method.
 */
public final class Emitter<T> {
    private final PluginEventSink sink;
    private final Encoder<T> encoder;

    public Emitter(PluginEventSink sink, Encoder<T> encoder) {
        this.sink = sink;
        this.encoder = encoder;
    }

    /** Sends {@code value} to every subscriber. */
    public void success(T value) {
        Object encoded;
        try {
            encoded = encoder.encode(value);
        } catch (RuntimeException e) {
            sink.error("codec", String.valueOf(e.getMessage()), null);
            return;
        }
        sink.success(encoded);
    }

    /** Sends an error to every subscriber; the stream goes on. */
    public void error(String code, String message, Object details) {
        sink.error(code, message, details);
    }

    /** Ends the stream for every subscriber. */
    public void endOfStream() {
        sink.endOfStream();
    }

    /** The untyped sink underneath. */
    public PluginEventSink sink() {
        return sink;
    }
}
