// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

package dev.frus.push;

import java.math.BigInteger;
import java.security.GeneralSecurityException;
import java.security.KeyFactory;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.interfaces.ECPrivateKey;
import java.security.interfaces.ECPublicKey;
import java.security.spec.ECGenParameterSpec;
import java.security.spec.ECPoint;
import java.security.spec.ECPublicKeySpec;
import java.security.spec.PKCS8EncodedKeySpec;
import java.util.Arrays;
import javax.crypto.Cipher;
import javax.crypto.KeyAgreement;
import javax.crypto.Mac;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.SecretKeySpec;

/**
 * Web Push's encryption (RFC 8291, over RFC 8188's {@code aes128gcm}), the receiver's side.
 * Nothing of Android's, so that a computer can test it.
 */
final class WebPush {
    private static final int POINT = 65;
    private static final int TAG = 16;

    private WebPush() {}

    /** A pair of keys on P-256. */
    static KeyPair keys() throws GeneralSecurityException {
        KeyPairGenerator generator = KeyPairGenerator.getInstance("EC");
        generator.initialize(new ECGenParameterSpec("secp256r1"));
        return generator.generateKeyPair();
    }

    /** {@code key} as the sender takes it: an uncompressed point. */
    static byte[] point(ECPublicKey key) {
        byte[] out = new byte[POINT];
        out[0] = 4;
        put(key.getW().getAffineX(), out, 1);
        put(key.getW().getAffineY(), out, 33);
        return out;
    }

    private static void put(BigInteger number, byte[] out, int at) {
        byte[] bytes = number.toByteArray();
        int from = Math.max(0, bytes.length - 32);
        int length = bytes.length - from;
        System.arraycopy(bytes, from, out, at + 32 - length, length);
    }

    /**
     * What {@code body} says, sent to the pair whose private key is {@code privateKey} (PKCS#8)
     * and whose public one is the point {@code publicKey}.
     */
    static byte[] open(byte[] body, byte[] privateKey, byte[] publicKey, byte[] auth)
            throws GeneralSecurityException {
        if (body.length < 21 + POINT + TAG + 1 || body[20] != POINT || body[21] != 4) {
            throw new GeneralSecurityException("not a Web Push message");
        }
        byte[] salt = Arrays.copyOfRange(body, 0, 16);
        byte[] sender = Arrays.copyOfRange(body, 21, 21 + POINT);
        KeyFactory factory = KeyFactory.getInstance("EC");
        ECPrivateKey own =
                (ECPrivateKey) factory.generatePrivate(new PKCS8EncodedKeySpec(privateKey));
        ECPoint at = new ECPoint(new BigInteger(1, Arrays.copyOfRange(sender, 1, 33)),
                new BigInteger(1, Arrays.copyOfRange(sender, 33, POINT)));
        KeyAgreement agreement = KeyAgreement.getInstance("ECDH");
        agreement.init(own);
        agreement.doPhase(factory.generatePublic(new ECPublicKeySpec(at, own.getParams())), true);
        byte[] secret = agreement.generateSecret();

        byte[] mixed = derive(auth, secret, join(ascii("WebPush: info\0"), publicKey, sender));
        byte[] key = derive(salt, mixed, ascii("Content-Encoding: aes128gcm\0"));
        byte[] nonce = derive(salt, mixed, ascii("Content-Encoding: nonce\0"));
        Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.DECRYPT_MODE, new SecretKeySpec(key, 0, 16, "AES"),
                new GCMParameterSpec(TAG * 8, nonce, 0, 12));
        byte[] padded = cipher.doFinal(body, 21 + POINT, body.length - 21 - POINT);
        // The text, a 2 (the last record, and Web Push has one), then zeros.
        int end = padded.length - 1;
        while (end >= 0 && padded[end] == 0) end--;
        if (end < 0 || padded[end] != 2) {
            throw new GeneralSecurityException("not a whole Web Push message");
        }
        return Arrays.copyOf(padded, end);
    }

    /** HKDF (RFC 5869) with SHA-256, its first 32 bytes. */
    private static byte[] derive(byte[] salt, byte[] input, byte[] info)
            throws GeneralSecurityException {
        return hmac(hmac(salt, input), join(info, new byte[] {1}));
    }

    private static byte[] hmac(byte[] key, byte[] text) throws GeneralSecurityException {
        Mac mac = Mac.getInstance("HmacSHA256");
        mac.init(new SecretKeySpec(key, "HmacSHA256"));
        return mac.doFinal(text);
    }

    private static byte[] ascii(String text) {
        byte[] out = new byte[text.length()];
        for (int i = 0; i < out.length; i++) out[i] = (byte) text.charAt(i);
        return out;
    }

    private static byte[] join(byte[]... parts) {
        int length = 0;
        for (byte[] part : parts) length += part.length;
        byte[] out = new byte[length];
        int at = 0;
        for (byte[] part : parts) {
            System.arraycopy(part, 0, out, at, part.length);
            at += part.length;
        }
        return out;
    }
}
