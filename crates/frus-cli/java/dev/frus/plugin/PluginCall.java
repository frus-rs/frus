// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.plugin;

import java.util.Map;

/** One call from Rust: the method's name and its arguments, decoded. */
public final class PluginCall {
    /** The method's name, as Rust's {@code invoke} gave it. */
    public final String method;
    /**
     * The arguments: null, Boolean, Long, Double, String, byte[], a List or a Map (a Rust
     * struct arrives as a Map keyed by its field names).
     */
    public final Object arguments;

    PluginCall(String method, Object arguments) {
        this.method = method;
        this.arguments = arguments;
    }

    /** The argument under {@code key}, when the arguments are a map; null otherwise. */
    @SuppressWarnings("unchecked")
    public <T> T argument(String key) {
        if (arguments instanceof Map) {
            return (T) ((Map<?, ?>) arguments).get(key);
        }
        return null;
    }

    /** Whether the arguments are a map holding {@code key}. */
    public boolean hasArgument(String key) {
        return arguments instanceof Map && ((Map<?, ?>) arguments).containsKey(key);
    }
}
