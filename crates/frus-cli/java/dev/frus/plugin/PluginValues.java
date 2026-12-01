// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.plugin;

import java.util.List;
import java.util.Map;

/**
 * Reads decoded values as the types a declaration names, or says where one is not: what the
 * base class {@code frus plugins stubs} writes decodes each call's arguments with. Each
 * method throws {@link IllegalArgumentException} naming {@code at}, which the base class
 * answers as the code {@code codec}.
 */
public final class PluginValues {
    private PluginValues() {}

    private static IllegalArgumentException mismatch(String at, String wanted, Object value) {
        String got = value == null ? "null" : value.getClass().getSimpleName();
        return new IllegalArgumentException(at + ": expected " + wanted + ", got " + got);
    }

    /** The argument {@code name} of a call's arguments (a map), or null. */
    public static Object arg(Object arguments, String name) {
        return arguments instanceof Map ? ((Map<?, ?>) arguments).get(name) : null;
    }

    public static boolean bool(Object value, String at) {
        if (value instanceof Boolean) return (Boolean) value;
        throw mismatch(at, "a boolean", value);
    }

    public static long integer(Object value, String at) {
        if (value instanceof Long || value instanceof Integer || value instanceof Short
                || value instanceof Byte) {
            return ((Number) value).longValue();
        }
        if (value instanceof Double) {
            double d = (Double) value;
            if (d == Math.rint(d) && !Double.isInfinite(d)) return (long) d;
        }
        throw mismatch(at, "an integer", value);
    }

    public static double real(Object value, String at) {
        if (value instanceof Number) return ((Number) value).doubleValue();
        throw mismatch(at, "a number", value);
    }

    public static String text(Object value, String at) {
        if (value instanceof String) return (String) value;
        throw mismatch(at, "a string", value);
    }

    public static byte[] bytes(Object value, String at) {
        if (value instanceof byte[]) return (byte[]) value;
        throw mismatch(at, "bytes", value);
    }

    public static List<?> list(Object value, String at) {
        if (value instanceof List) return (List<?>) value;
        throw mismatch(at, "a list", value);
    }

    public static Map<?, ?> map(Object value, String at) {
        if (value instanceof Map) return (Map<?, ?>) value;
        throw mismatch(at, "a map", value);
    }
}
