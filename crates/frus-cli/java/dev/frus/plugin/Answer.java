// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.plugin;

/**
 * The typed answer to one call of a declared method: what the base class {@code frus plugins
 * stubs} writes hands each method. Given once, from any thread; a second answer is ignored,
 * and none at all answers the call {@code cancelled}, as {@link PluginResult} does.
 */
public final class Answer<T> {
    private final PluginResult result;
    private final Encoder<T> encoder;

    public Answer(PluginResult result, Encoder<T> encoder) {
        this.result = result;
        this.encoder = encoder;
    }

    /** Answers with {@code value} ({@code null} for a method that answers nothing). */
    public void success(T value) {
        Object encoded;
        try {
            encoded = encoder.encode(value);
        } catch (RuntimeException e) {
            result.error("codec", String.valueOf(e.getMessage()), null);
            return;
        }
        result.success(encoded);
    }

    /** Answers with an error: Rust's {@code PluginError} with these fields. */
    public void error(String code, String message, Object details) {
        result.error(code, message, details);
    }

    /** The untyped result underneath. */
    public PluginResult result() {
        return result;
    }
}
