// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Milestone 1034: `WebPush.java`, which reads the messages UnifiedPush brings, against the
//! example of RFC 8291 (appendix A). It has nothing of Android's, so the computer's Java runs
//! it; without a JDK the test says so and passes.

use std::path::Path;
use std::process::Command;

const MAIN: &str = r#"package dev.frus.push;

import java.math.BigInteger;
import java.security.*;
import java.security.interfaces.*;
import java.security.spec.*;
import java.util.*;

public final class Main {
    static byte[] b(String text) { return Base64.getUrlDecoder().decode(text); }

    static void refused(byte[] body, byte[] own, byte[] point, byte[] auth, String what) {
        try {
            WebPush.open(body, own, point, auth);
        } catch (GeneralSecurityException right) {
            return;
        }
        throw new AssertionError(what + " was taken");
    }

    public static void main(String[] args) throws Exception {
        ECParameterSpec curve = ((ECPrivateKey) WebPush.keys().getPrivate()).getParams();
        byte[] own = KeyFactory.getInstance("EC").generatePrivate(new ECPrivateKeySpec(
                new BigInteger(1, b("q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94")), curve)).getEncoded();
        byte[] point = b("BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4");
        byte[] auth = b("BTBZMqHH6r4Tts7J_aSIgg");
        byte[] body = b("DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN");
        System.out.println(new String(WebPush.open(body, own, point, auth), "UTF-8"));

        byte[] changed = body.clone();
        changed[changed.length - 1] ^= 1;
        refused(changed, own, point, auth, "a changed message");
        refused(body, own, point, new byte[16], "another secret");
        refused(Arrays.copyOf(body, 60), own, point, auth, "a cut message");
        refused("hello".getBytes("UTF-8"), own, point, auth, "a plain text");
        byte[] off = body.clone();
        off[85] ^= 1;
        refused(off, own, point, auth, "a point off the curve");

        // The point's numbers keep their 32 bytes, with zeros in front of a small one.
        for (int i = 0; i < 600; i++) {
            ECPublicKey key = (ECPublicKey) WebPush.keys().getPublic();
            byte[] written = WebPush.point(key);
            boolean same = written.length == 65 && written[0] == 4
                    && new BigInteger(1, Arrays.copyOfRange(written, 1, 33)).equals(key.getW().getAffineX())
                    && new BigInteger(1, Arrays.copyOfRange(written, 33, 65)).equals(key.getW().getAffineY());
            if (!same) throw new AssertionError("a point is written wrong");
        }
    }
}
"#;

fn tool(name: &str) -> Command {
    match std::env::var_os("JAVA_HOME") {
        Some(home) => Command::new(Path::new(&home).join("bin").join(name)),
        None => Command::new(name),
    }
}

#[test]
fn the_rfc_s_example_is_read_and_a_changed_one_refused() {
    if tool("javac").arg("-version").output().is_err() {
        eprintln!("no JDK: not checked");
        return;
    }
    let dir = std::env::temp_dir().join(format!("frus-web-push-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Main.java"), MAIN).unwrap();
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("android/java/dev/frus/push/WebPush.java");
    let compiled = tool("javac")
        .args(["-encoding", "UTF-8", "-d"])
        .arg(&dir)
        .arg(dir.join("Main.java"))
        .arg(source)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let ran = tool("java")
        .arg("-cp")
        .arg(&dir)
        .arg("dev.frus.push.Main")
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&ran.stdout).trim(),
        "When I grow up, I want to be a watermelon"
    );
}
