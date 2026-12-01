// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.plugin;

/**
 * Turns a typed value into what {@link PluginCodec} encodes: what the base class {@code frus
 * plugins stubs} writes from a plugin's declaration hands each {@link Answer} and
 * {@link Emitter}.
 */
public interface Encoder<T> {
    /** The value as null, Boolean, Long, Double, String, byte[], a List or a Map. */
    Object encode(T value);
}
