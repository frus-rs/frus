// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.plugin;

import java.util.concurrent.atomic.AtomicBoolean;

/**
 * The answer to one call: given once, from any thread. A second answer is ignored. A result
 * collected without an answer answers the call with the code {@code cancelled}.
 */
public final class PluginResult {
    private final long call;
    private final AtomicBoolean done = new AtomicBoolean();

    PluginResult(long call) {
        this.call = call;
    }

    /** Answers with {@code value} (see {@link PluginCodec} for the types it can be). */
    public void success(Object value) {
        if (!done.compareAndSet(false, true)) return;
        byte[] bytes;
        try {
            bytes = PluginCodec.encode(value);
        } catch (IllegalArgumentException e) {
            PluginRuntime.nativeReply(call, false, PluginCodec.encodeError("codec", e.getMessage(), null));
            return;
        }
        PluginRuntime.nativeReply(call, true, bytes);
    }

    /** Answers with an error: Rust's {@code PluginError} with these fields. */
    public void error(String code, String message, Object details) {
        if (!done.compareAndSet(false, true)) return;
        PluginRuntime.nativeReply(call, false, PluginCodec.encodeError(code, message, details));
    }

    /** Answers that this side has no such method. */
    public void notImplemented() {
        error("unimplemented", "the Android side has no such method", null);
    }

    @Override
    protected void finalize() throws Throwable {
        try {
            if (!done.get()) {
                error("cancelled", "the plugin dropped the call without answering", null);
            }
        } finally {
            super.finalize();
        }
    }
}
