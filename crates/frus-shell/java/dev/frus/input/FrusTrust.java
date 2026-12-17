package dev.frus.input;

import android.net.http.X509TrustManagerExtensions;

import java.io.ByteArrayInputStream;
import java.security.KeyStore;
import java.security.cert.CertificateException;
import java.security.cert.CertificateExpiredException;
import java.security.cert.CertificateFactory;
import java.security.cert.CertificateNotYetValidException;
import java.security.cert.X509Certificate;

import javax.net.ssl.TrustManager;
import javax.net.ssl.TrustManagerFactory;
import javax.net.ssl.X509TrustManager;

/**
 * The system's verdict on a server's certificate chain (milestone 899): the trust store a
 * native client uses, with the user's certificates and the application's network security
 * configuration taken into account as the platform takes them.
 *
 * <p>Only the chain is judged here. The host name and the handshake's signatures are checked
 * on the native side, by the TLS library, before and around this call. A pipe, not a
 * policy: the native side maps each verdict to its own error.
 */
public final class FrusTrust {
    private FrusTrust() {}

    /** The chain leads to a certificate the system trusts. */
    public static final int TRUSTED = 0;
    /** The chain leads nowhere the system trusts, or the system refused it otherwise. */
    public static final int UNKNOWN_ISSUER = 1;
    /** A certificate in the chain has expired. */
    public static final int EXPIRED = 2;
    /** A certificate in the chain is not valid yet. */
    public static final int NOT_YET_VALID = 3;
    /** A certificate could not be read. */
    public static final int BAD_ENCODING = 4;
    /** The system could not be asked: the native side falls back to its bundled roots. */
    public static final int UNAVAILABLE = 5;

    private static X509TrustManagerExtensions extensions;

    /** The platform's default trust manager, built once. */
    private static synchronized X509TrustManagerExtensions extensions() throws Exception {
        if (extensions == null) {
            TrustManagerFactory factory =
                    TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm());
            factory.init((KeyStore) null);
            for (TrustManager manager : factory.getTrustManagers()) {
                if (manager instanceof X509TrustManager) {
                    extensions = new X509TrustManagerExtensions((X509TrustManager) manager);
                    break;
                }
            }
            if (extensions == null) {
                throw new IllegalStateException("no X509TrustManager");
            }
        }
        return extensions;
    }

    /**
     * Judges a server's chain.
     *
     * @param chain the certificates as the server sent them, DER, the server's own first
     * @param host the name the connection was made to: the network security configuration's
     *     per-domain rules are looked up by it
     * @return one of the constants above
     */
    public static int check(byte[][] chain, String host) {
        X509Certificate[] certificates = new X509Certificate[chain.length];
        try {
            CertificateFactory factory = CertificateFactory.getInstance("X.509");
            for (int i = 0; i < chain.length; i++) {
                certificates[i] = (X509Certificate)
                        factory.generateCertificate(new ByteArrayInputStream(chain[i]));
            }
        } catch (CertificateException e) {
            return BAD_ENCODING;
        }
        X509TrustManagerExtensions trust;
        try {
            trust = extensions();
        } catch (Exception e) {
            return UNAVAILABLE;
        }
        try {
            // The key exchange's name is not the chain's business: the platform's trust
            // manager only asks that one is given.
            trust.checkServerTrusted(certificates, "RSA", host);
            return TRUSTED;
        } catch (CertificateException e) {
            for (Throwable cause = e; cause != null; cause = cause.getCause()) {
                if (cause instanceof CertificateExpiredException) {
                    return EXPIRED;
                }
                if (cause instanceof CertificateNotYetValidException) {
                    return NOT_YET_VALID;
                }
            }
            return UNKNOWN_ISSUER;
        } catch (RuntimeException e) {
            return UNAVAILABLE;
        }
    }
}
