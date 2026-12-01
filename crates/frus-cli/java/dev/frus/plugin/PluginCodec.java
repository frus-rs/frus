// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.plugin;

import java.io.ByteArrayOutputStream;
import java.nio.charset.Charset;
import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * The plugin wire format, as the Rust side writes and reads it (frus_shell::plugin::codec):
 * a version byte, then one tagged value. Integers are zigzag varints, floats 8 bytes
 * little-endian, text UTF-8.
 *
 * <p>Encoded: null, Boolean, Byte/Short/Integer/Long, Float/Double, CharSequence, byte[],
 * int[]/long[]/double[]/Object[], Collection, Map, Enum (its name). Decoded: null, Boolean,
 * Long, Double, String, byte[], ArrayList, LinkedHashMap.
 */
public final class PluginCodec {
    /** The version this side writes, and the newest it reads. */
    public static final int VERSION = 1;

    private static final Charset UTF8 = Charset.forName("UTF-8");
    private static final int NULL = 0, FALSE = 1, TRUE = 2, INT = 3, FLOAT = 4, STRING = 5,
            BYTES = 6, LIST = 7, MAP = 8;
    private static final int MAX_DEPTH = 128;

    private PluginCodec() {}

    /** {@code value} as a message. Throws IllegalArgumentException for a type it cannot carry. */
    public static byte[] encode(Object value) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.write(VERSION);
        write(out, value, 0);
        return out.toByteArray();
    }

    /** An error as a message: the map {code, message, details}. */
    public static byte[] encodeError(String code, String message, Object details) {
        Map<String, Object> error = new LinkedHashMap<>();
        error.put("code", code == null ? "error" : code);
        error.put("message", message == null ? "" : message);
        error.put("details", details);
        try {
            return encode(error);
        } catch (IllegalArgumentException e) {
            error.put("details", String.valueOf(details));
            return encode(error);
        }
    }

    /** The value a message holds. Throws IllegalArgumentException for a broken message. */
    public static Object decode(byte[] bytes) {
        if (bytes == null || bytes.length == 0) {
            throw new IllegalArgumentException("an empty message");
        }
        int version = bytes[0] & 0xff;
        if (version == 0 || version > VERSION) {
            throw new IllegalArgumentException("a message of version " + version
                    + "; this side reads up to version " + VERSION);
        }
        Reader reader = new Reader(bytes, 1);
        Object value = reader.value(0);
        if (reader.at != bytes.length) {
            throw new IllegalArgumentException((bytes.length - reader.at) + " bytes after the value");
        }
        return value;
    }

    private static void varint(ByteArrayOutputStream out, long n) {
        while ((n & ~0x7fL) != 0) {
            out.write((int) ((n & 0x7f) | 0x80));
            n >>>= 7;
        }
        out.write((int) n);
    }

    private static void integer(ByteArrayOutputStream out, long n) {
        out.write(INT);
        varint(out, (n << 1) ^ (n >> 63));
    }

    private static void floating(ByteArrayOutputStream out, double d) {
        out.write(FLOAT);
        long bits = Double.doubleToRawLongBits(d);
        for (int i = 0; i < 8; i++) {
            out.write((int) (bits >>> (8 * i)) & 0xff);
        }
    }

    private static void bytes(ByteArrayOutputStream out, int tag, byte[] b) {
        out.write(tag);
        varint(out, b.length);
        out.write(b, 0, b.length);
    }

    private static void write(ByteArrayOutputStream out, Object value, int depth) {
        if (depth > MAX_DEPTH) {
            throw new IllegalArgumentException("lists or maps nested deeper than " + MAX_DEPTH);
        }
        if (value == null) {
            out.write(NULL);
        } else if (value instanceof Boolean) {
            out.write(((Boolean) value) ? TRUE : FALSE);
        } else if (value instanceof Long || value instanceof Integer || value instanceof Short
                || value instanceof Byte) {
            integer(out, ((Number) value).longValue());
        } else if (value instanceof Double || value instanceof Float) {
            floating(out, ((Number) value).doubleValue());
        } else if (value instanceof CharSequence) {
            bytes(out, STRING, value.toString().getBytes(UTF8));
        } else if (value instanceof byte[]) {
            bytes(out, BYTES, (byte[]) value);
        } else if (value instanceof Enum) {
            bytes(out, STRING, ((Enum<?>) value).name().getBytes(UTF8));
        } else if (value instanceof int[]) {
            int[] a = (int[]) value;
            out.write(LIST);
            varint(out, a.length);
            for (int v : a) integer(out, v);
        } else if (value instanceof long[]) {
            long[] a = (long[]) value;
            out.write(LIST);
            varint(out, a.length);
            for (long v : a) integer(out, v);
        } else if (value instanceof double[]) {
            double[] a = (double[]) value;
            out.write(LIST);
            varint(out, a.length);
            for (double v : a) floating(out, v);
        } else if (value instanceof Object[]) {
            Object[] a = (Object[]) value;
            out.write(LIST);
            varint(out, a.length);
            for (Object v : a) write(out, v, depth + 1);
        } else if (value instanceof Collection) {
            Collection<?> c = (Collection<?>) value;
            out.write(LIST);
            varint(out, c.size());
            for (Object v : c) write(out, v, depth + 1);
        } else if (value instanceof Map) {
            Map<?, ?> m = (Map<?, ?>) value;
            out.write(MAP);
            varint(out, m.size());
            for (Map.Entry<?, ?> e : m.entrySet()) {
                write(out, e.getKey(), depth + 1);
                write(out, e.getValue(), depth + 1);
            }
        } else {
            throw new IllegalArgumentException("a plugin value cannot be a "
                    + value.getClass().getName());
        }
    }

    private static final class Reader {
        final byte[] bytes;
        int at;

        Reader(byte[] bytes, int at) {
            this.bytes = bytes;
            this.at = at;
        }

        int next() {
            if (at >= bytes.length) {
                throw new IllegalArgumentException("the message ends inside a value");
            }
            return bytes[at++] & 0xff;
        }

        long varint() {
            long n = 0;
            for (int shift = 0; shift < 64; shift += 7) {
                int b = next();
                n |= ((long) (b & 0x7f)) << shift;
                if ((b & 0x80) == 0) return n;
            }
            throw new IllegalArgumentException("a length or integer longer than 64 bits");
        }

        int length(long per) {
            long n = varint();
            long left = bytes.length - at;
            // Divided, not multiplied: a huge count must not overflow past the check.
            if (n < 0 || n > left / per) {
                throw new IllegalArgumentException("a length of " + n + " with " + left + " bytes left");
            }
            return (int) n;
        }

        Object value(int depth) {
            if (depth > MAX_DEPTH) {
                throw new IllegalArgumentException("lists or maps nested deeper than " + MAX_DEPTH);
            }
            int tag = next();
            switch (tag) {
                case NULL: return null;
                case FALSE: return Boolean.FALSE;
                case TRUE: return Boolean.TRUE;
                case INT: {
                    long z = varint();
                    return (z >>> 1) ^ -(z & 1);
                }
                case FLOAT: {
                    length0(8);
                    long bits = 0;
                    for (int i = 0; i < 8; i++) bits |= ((long) (bytes[at + i] & 0xff)) << (8 * i);
                    at += 8;
                    return Double.longBitsToDouble(bits);
                }
                case STRING: {
                    int n = length(1);
                    String s = new String(bytes, at, n, UTF8);
                    at += n;
                    return s;
                }
                case BYTES: {
                    int n = length(1);
                    byte[] b = new byte[n];
                    System.arraycopy(bytes, at, b, 0, n);
                    at += n;
                    return b;
                }
                case LIST: {
                    int n = length(1);
                    List<Object> list = new ArrayList<>(n);
                    for (int i = 0; i < n; i++) list.add(value(depth + 1));
                    return list;
                }
                case MAP: {
                    int n = length(2);
                    Map<Object, Object> map = new LinkedHashMap<>();
                    for (int i = 0; i < n; i++) {
                        Object key = value(depth + 1);
                        map.put(key, value(depth + 1));
                    }
                    return map;
                }
                default:
                    throw new IllegalArgumentException("an unknown tag " + tag + " (a newer writer?)");
            }
        }

        void length0(int n) {
            if (bytes.length - at < n) {
                throw new IllegalArgumentException("the message ends inside a value");
            }
        }
    }
}
