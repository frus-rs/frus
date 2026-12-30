// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Certificate **pinning** and the **bad-certificate hook** for the native engine.
//!
//! By default the native engine checks a server's certificate against the system's trust
//! store. Two controls change that, both
//! set on the client ([`Dio::pin_certificates`](super::Dio::pin_certificates),
//! [`Dio::pin_public_keys`](super::Dio::pin_public_keys),
//! [`Dio::on_bad_certificate`](super::Dio::on_bad_certificate)):
//!
//! - **Pinning** makes a request succeed only against a certificate (or a public key) you
//!   named, so a proxy that presents another certificate — even one a real authority
//!   signed — is refused. This is the strong defence against a man-in-the-middle proxy,
//!   and it works on every native platform without the system store. Pair it with a
//!   release that hides its endpoints from passive inspection.
//! - The **bad-certificate hook** is asked about a certificate the system store would
//!   refuse, and may accept it (a self-signed certificate on a development server, a
//!   certificate pinned by a fingerprint of your own).
//!
//! **The honest limit:** pinning and the hook raise the cost of intercepting the traffic;
//! they are not secrecy. A debugger inside the process, or a build that pins nothing, sees
//! the bytes. A real secret belongs on the server.
//!
//! **On the web** the browser owns the certificates; neither pinning nor the hook is
//! available there, and setting them is ignored (documented on each method).

use std::fmt;
use std::sync::Arc;

use super::adapter::MaybeSendSync;

/// Asked whether to accept a certificate the system trust store refused: given the
/// certificate's DER bytes and the host, it returns `true` to accept it. See
/// [`Dio::on_bad_certificate`](super::Dio::on_bad_certificate).
#[cfg(not(web))]
type BadCertificateFn = dyn Fn(&[u8], &str) -> bool + Send + Sync;
/// Asked whether to accept a certificate the system trust store refused.
#[cfg(web)]
type BadCertificateFn = dyn Fn(&[u8], &str) -> bool;

/// A callback that accepts or refuses an otherwise-rejected certificate. Clone-cheap.
#[derive(Clone)]
pub struct BadCertificateCallback(Arc<BadCertificateFn>);

impl BadCertificateCallback {
    /// A callback made of `f`: `f(certificate_der, host)` returns `true` to accept.
    pub fn new(f: impl Fn(&[u8], &str) -> bool + MaybeSendSync + 'static) -> Self {
        Self(Arc::new(f))
    }

    /// Asks the callback about a certificate.
    pub fn call(&self, certificate_der: &[u8], host: &str) -> bool {
        (self.0)(certificate_der, host)
    }
}

impl fmt::Debug for BadCertificateCallback {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BadCertificateCallback(..)")
    }
}

impl<F: Fn(&[u8], &str) -> bool + MaybeSendSync + 'static> From<F> for BadCertificateCallback {
    fn from(f: F) -> Self {
        Self::new(f)
    }
}

/// One certificate pin: a request against a pinned client succeeds only when the server's
/// certificate (or its public key) matches one of the pins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pin {
    /// The server's leaf certificate must have exactly these DER bytes.
    CertificateDer(Vec<u8>),
    /// The SHA-256 of the server's leaf certificate DER must be this (a certificate
    /// fingerprint).
    CertificateSha256([u8; 32]),
    /// The SHA-256 of the server's `SubjectPublicKeyInfo` (the public-key pin, HPKP-style)
    /// must be this. Survives a certificate renewal that keeps the key.
    PublicKeySha256([u8; 32]),
}

/// How a client checks a server's certificate, beyond the system trust store: the pins it
/// requires and the hook it asks about a refused certificate. Stored on a `Dio` and used
/// by the native engine; ignored on the web.
#[derive(Clone, Default, Debug)]
pub struct CertificateVerification {
    pins: Vec<Pin>,
    bad_certificate: Option<BadCertificateCallback>,
}

impl CertificateVerification {
    /// No pins and no hook: the system trust store alone.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `pins` to those required.
    pub fn with_pins(mut self, pins: impl IntoIterator<Item = Pin>) -> Self {
        self.pins.extend(pins);
        self
    }

    /// Sets the bad-certificate hook.
    pub fn with_bad_certificate(mut self, callback: impl Into<BadCertificateCallback>) -> Self {
        self.bad_certificate = Some(callback.into());
        self
    }

    /// The pins required (empty means none: the system store decides).
    pub fn pins(&self) -> &[Pin] {
        &self.pins
    }

    /// Whether no pin and no hook is set, so the default engine suffices.
    pub fn is_default(&self) -> bool {
        self.pins.is_empty() && self.bad_certificate.is_none()
    }

    /// The pins and the hook, cloned: what the native engine builds its verifier from.
    #[cfg_attr(web, allow(dead_code))]
    pub(crate) fn parts(&self) -> (Vec<Pin>, Option<BadCertificateCallback>) {
        (self.pins.clone(), self.bad_certificate.clone())
    }
}

/// The SHA-256 of `bytes`, for a fingerprint a developer reads from a server.
///
/// A small, dependency-free implementation (FIPS 180-4), computed once per pin, so it is
/// available on every platform — including the web, where the TLS crates are not built.
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    #[rustfmt::skip]
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (bytes.len() as u64).wrapping_mul(8);
    let mut msg = bytes.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    // `msg` is padded to a multiple of 64, so each chunk is a full 64-byte block.
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            *word = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ ((!v[4]) & v[6]);
            let t1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [
                t1.wrapping_add(t2),
                v[0],
                v[1],
                v[2],
                v[3].wrapping_add(t1),
                v[4],
                v[5],
                v[6],
            ];
        }
        for (hi, vi) in h.iter_mut().zip(v) {
            *hi = hi.wrapping_add(vi);
        }
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// The `SubjectPublicKeyInfo` DER of an X.509 certificate, to pin a public key. `None`
/// when the certificate cannot be walked.
///
/// A certificate is `SEQUENCE { tbsCertificate, signatureAlgorithm, signature }`, and the
/// `tbsCertificate` is `SEQUENCE { [0] version?, serialNumber, signature, issuer,
/// validity, subject, subjectPublicKeyInfo, … }`; this walks to the seventh field (the
/// sixth when no explicit version is present).
pub fn public_key_der(certificate_der: &[u8]) -> Option<Vec<u8>> {
    // The outer certificate SEQUENCE, then the tbsCertificate SEQUENCE inside it.
    let (_, cert_body, _) = der_tlv(certificate_der, 0)?;
    let (_, tbs_start, tbs_next) = der_tlv(certificate_der, cert_body)?;
    let mut pos = tbs_start;
    // An explicit [0] version is context tag 0xA0; skip it when present.
    let (tag, _, next) = der_tlv(certificate_der, pos)?;
    if tag == 0xA0 {
        pos = next;
    }
    // serialNumber, signature, issuer, validity, subject — skip the five fields.
    for _ in 0..5 {
        let (_, _, next) = der_tlv(certificate_der, pos)?;
        pos = next;
        if pos >= tbs_next {
            return None;
        }
    }
    // The subjectPublicKeyInfo: its whole TLV is the SPKI.
    let (_, _, spki_next) = der_tlv(certificate_der, pos)?;
    Some(certificate_der.get(pos..spki_next)?.to_vec())
}

/// Reads one DER TLV at `pos`: its tag, the start of its content, and the position just
/// past it (content end). `None` for a malformed or indefinite length.
fn der_tlv(bytes: &[u8], pos: usize) -> Option<(u8, usize, usize)> {
    let tag = *bytes.get(pos)?;
    let len_byte = *bytes.get(pos + 1)?;
    let (content_start, length) = if len_byte < 0x80 {
        (pos + 2, len_byte as usize)
    } else {
        let n = (len_byte & 0x7f) as usize;
        if n == 0 || n > 4 {
            return None; // indefinite, or a length too large to trust
        }
        let mut length = 0usize;
        for i in 0..n {
            length = (length << 8) | *bytes.get(pos + 2 + i)? as usize;
        }
        (pos + 2 + n, length)
    };
    let next = content_start.checked_add(length)?;
    if next > bytes.len() {
        return None;
    }
    Some((tag, content_start, next))
}

/// Whether a server's leaf certificate `der` matches one of the `pins`.
#[cfg_attr(web, allow(dead_code))]
pub(crate) fn pins_match(pins: &[Pin], der: &[u8]) -> bool {
    let cert_hash = sha256(der);
    let spki_hash = public_key_der(der).map(|spki| sha256(&spki));
    pins.iter().any(|pin| match pin {
        Pin::CertificateDer(bytes) => bytes.as_slice() == der,
        Pin::CertificateSha256(h) => *h == cert_hash,
        Pin::PublicKeySha256(h) => spki_hash == Some(*h),
    })
}

#[cfg(not(web))]
pub(crate) use native::{custom_agent, system_client_config};

#[cfg(not(web))]
mod native {
    use std::sync::Arc;

    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::crypto::{
        verify_tls12_signature, verify_tls13_signature, WebPkiSupportedAlgorithms,
    };
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, SignatureScheme};
    use ureq::unversioned::transport::{
        Buffers, ConnectionDetails, Connector, LazyBuffers, NextTimeout, TcpConnector, Transport,
        TransportAdapter,
    };

    use super::{pins_match, BadCertificateCallback, Pin};

    /// A rustls verifier that enforces pins, or asks the bad-certificate hook about a
    /// certificate the inner (system/webpki) verifier refused.
    #[derive(Debug)]
    struct PinningVerifier {
        /// The chain verifier (the platform's), used when no pin is set; `None` where the
        /// trust store could not be built (then only the hook can accept).
        inner: Option<Arc<dyn ServerCertVerifier>>,
        pins: Vec<Pin>,
        bad_certificate: Option<BadCertificateCallback>,
        algorithms: WebPkiSupportedAlgorithms,
    }

    impl ServerCertVerifier for PinningVerifier {
        fn verify_server_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            intermediates: &[CertificateDer<'_>],
            server_name: &ServerName<'_>,
            ocsp_response: &[u8],
            now: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            // Pinning is strict: the leaf must match a pin, whatever its chain.
            if !self.pins.is_empty() {
                if pins_match(&self.pins, end_entity.as_ref()) {
                    return Ok(ServerCertVerified::assertion());
                }
                return Err(rustls::Error::InvalidCertificate(
                    CertificateError::ApplicationVerificationFailure,
                ));
            }
            // No pin: run the chain verifier, then fall back to the hook on a refusal.
            let refusal = match &self.inner {
                Some(verifier) => match verifier.verify_server_cert(
                    end_entity,
                    intermediates,
                    server_name,
                    ocsp_response,
                    now,
                ) {
                    Ok(verified) => return Ok(verified),
                    Err(e) => e,
                },
                None => rustls::Error::InvalidCertificate(
                    CertificateError::ApplicationVerificationFailure,
                ),
            };
            if let Some(hook) = &self.bad_certificate {
                let host = match server_name {
                    ServerName::DnsName(d) => d.as_ref().to_string(),
                    ServerName::IpAddress(ip) => format!("{ip:?}"),
                    _ => String::new(),
                };
                if hook.call(end_entity.as_ref(), &host) {
                    return Ok(ServerCertVerified::assertion());
                }
            }
            Err(refusal)
        }

        fn verify_tls12_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            verify_tls12_signature(message, cert, dss, &self.algorithms)
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            verify_tls13_signature(message, cert, dss, &self.algorithms)
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.algorithms.supported_schemes()
        }
    }

    /// The system (platform) certificate verifier — the chain verifier used when no pin is
    /// set. `None` when a pin is set (it is not consulted then). Where the system's store
    /// cannot be read (a Linux without a CA bundle), the bundled roots judge.
    #[cfg(not(target_os = "android"))]
    fn platform_verifier(
        provider: &Arc<rustls::crypto::CryptoProvider>,
        pins: &[Pin],
    ) -> Option<Arc<dyn ServerCertVerifier>> {
        if !pins.is_empty() {
            return None;
        }
        rustls_platform_verifier::Verifier::new(provider.clone())
            .ok()
            .map(|v| Arc::new(v) as Arc<dyn ServerCertVerifier>)
            .or_else(|| bundled_roots_verifier(provider))
    }

    /// On Android, the system's trust store through frus's own bridge (milestone 899): the
    /// platform's verifier crate needs a Java component built and loaded by a build system
    /// frus does not use.
    #[cfg(target_os = "android")]
    fn platform_verifier(
        provider: &Arc<rustls::crypto::CryptoProvider>,
        pins: &[Pin],
    ) -> Option<Arc<dyn ServerCertVerifier>> {
        if !pins.is_empty() {
            return None;
        }
        Some(Arc::new(AndroidVerifier {
            fallback: bundled_roots_verifier(provider),
            algorithms: provider.signature_verification_algorithms,
        }))
    }

    /// The bundled Mozilla roots, for when the platform cannot be asked.
    fn bundled_roots_verifier(
        provider: &Arc<rustls::crypto::CryptoProvider>,
    ) -> Option<Arc<dyn ServerCertVerifier>> {
        let roots = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        rustls::client::WebPkiServerVerifier::builder_with_provider(
            Arc::new(roots),
            provider.clone(),
        )
        .build()
        .ok()
        .map(|v| v as Arc<dyn ServerCertVerifier>)
    }

    /// **The system's verdict on Android.** The host name is checked here, against the
    /// server's certificate, as every verifier does; the chain goes to the platform's trust
    /// manager (`android_trust`), which applies the system's certificates, the person's when
    /// the application accepts them, and its network security configuration. Where the
    /// platform cannot be asked — no activity, a failed call — the bundled roots judge
    /// instead of every connection being refused.
    #[cfg(target_os = "android")]
    #[derive(Debug)]
    struct AndroidVerifier {
        fallback: Option<Arc<dyn ServerCertVerifier>>,
        algorithms: WebPkiSupportedAlgorithms,
    }

    #[cfg(target_os = "android")]
    impl ServerCertVerifier for AndroidVerifier {
        fn verify_server_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            intermediates: &[CertificateDer<'_>],
            server_name: &ServerName<'_>,
            ocsp_response: &[u8],
            now: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            use crate::android_trust::Verdict;
            let parsed = rustls::server::ParsedCertificate::try_from(end_entity)?;
            rustls::client::verify_server_name(&parsed, server_name)?;
            let host = match server_name {
                ServerName::DnsName(name) => name.as_ref().to_string(),
                ServerName::IpAddress(ip) => std::net::IpAddr::from(*ip).to_string(),
                _ => String::new(),
            };
            let chain: Vec<&[u8]> = std::iter::once(end_entity.as_ref())
                .chain(intermediates.iter().map(|c| c.as_ref()))
                .collect();
            let refused = |error| Err(rustls::Error::InvalidCertificate(error));
            match crate::android_trust::check(&chain, &host) {
                Verdict::Trusted => Ok(ServerCertVerified::assertion()),
                Verdict::UnknownIssuer => refused(CertificateError::UnknownIssuer),
                Verdict::Expired => refused(CertificateError::Expired),
                Verdict::NotValidYet => refused(CertificateError::NotValidYet),
                Verdict::BadEncoding => refused(CertificateError::BadEncoding),
                Verdict::Unavailable => match &self.fallback {
                    Some(fallback) => fallback.verify_server_cert(
                        end_entity,
                        intermediates,
                        server_name,
                        ocsp_response,
                        now,
                    ),
                    None => refused(CertificateError::UnknownIssuer),
                },
            }
        }

        fn verify_tls12_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            verify_tls12_signature(message, cert, dss, &self.algorithms)
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            verify_tls13_signature(message, cert, dss, &self.algorithms)
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.algorithms.supported_schemes()
        }
    }

    /// Builds the rustls client configuration enforcing `pins` and asking `bad_certificate`
    /// about a refused certificate. `inner` is the chain verifier used when no pin is set.
    fn client_config(
        pins: Vec<Pin>,
        bad_certificate: Option<BadCertificateCallback>,
    ) -> Arc<ClientConfig> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let algorithms = provider.signature_verification_algorithms;
        // The chain verifier (needed only when no pin is set): the system's — on Android
        // through frus's own bridge to the platform's trust manager.
        let inner: Option<Arc<dyn ServerCertVerifier>> = platform_verifier(&provider, &pins);
        let verifier = Arc::new(PinningVerifier {
            inner,
            pins,
            bad_certificate,
            algorithms,
        });
        let config = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(rustls::ALL_VERSIONS)
            .expect("all TLS versions")
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_no_client_auth();
        Arc::new(config)
    }

    /// The configuration of a connection judged by the system's certificates, and nothing else:
    /// a WebSocket's.
    pub(crate) fn system_client_config() -> Arc<ClientConfig> {
        client_config(Vec::new(), None)
    }

    /// A connector that wraps a TCP transport in TLS with our custom verifier.
    #[derive(Debug)]
    struct VerifyingConnector {
        config: Arc<ClientConfig>,
    }

    impl<In: Transport + 'static> Connector<In> for VerifyingConnector {
        type Out = Box<dyn Transport>;

        fn connect(
            &self,
            details: &ConnectionDetails,
            chained: Option<In>,
        ) -> Result<Option<Self::Out>, ureq::Error> {
            let Some(transport) = chained else {
                return Ok(None);
            };
            // Only wrap an https connection that is not already TLS.
            if !details.needs_tls() || transport.is_tls() {
                return Ok(Some(Box::new(transport) as Box<dyn Transport>));
            }
            let name = details
                .uri
                .authority()
                .and_then(|a| {
                    let host = a.host();
                    // Strip a bracketed IPv6 host and any port.
                    let host = host
                        .strip_prefix('[')
                        .map_or(host, |h| h.split(']').next().unwrap_or(h));
                    ServerName::try_from(host.to_string()).ok()
                })
                .ok_or(ureq::Error::Tls("invalid server name for TLS"))?;
            let mut conn = rustls::ClientConnection::new(self.config.clone(), name)
                .map_err(|_| ureq::Error::Tls("rustls connection setup failed"))?;
            let mut sock = TransportAdapter::new(transport.boxed(), details.current_time.clone());
            sock.set_timeout(details.timeout);
            conn.complete_io(&mut sock).map_err(ureq::Error::Io)?;
            let stream = rustls::StreamOwned::new(conn, sock);
            let buffers = LazyBuffers::new(
                details.config.input_buffer_size(),
                details.config.output_buffer_size(),
            );
            Ok(Some(
                Box::new(VerifyingTransport { buffers, stream }) as Box<dyn Transport>
            ))
        }
    }

    /// A TLS transport over our verifier (mirrors ureq's own rustls transport, which is not
    /// constructible from outside the crate).
    struct VerifyingTransport {
        buffers: LazyBuffers,
        stream: rustls::StreamOwned<rustls::ClientConnection, TransportAdapter>,
    }

    impl std::fmt::Debug for VerifyingTransport {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("VerifyingTransport").finish_non_exhaustive()
        }
    }

    impl Transport for VerifyingTransport {
        fn buffers(&mut self) -> &mut dyn Buffers {
            &mut self.buffers
        }

        fn transmit_output(
            &mut self,
            amount: usize,
            timeout: NextTimeout,
        ) -> Result<(), ureq::Error> {
            use std::io::Write;
            self.stream.get_mut().set_timeout(timeout);
            let output = &self.buffers.output()[..amount];
            self.stream.write_all(output).map_err(ureq::Error::Io)?;
            Ok(())
        }

        fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
            use std::io::Read;
            self.stream.get_mut().set_timeout(timeout);
            let input = self.buffers.input_append_buf();
            let amount = self.stream.read(input).map_err(ureq::Error::Io)?;
            self.buffers.input_appended(amount);
            Ok(amount > 0)
        }

        fn is_open(&mut self) -> bool {
            self.stream.get_mut().get_mut().is_open()
        }

        fn is_tls(&self) -> bool {
            true
        }
    }

    /// A connector chain that opens a TCP socket and wraps it in TLS with our custom
    /// verifier, producing a boxed transport — what the tracking connector wraps for
    /// cancellation. (`VerifyingConnector` already boxes its output, so the chain's output
    /// is `Box<dyn Transport>`.)
    pub(crate) fn custom_agent(
        pins: Vec<Pin>,
        bad_certificate: Option<BadCertificateCallback>,
    ) -> impl Connector<(), Out = Box<dyn Transport>> {
        let config = client_config(pins, bad_certificate);
        ().chain(TcpConnector::default())
            .chain(VerifyingConnector { config })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_is_the_known_digest() {
        // SHA-256 of "abc".
        let h = sha256(b"abc");
        assert_eq!(
            h,
            [
                0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae,
                0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61,
                0xf2, 0x00, 0x15, 0xad
            ]
        );
    }

    #[test]
    fn a_pin_matches_the_exact_der_and_its_hash() {
        let der = vec![1u8, 2, 3, 4];
        assert!(pins_match(&[Pin::CertificateDer(der.clone())], &der));
        assert!(pins_match(&[Pin::CertificateSha256(sha256(&der))], &der));
        assert!(!pins_match(&[Pin::CertificateDer(vec![9, 9])], &der));
        assert!(!pins_match(&[Pin::CertificateSha256([0u8; 32])], &der));
    }

    #[test]
    fn der_tlv_reads_short_and_long_lengths() {
        // SEQUENCE, length 2, content [0x05, 0x00].
        let short = [0x30, 0x02, 0x05, 0x00];
        assert_eq!(der_tlv(&short, 0), Some((0x30, 2, 4)));
        // A long-form length of one byte (0x81 0x02).
        let long = [0x04, 0x81, 0x02, 0xaa, 0xbb];
        assert_eq!(der_tlv(&long, 0), Some((0x04, 3, 5)));
        // Truncated.
        assert_eq!(der_tlv(&[0x30, 0x05, 0x00], 0), None);
    }
}
