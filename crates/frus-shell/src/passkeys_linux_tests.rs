// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Passkeys on Linux against what is made for the tests: a credential portal and a notification
//! server on a bus of their own, a program that types the PIN, and security keys that speak
//! CTAP2 to the real `libfido2`. Nothing of the machine's is asked. They need `dbus-daemon` and
//! `libfido2`, so they are ignored where those may be missing, and run by CI on Linux:
//! `cargo test -p frus-shell --features passkeys --lib -- --ignored passkeys_linux`.

use std::collections::VecDeque;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::io::BufRead;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};

use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::KeyPair;
use ring::{agreement, digest, hmac, signature};
use zbus5::message::Header;
// The macros write paths into a crate of this name.
use zbus5 as zbus;
use zbus5::{fdo, interface};

use super::*;
use crate::desktop_bus::{lock, NOTIFICATIONS, NOTIFICATIONS_PATH, TEST_ADDRESS, TEST_TURN};
use crate::passkeys::tests::futures_lite_block_on as wait_for;

// --- CBOR, as much as a security key needs ---

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Cbor {
    Int(i64),
    Bytes(Vec<u8>),
    Text(String),
    List(Vec<Cbor>),
    /// In the order written.
    Map(Vec<(Cbor, Cbor)>),
    Bool(bool),
}

use Cbor::{Bool, Bytes, Int, List, Map, Text};

fn text(text: &str) -> Cbor {
    Text(text.into())
}

impl Cbor {
    fn write(&self, out: &mut Vec<u8>) {
        fn head(out: &mut Vec<u8>, major: u8, n: u64) {
            match n {
                0..=23 => out.push(major << 5 | n as u8),
                24..=0xff => out.extend([major << 5 | 24, n as u8]),
                _ => {
                    out.push(major << 5 | 25);
                    out.extend((n as u16).to_be_bytes());
                }
            }
        }
        match self {
            Int(n @ 0..) => head(out, 0, *n as u64),
            Int(n) => head(out, 1, (-1 - n) as u64),
            Bytes(bytes) => {
                head(out, 2, bytes.len() as u64);
                out.extend(bytes);
            }
            Text(text) => {
                head(out, 3, text.len() as u64);
                out.extend(text.as_bytes());
            }
            List(list) => {
                head(out, 4, list.len() as u64);
                list.iter().for_each(|item| item.write(out));
            }
            Map(map) => {
                head(out, 5, map.len() as u64);
                for (key, value) in map {
                    key.write(out);
                    value.write(out);
                }
            }
            Bool(yes) => out.push(0xf4 + u8::from(*yes)),
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.write(&mut out);
        out
    }

    fn read(from: &mut &[u8]) -> Cbor {
        let mut take = |n: usize| {
            let (taken, rest) = from.split_at(n);
            *from = rest;
            taken.to_vec()
        };
        let head = take(1)[0];
        if head >> 5 == 7 {
            return Bool(head == 0xf5);
        }
        let n = match head & 31 {
            small @ 0..=23 => u64::from(small),
            wide => take(1 << (wide - 24))
                .iter()
                .fold(0, |n, byte| n << 8 | u64::from(*byte)),
        };
        match head >> 5 {
            0 => Int(n as i64),
            1 => Int(-1 - n as i64),
            2 => Bytes(take(n as usize)),
            3 => Text(String::from_utf8(take(n as usize)).unwrap()),
            4 => List((0..n).map(|_| Cbor::read(from)).collect()),
            _ => Map((0..n)
                .map(|_| (Cbor::read(from), Cbor::read(from)))
                .collect()),
        }
    }

    fn get(&self, key: &Cbor) -> Option<&Cbor> {
        let Map(map) = self else {
            panic!("not a map: {self:?}")
        };
        map.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn at(&self, key: i64) -> Option<&Cbor> {
        self.get(&Int(key))
    }

    fn data(&self) -> &[u8] {
        match self {
            Bytes(bytes) => bytes,
            other => panic!("not bytes: {other:?}"),
        }
    }

    fn items(&self) -> &[Cbor] {
        match self {
            List(list) => list,
            other => panic!("not a list: {other:?}"),
        }
    }
}

// --- the security key ---

fn sha256(data: &[u8]) -> Vec<u8> {
    digest::digest(&digest::SHA256, data).as_ref().to_vec()
}

struct Stored {
    id: Vec<u8>,
    rp_id: String,
    user: Vec<u8>,
    name: String,
    resident: bool,
    pair: signature::EcdsaKeyPair,
}

/// How a key is touched.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Touch {
    AtOnce,
    /// Waited for; the test touches it.
    Waited,
    Done,
}

struct Fake {
    pin: Option<&'static str>,
    tries: i64,
    wrong_in_a_row: u32,
    /// A reader on the key, and whether each finger in turn is the owner's.
    fingers: Option<Vec<bool>>,
    touch: Touch,
    /// It gives up waiting for a touch, once.
    gives_up: bool,
    keeps: bool,
    most: i64,
    /// A key of before passkeys.
    old: bool,
    stored: Vec<Stored>,
    next: Vec<Vec<u8>>,
    agreement: Option<agreement::EphemeralPrivateKey>,
    token: [u8; 32],
    log: Vec<String>,
}

impl Default for Fake {
    fn default() -> Fake {
        Fake {
            pin: None,
            tries: 8,
            wrong_in_a_row: 0,
            fingers: None,
            touch: Touch::AtOnce,
            gives_up: false,
            keeps: true,
            most: 8,
            old: false,
            stored: Vec::new(),
            next: Vec::new(),
            agreement: None,
            token: [7; 32],
            log: Vec::new(),
        }
    }
}

type SharedKey = Arc<Mutex<Fake>>;

const AAGUID: [u8; 16] = [0xaa; 16];

impl Fake {
    /// Whether the person touched it, which counts once.
    fn is_touched(&mut self) -> bool {
        match self.touch {
            Touch::AtOnce => true,
            Touch::Waited => false,
            Touch::Done => {
                self.touch = Touch::Waited;
                true
            }
        }
    }

    fn store(&mut self, rp_id: &str, user: &[u8], name: &str, resident: bool) -> Vec<u8> {
        let random = SystemRandom::new();
        let kind = &signature::ECDSA_P256_SHA256_ASN1_SIGNING;
        let pkcs8 = signature::EcdsaKeyPair::generate_pkcs8(kind, &random).unwrap();
        let mut id = vec![0; 32];
        random.fill(&mut id).unwrap();
        self.stored.push(Stored {
            id: id.clone(),
            rp_id: rp_id.into(),
            user: user.into(),
            name: name.into(),
            resident,
            pair: signature::EcdsaKeyPair::from_pkcs8(kind, pkcs8.as_ref(), &random).unwrap(),
        });
        id
    }

    fn info(&self) -> Vec<u8> {
        let mut options = vec![(text("rk"), Bool(self.keeps)), (text("up"), Bool(true))];
        if self.fingers.is_some() {
            options.push((text("uv"), Bool(true)));
        }
        options.push((text("clientPin"), Bool(self.pin.is_some())));
        let algorithm = Map(vec![
            (text("alg"), Int(-7)),
            (text("type"), text("public-key")),
        ]);
        Map(vec![
            (Int(1), List(vec![text("FIDO_2_0")])),
            (Int(3), Bytes(AAGUID.into())),
            (Int(4), Map(options)),
            (Int(5), Int(1200)),
            (Int(6), List(vec![Int(1)])),
            (Int(7), Int(self.most)),
            (Int(8), Int(128)),
            (Int(9), List(vec![text("nfc"), text("usb")])),
            (Int(10), List(vec![algorithm])),
        ])
        .bytes()
    }

    /// Whether a touch is needed before `request` is answered.
    fn needs_touch(&self, request: &[u8]) -> bool {
        match request[0] {
            1 => true,
            2 => {
                let asked = Cbor::read(&mut &request[1..]);
                asked.at(5).and_then(|o| o.get(&text("up"))) != Some(&Bool(false))
            }
            _ => false,
        }
    }

    /// Checks who asks: the status when it is refused, or whether the owner is known.
    fn verified(
        &mut self,
        hash: &[u8],
        options: Option<&Cbor>,
        proof: Option<&Cbor>,
        always: bool,
    ) -> Result<bool, u8> {
        if let Some(proof) = proof {
            let key = hmac::Key::new(hmac::HMAC_SHA256, &self.token);
            let expected = hmac::sign(&key, hash);
            assert_eq!(options.and_then(|o| o.get(&text("uv"))), None);
            return match proof.data() == &expected.as_ref()[..16] {
                true => Ok(true),
                false => Err(0x33),
            };
        }
        if options.and_then(|o| o.get(&text("uv"))) == Some(&Bool(true)) {
            let fingers = self.fingers.as_mut().expect("no reader on this key");
            self.log.push("finger".into());
            return match fingers.is_empty() || fingers.remove(0) {
                true => Ok(true),
                false => Err(0x3f),
            };
        }
        match self.pin.is_some() && always {
            true => Err(0x36),
            false => Ok(false),
        }
    }

    fn answer(&mut self, request: &[u8]) -> Result<Vec<u8>, u8> {
        let asked = match request.len() {
            1 => Map(Vec::new()),
            _ => Cbor::read(&mut &request[1..]),
        };
        match request[0] {
            1 => self.make(&asked),
            2 => self.sign(&asked),
            4 => Ok(self.info()),
            6 => self.client_pin(&asked),
            8 => Ok(self.next.remove(0)),
            other => panic!("command {other}"),
        }
    }

    fn make(&mut self, asked: &Cbor) -> Result<Vec<u8>, u8> {
        let hash = asked.at(1).unwrap().data();
        if asked.at(8).is_some_and(|proof| proof.data().is_empty()) {
            self.log.push("chosen".into());
            return Err(if self.pin.is_some() { 0x31 } else { 0x35 });
        }
        let options = asked.at(7);
        let verified = self.verified(hash, options, asked.at(8), true)?;
        let Some(Text(rp_id)) = asked.at(2).unwrap().get(&text("id")) else {
            panic!("no rp id")
        };
        let excluded = asked.at(5).map(Cbor::items).unwrap_or_default();
        assert!(excluded.len() as i64 <= self.most, "too many at once");
        if excluded.iter().any(|c| self.has(rp_id, c)) {
            return Err(0x19);
        }
        let resident = options.and_then(|o| o.get(&text("rk"))) == Some(&Bool(true));
        if resident && self.stored.iter().filter(|c| c.resident).count() >= 3 {
            return Err(0x28);
        }
        let user = asked.at(3).unwrap();
        let Some(Text(name)) = user.get(&text("name")) else {
            panic!("no user name")
        };
        let id = self.store(rp_id, user.get(&text("id")).unwrap().data(), name, resident);
        self.log
            .push(format!("made {rp_id} {name} kept={resident}"));
        let pair = &self.stored.last().unwrap().pair;
        let public = pair.public_key().as_ref();
        let mut data = sha256(rp_id.as_bytes());
        data.push(0x41 | u8::from(verified) << 2);
        data.extend([0, 0, 0, 1]);
        data.extend(AAGUID);
        data.extend((id.len() as u16).to_be_bytes());
        data.extend(&id);
        Map(vec![
            (Int(1), Int(2)),
            (Int(3), Int(-7)),
            (Int(-1), Int(1)),
            (Int(-2), Bytes(public[1..33].into())),
            (Int(-3), Bytes(public[33..].into())),
        ])
        .write(&mut data);
        let signed = [data.as_slice(), hash].concat();
        let signature = pair.sign(&SystemRandom::new(), &signed).unwrap();
        let statement = Map(vec![
            (text("alg"), Int(-7)),
            (text("sig"), Bytes(signature.as_ref().into())),
        ]);
        Ok(Map(vec![
            (Int(1), text("packed")),
            (Int(2), Bytes(data)),
            (Int(3), statement),
        ])
        .bytes())
    }

    fn has(&self, rp_id: &str, credential: &Cbor) -> bool {
        let id = credential.get(&text("id")).unwrap().data();
        self.stored.iter().any(|c| c.id == id && c.rp_id == rp_id)
    }

    fn sign(&mut self, asked: &Cbor) -> Result<Vec<u8>, u8> {
        let Some(Text(rp_id)) = asked.at(1) else {
            panic!("no rp id")
        };
        let hash = asked.at(2).unwrap().data();
        let allowed = asked.at(3).map(Cbor::items).unwrap_or_default();
        assert!(allowed.len() as i64 <= self.most, "too many at once");
        let verified = self.verified(hash, asked.at(5), asked.at(6), false)?;
        // The latest first.
        let found: Vec<usize> = (0..self.stored.len())
            .rev()
            .filter(|i| {
                let c = &self.stored[*i];
                let named = allowed
                    .iter()
                    .any(|a| a.get(&text("id")).unwrap().data() == c.id);
                c.rp_id == *rp_id && (named || (allowed.is_empty() && c.resident))
            })
            .collect();
        if found.is_empty() {
            return Err(0x2e);
        }
        let several = found.len() > 1 && allowed.is_empty();
        let mut answers = Vec::new();
        for i in &found {
            let c = &self.stored[*i];
            let mut data = sha256(rp_id.as_bytes());
            data.push(1 | u8::from(verified) << 2);
            data.extend([0, 0, 0, 2]);
            let signed = [data.as_slice(), hash].concat();
            let signature = c.pair.sign(&SystemRandom::new(), &signed).unwrap();
            let mut user = vec![(text("id"), Bytes(c.user.clone()))];
            // Names are told only to who proved to be the owner.
            if several && verified {
                user.push((text("name"), text(&c.name)));
            }
            let mut answer = Vec::new();
            // One the server named by itself may be left out.
            if allowed.len() != 1 {
                let credential = Map(vec![
                    (text("id"), Bytes(c.id.clone())),
                    (text("type"), text("public-key")),
                ]);
                answer.push((Int(1), credential));
            }
            answer.push((Int(2), Bytes(data)));
            answer.push((Int(3), Bytes(signature.as_ref().into())));
            if c.resident {
                answer.push((Int(4), Map(user)));
            }
            if several && answers.is_empty() {
                answer.push((Int(5), Int(found.len() as i64)));
            }
            answers.push(Map(answer).bytes());
            if !several {
                break;
            }
        }
        self.log
            .push(format!("signed {rp_id} of {}", allowed.len()));
        self.next = answers.split_off(1);
        Ok(answers.remove(0))
    }

    fn client_pin(&mut self, asked: &Cbor) -> Result<Vec<u8>, u8> {
        assert_eq!(asked.at(1), Some(&Int(1)));
        let cose = |x: &[u8], y: &[u8]| {
            Map(vec![
                (Int(1), Int(2)),
                (Int(3), Int(-25)),
                (Int(-1), Int(1)),
                (Int(-2), Bytes(x.into())),
                (Int(-3), Bytes(y.into())),
            ])
        };
        match asked.at(2) {
            Some(Int(1)) => Ok(Map(vec![(Int(3), Int(self.tries))]).bytes()),
            Some(Int(2)) => {
                let random = SystemRandom::new();
                let own = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &random)
                    .unwrap();
                let public = own.compute_public_key().unwrap();
                let public = public.as_ref();
                let answer = Map(vec![(Int(1), cose(&public[1..33], &public[33..]))]);
                self.agreement = Some(own);
                Ok(answer.bytes())
            }
            Some(Int(5)) => {
                let theirs = asked.at(3).unwrap();
                let mut point = vec![4];
                point.extend(theirs.at(-2).unwrap().data());
                point.extend(theirs.at(-3).unwrap().data());
                let theirs = agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, point);
                let own = self.agreement.take().unwrap();
                let shared = agreement::agree_ephemeral(own, &theirs, sha256).unwrap();
                let cipher = aes::Aes256::new_from_slice(&shared).unwrap();
                let mut typed: [u8; 16] = asked.at(6).unwrap().data().try_into().unwrap();
                cipher.decrypt_block((&mut typed).into());
                if typed != sha256(self.pin.unwrap().as_bytes())[..16] {
                    self.tries -= 1;
                    self.wrong_in_a_row += 1;
                    self.log.push("wrong PIN".into());
                    return Err(match (self.tries, self.wrong_in_a_row) {
                        (0, _) => 0x32,
                        (_, 3) => 0x34,
                        _ => 0x31,
                    });
                }
                self.tries = 8;
                self.wrong_in_a_row = 0;
                self.log.push("right PIN".into());
                let mut token = self.token;
                let (first, second) = token.split_at_mut(16);
                let first: &mut [u8; 16] = first.try_into().unwrap();
                let second: &mut [u8; 16] = second.try_into().unwrap();
                cipher.encrypt_block(first.into());
                second.iter_mut().zip(first).for_each(|(b, a)| *b ^= *a);
                cipher.encrypt_block(second.into());
                Ok(Map(vec![(Int(2), Bytes(token.into()))]).bytes())
            }
            other => panic!("client PIN {other:?}"),
        }
    }

    /// A key of before passkeys answers these, of which only signing is written here.
    fn old_answer(&mut self, apdu: &[u8]) -> Vec<u8> {
        let status = |code: u16| code.to_be_bytes().to_vec();
        if apdu[1] == 3 {
            return [b"U2F_V2".to_vec(), status(0x9000)].concat();
        }
        assert_eq!(apdu[1], 2, "only signing");
        let body = &apdu[7..];
        let (hash, rest) = body.split_at(32);
        let (rp, rest) = rest.split_at(32);
        let id = &rest[1..1 + usize::from(rest[0])];
        let found = |c: &&Stored| c.id == id && sha256(c.rp_id.as_bytes()) == rp;
        if !self.stored.iter().any(|c| found(&c)) {
            return status(0x6a80);
        }
        // Only asked whether it has it, or not touched yet.
        if apdu[2] == 7 || !self.is_touched() {
            return status(0x6985);
        }
        let c = self.stored.iter().find(found).unwrap();
        let mut answer = vec![1, 0, 0, 0, 3];
        let signed = [rp, &answer, hash].concat();
        let signature = c.pair.sign(&SystemRandom::new(), &signed).unwrap();
        answer.extend(signature.as_ref());
        self.log.push("signed, the old way".into());
        [answer, status(0x9000)].concat()
    }
}

/// The wire to a key: 64-byte packets.
struct Wire {
    key: SharedKey,
    state: Mutex<WireState>,
}

#[derive(Default)]
struct WireState {
    out: VecDeque<[u8; 64]>,
    /// The message coming in: its command, its length, and what came.
    coming: Option<(u8, usize, Vec<u8>)>,
    /// The request that waits for a touch.
    waiting: Option<Vec<u8>>,
}

const CHANNEL: [u8; 4] = [1, 2, 3, 4];

impl WireState {
    fn send(&mut self, channel: [u8; 4], command: u8, data: &[u8]) {
        let mut packet = [0; 64];
        packet[..4].copy_from_slice(&channel);
        packet[4] = command | 0x80;
        packet[5..7].copy_from_slice(&(data.len() as u16).to_be_bytes());
        let first = data.len().min(57);
        packet[7..7 + first].copy_from_slice(&data[..first]);
        self.out.push_back(packet);
        for (i, part) in data[first..].chunks(59).enumerate() {
            let mut packet = [0; 64];
            packet[..4].copy_from_slice(&channel);
            packet[4] = i as u8;
            packet[5..5 + part.len()].copy_from_slice(part);
            self.out.push_back(packet);
        }
    }

    fn reply(&mut self, answer: Result<Vec<u8>, u8>) {
        let data = match answer {
            Ok(data) => [vec![0], data].concat(),
            Err(status) => vec![status],
        };
        self.send(CHANNEL, 0x10, &data);
    }

    fn receive(&mut self, key: &SharedKey, packet: &[u8]) {
        let channel: [u8; 4] = packet[..4].try_into().unwrap();
        if packet[4] & 0x80 == 0 {
            let (_, len, data) = self.coming.as_mut().unwrap();
            data.extend(&packet[5..]);
            data.truncate(*len);
        } else {
            let len = usize::from(u16::from_be_bytes([packet[5], packet[6]]));
            let mut data = packet[7..].to_vec();
            data.truncate(len);
            self.coming = Some((packet[4] & 0x7f, len, data));
        }
        if self
            .coming
            .as_ref()
            .is_some_and(|(_, len, data)| data.len() < *len)
        {
            return;
        }
        let (command, _, data) = self.coming.take().unwrap();
        let mut key = lock(key);
        match command {
            0x06 => {
                let flags = if key.old { 0 } else { 4 };
                let answer = [&data[..8], &CHANNEL, &[2, 1, 0, 0, flags]].concat();
                self.send(channel, 0x06, &answer);
            }
            0x03 => {
                let answer = key.old_answer(&data);
                self.send(CHANNEL, 0x03, &answer);
            }
            0x10 => {
                assert!(self.waiting.is_none(), "asked while it waits");
                if key.needs_touch(&data) {
                    self.waiting = Some(data);
                } else {
                    let answer = key.answer(&data);
                    self.reply(answer);
                }
            }
            0x11 => {
                if self.waiting.take().is_some() {
                    key.log.push("cancelled".into());
                    self.reply(Err(0x2d));
                }
            }
            other => panic!("packet {other:#x}"),
        }
    }

    /// What the key does by itself while something reads.
    fn tick(&mut self, key: &SharedKey) {
        if self.waiting.is_none() || !self.out.is_empty() {
            return;
        }
        let mut key = lock(key);
        if std::mem::take(&mut key.gives_up) {
            self.waiting = None;
            key.log.push("gave up".into());
            self.reply(Err(0x2f));
        } else if key.is_touched() {
            let request = self.waiting.take().unwrap();
            let answer = key.answer(&request);
            self.reply(answer);
        } else {
            // Still waiting for the person.
            self.send(CHANNEL, 0x3b, &[2]);
        }
    }
}

extern "C" fn wire_open(path: *const c_char) -> *mut c_void {
    // SAFETY: the path given to `fido_dev_open`.
    let path = unsafe { CStr::from_ptr(path) }.to_str().unwrap();
    match lock(&KEYS).iter().flatten().find(|(name, _)| name == path) {
        Some((_, Some(key))) => Box::into_raw(Box::new(Wire {
            key: key.clone(),
            state: Mutex::default(),
        }))
        .cast(),
        // One the person may not open.
        _ => std::ptr::null_mut(),
    }
}

extern "C" fn wire_close(wire: *mut c_void) {
    // SAFETY: made by `wire_open`, closed once.
    drop(unsafe { Box::from_raw(wire.cast::<Wire>()) });
}

extern "C" fn wire_read(wire: *mut c_void, to: *mut u8, len: usize, ms: c_int) -> c_int {
    // SAFETY: open; `to` has room for `len`.
    let wire = unsafe { &*wire.cast::<Wire>() };
    assert_eq!(len, 64);
    // No key answers in no time at all.
    if ms == 0 {
        return -1;
    }
    let asked = Instant::now();
    loop {
        {
            let mut state = lock(&wire.state);
            state.tick(&wire.key);
            if let Some(packet) = state.out.pop_front() {
                drop(state);
                // Like a real key, which says it waits ten times a second.
                if packet[4] == 0xbb {
                    std::thread::sleep(Duration::from_millis(20));
                }
                unsafe { std::ptr::copy_nonoverlapping(packet.as_ptr(), to, 64) };
                return 64;
            }
        }
        if ms >= 0 && asked.elapsed() >= Duration::from_millis(ms as u64) {
            return -1;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

extern "C" fn wire_write(wire: *mut c_void, from: *const u8, len: usize) -> c_int {
    // SAFETY: open; `from` holds `len`, a report number and a packet.
    let wire = unsafe { &*wire.cast::<Wire>() };
    let packet = unsafe { std::slice::from_raw_parts(from, len) };
    assert_eq!(len, 65);
    lock(&wire.state).receive(&wire.key, &packet[1..]);
    len as c_int
}

/// A key by its path; without one, it does not open.
type Plugged = (String, Option<SharedKey>);

/// The keys plugged in, in a test.
static KEYS: Mutex<Option<Vec<Plugged>>> = Mutex::new(None);
static PROGRAMS: Mutex<Option<PathBuf>> = Mutex::new(None);

pub(crate) fn keys() -> Option<Vec<String>> {
    let keys = lock(&KEYS);
    Some(
        keys.as_ref()?
            .iter()
            .map(|(path, _)| path.clone())
            .collect(),
    )
}

pub(crate) fn io() -> Option<&'static fido2::Io> {
    static IO: fido2::Io = fido2::Io {
        open: wire_open,
        close: wire_close,
        read: wire_read,
        write: wire_write,
    };
    lock(&KEYS).is_some().then_some(&IO)
}

pub(crate) fn programs() -> Option<PathBuf> {
    lock(&PROGRAMS).clone()
}

// --- the desktop ---

type Log = Arc<Mutex<Vec<String>>>;

struct Notifications {
    log: Log,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Notifications {
    fn get_capabilities(&self) -> Vec<String> {
        vec!["actions".into(), "body".into()]
    }

    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        _app: String,
        _replaces: u32,
        _icon: String,
        title: String,
        body: String,
        actions: Vec<String>,
        _hints: HashMap<String, OwnedValue>,
        _expires: i32,
    ) -> u32 {
        lock(&self.log).push(format!("{title}|{body}|{}", actions.join(",")));
        7
    }

    fn close_notification(&self, id: u32) {
        lock(&self.log).push(format!("close {id}"));
    }
}

/// How the fake portal answers.
#[derive(Clone, Copy, PartialEq)]
enum Portal {
    Accepts,
    Cancelled,
    /// Refuses at once: it cannot name the application.
    Unknown,
    /// Refuses once the person has seen its window.
    Fails,
    Stops,
}

struct Credential {
    log: Log,
    portal: Portal,
}

impl Credential {
    async fn answer(
        &self,
        asked: &str,
        origin: &str,
        options: HashMap<String, OwnedValue>,
        header: &Header<'_>,
        connection: &Connection,
        name: &str,
    ) -> fdo::Result<OwnedObjectPath> {
        let word = |key: &str| String::try_from(options[key].try_clone().unwrap()).unwrap();
        let public_key = word("public_key");
        lock(&self.log).push(format!("{asked} {origin} {public_key}"));
        let sender = header.sender().unwrap().as_str();
        let own = sender.trim_start_matches(':').replace('.', "_");
        let path = format!("{PORTAL_PATH}/request/{own}/{}", word("handle_token"));
        let (code, results) = match self.portal {
            Portal::Accepts => (0u32, HashMap::from([(name, Value::from("the answer"))])),
            Portal::Cancelled => (1, HashMap::new()),
            Portal::Unknown => (2, HashMap::new()),
            Portal::Fails | Portal::Stops => {
                let (stops, connection) = (self.portal == Portal::Stops, connection.clone());
                let (path, sender) = (path.clone(), sender.to_string());
                std::thread::spawn(move || {
                    std::thread::sleep(AT_ONCE + Duration::from_millis(200));
                    async_io::block_on(async {
                        if stops {
                            connection.release_name(PORTAL).await.unwrap();
                            return;
                        }
                        let body = (2u32, HashMap::<&str, Value>::new());
                        connection
                            .emit_signal(Some(sender), path, REQUEST, "Response", &body)
                            .await
                            .unwrap();
                    });
                });
                return Ok(path_of(&format!(
                    "{PORTAL_PATH}/request/{own}/{}",
                    word("handle_token")
                )));
            }
        };
        // Before the call itself is answered, as it may be.
        connection
            .emit_signal(
                Some(sender),
                path.as_str(),
                REQUEST,
                "Response",
                &(code, results),
            )
            .await?;
        Ok(path_of(&path))
    }
}

fn path_of(path: &str) -> OwnedObjectPath {
    OwnedObjectPath::try_from(path).unwrap()
}

#[interface(name = "org.freedesktop.portal.experimental.Credential")]
impl Credential {
    #[allow(clippy::too_many_arguments)]
    async fn create_credential(
        &self,
        parent: String,
        origin: String,
        kind: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> fdo::Result<OwnedObjectPath> {
        assert_eq!((parent.as_str(), kind.as_str()), ("", "publicKey"));
        let name = "registration_response_json";
        self.answer("create", &origin, options, &header, connection, name)
            .await
    }

    async fn get_credential(
        &self,
        parent: String,
        origin: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> fdo::Result<OwnedObjectPath> {
        assert_eq!(parent, "");
        let name = "authentication_response_json";
        self.answer("get", &origin, options, &header, connection, name)
            .await
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }
}

struct World {
    daemon: Child,
    service: Connection,
    log: Log,
    folder: PathBuf,
    _turn: MutexGuard<'static, ()>,
}

impl Drop for World {
    fn drop(&mut self) {
        *lock(&TEST_ADDRESS) = None;
        *lock(&KEYS) = None;
        *lock(&PROGRAMS) = None;
        let _ = std::fs::remove_dir_all(&self.folder);
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

/// Types the answers it is given, one for each time it is run.
const DIALOG: &str = r#"#!/bin/sh
echo "${0##*/} $*" >> "${0%/*}/asked"
answer=$(head -n 1 "${0%/*}/answers")
sed -i 1d "${0%/*}/answers"
case "$answer" in
cancel) exit 1 ;;
wait) sleep 60 ;;
broken) exit 3 ;;
*) echo "$answer" ;;
esac
"#;

/// The same, the way `pinentry` talks.
const PINENTRY: &str = r#"#!/bin/sh
echo "OK Pleased to meet you"
while read -r line; do
echo "${0##*/} $line" >> "${0%/*}/asked"
case "$line" in
GETPIN)
answer=$(head -n 1 "${0%/*}/answers")
sed -i 1d "${0%/*}/answers"
case "$answer" in
cancel) echo "ERR 83886179 Operation cancelled <Pinentry>" ;;
broken) echo "ERR 83886340 No pinentry" ;;
*) echo "D $answer"; echo OK ;;
esac ;;
*) echo OK ;;
esac
done
"#;

impl World {
    fn new(portal: Option<Portal>, keys: &[&SharedKey]) -> World {
        let turn = lock(&TEST_TURN);
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon is needed (package dbus)");
        let mut address = String::new();
        std::io::BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        *lock(&TEST_ADDRESS) = Some(address.trim().to_string());
        let folder = std::env::temp_dir().join(format!("frus-passkeys-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        *lock(&PROGRAMS) = Some(folder.clone());
        let log = Log::default();
        let service = async_io::block_on(async {
            let service = session().await.unwrap();
            let server = service.object_server();
            let notifications = Notifications { log: log.clone() };
            server.at(NOTIFICATIONS_PATH, notifications).await.unwrap();
            service.request_name(NOTIFICATIONS).await.unwrap();
            if let Some(portal) = portal {
                let log = log.clone();
                server
                    .at(PORTAL_PATH, Credential { log, portal })
                    .await
                    .unwrap();
                service.request_name(PORTAL).await.unwrap();
            }
            service
        });
        let world = World {
            daemon,
            service,
            log,
            folder,
            _turn: turn,
        };
        world.plug(keys);
        world
    }

    fn plug(&self, keys: &[&SharedKey]) {
        let keys = keys.iter().enumerate();
        *lock(&KEYS) = Some(
            keys.map(|(i, key)| (format!("key{i}"), Some((*key).clone())))
                .collect(),
        );
    }

    /// Installs the program `name`, which gives `answers`.
    fn program(&self, name: &str, script: &str, answers: &[&str]) {
        std::fs::write(self.folder.join("answers"), answers.join("\n") + "\n").unwrap();
        let path = self.folder.join(name);
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn zenity(&self, answers: &[&str]) {
        self.program("zenity", DIALOG, answers);
    }

    /// What the programs were asked.
    fn asked(&self) -> String {
        std::fs::read_to_string(self.folder.join("asked")).unwrap_or_default()
    }

    fn log(&self) -> Vec<String> {
        lock(&self.log).clone()
    }

    fn until(&self, what: &str, done: impl Fn() -> bool) {
        for _ in 0..500 {
            if done() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("never came: {what}; {:?} {}", self.log(), self.asked());
    }

    fn said(&self, what: &str) {
        self.until(what, || self.log().iter().any(|l| l.contains(what)));
    }

    /// Presses a button of the notification.
    fn press(&self, button: &str) {
        async_io::block_on(self.service.emit_signal(
            None::<&str>,
            NOTIFICATIONS_PATH,
            NOTIFICATIONS,
            "ActionInvoked",
            &(7u32, button),
        ))
        .unwrap();
    }
}

fn key(fake: Fake) -> SharedKey {
    Arc::new(Mutex::new(fake))
}

/// Asks on another thread, as an application's task does.
fn asking(ask: Ask, options: String) -> std::thread::JoinHandle<Answer> {
    std::thread::spawn(move || match ask {
        Ask::Create => wait_for(passkeys::create(&options)),
        Ask::Get => wait_for(passkeys::get(&options)),
    })
}

fn creation(verify: &str, keep: &str, excluded: &[&[u8]], attestation: &str) -> String {
    serde_json::json!({
        "rp": {"id": "example.com", "name": "Example"},
        "user": {"id": "dXNlci0xMjM", "name": "ada@example.com", "displayName": "Ada"},
        "challenge": "Y2hhbGxlbmdlLWJ5dGVz",
        "pubKeyCredParams": [
            {"type": "public-key", "alg": -257},
            {"type": "public-key", "alg": -7},
        ],
        "timeout": 20_000,
        "excludeCredentials": descriptors(excluded),
        "authenticatorSelection": {"residentKey": keep, "userVerification": verify},
        "attestation": attestation,
    })
    .to_string()
}

fn request(verify: &str, allowed: &[&[u8]]) -> String {
    serde_json::json!({
        "challenge": "c2lnbi1pbg",
        "timeout": 20_000,
        "rpId": "example.com",
        "allowCredentials": descriptors(allowed),
        "userVerification": verify,
    })
    .to_string()
}

fn descriptors(ids: &[&[u8]]) -> serde_json::Value {
    ids.iter()
        .map(|id| serde_json::json!({"type": "public-key", "id": crate::base64url::encode(id)}))
        .collect()
}

fn decoded(value: &serde_json::Value) -> Vec<u8> {
    crate::base64url::decode(value.as_str().unwrap()).unwrap()
}

/// What a server does with a registration: the passkey's id, its public key, whether the person
/// was checked, and the attestation's format.
fn registered(answer: Answer) -> (Vec<u8>, Vec<u8>, bool, String) {
    let json: serde_json::Value = serde_json::from_str(&answer.unwrap()).unwrap();
    let response = &json["response"];
    let client: serde_json::Value =
        serde_json::from_slice(&decoded(&response["clientDataJSON"])).unwrap();
    assert_eq!(client["type"], "webauthn.create");
    assert_eq!(client["origin"], "https://example.com");
    assert_eq!(client["challenge"], "Y2hhbGxlbmdlLWJ5dGVz");
    assert_eq!(response["transports"], serde_json::json!(["usb", "nfc"]));
    assert_eq!(json["authenticatorAttachment"], "cross-platform");
    let object = decoded(&response["attestationObject"]);
    let object = Cbor::read(&mut object.as_slice());
    let data = object.get(&text("authData")).unwrap().data();
    assert_eq!(data, decoded(&response["authenticatorData"]));
    assert_eq!(data[..32], sha256(b"example.com"));
    let id = &data[55..55 + usize::from(data[54])];
    assert_eq!(id, decoded(&json["rawId"]));
    let public = Cbor::read(&mut &data[55 + id.len()..]);
    let mut point = vec![4];
    point.extend(public.at(-2).unwrap().data());
    point.extend(public.at(-3).unwrap().data());
    let Some(Text(format)) = object.get(&text("fmt")) else {
        panic!("no format")
    };
    if format != "none" {
        let statement = object.get(&text("attStmt")).unwrap();
        let hash = sha256(&decoded(&response["clientDataJSON"]));
        let signature = statement.get(&text("sig")).unwrap().data();
        verifies(&point, &[data, &hash].concat(), signature);
    }
    (id.into(), point, data[32] & 4 != 0, format.clone())
}

fn verifies(public: &[u8], signed: &[u8], signature: &[u8]) {
    signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_ASN1, public)
        .verify(signed, signature)
        .expect("the server refuses the signature");
}

/// What a server does with a sign-in: checks the signature against the `public` key, and gives
/// the passkey's id, the person's, and whether they were checked.
fn signed_in(answer: Answer, public: &[u8]) -> (Vec<u8>, Option<Vec<u8>>, bool) {
    let json: serde_json::Value = serde_json::from_str(&answer.unwrap()).unwrap();
    let response = &json["response"];
    let client = decoded(&response["clientDataJSON"]);
    let read: serde_json::Value = serde_json::from_slice(&client).unwrap();
    assert_eq!(read["type"], "webauthn.get");
    assert_eq!(read["challenge"], "c2lnbi1pbg");
    let data = decoded(&response["authenticatorData"]);
    assert_eq!(data[..32], sha256(b"example.com"));
    assert_eq!(data[32] & 1, 1, "the person was not there");
    let signed = [data.as_slice(), &sha256(&client)].concat();
    verifies(public, &signed, &decoded(&response["signature"]));
    let user = response.get("userHandle").map(decoded);
    (decoded(&json["rawId"]), user, data[32] & 4 != 0)
}

fn public_of(key: &SharedKey, i: usize) -> Vec<u8> {
    lock(key).stored[i].pair.public_key().as_ref().to_vec()
}

fn failure(answer: Answer) -> String {
    match answer {
        Err(PasskeyError::Failed(why)) => why,
        other => panic!("not a failure: {other:?}"),
    }
}

// --- the system's service ---

#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn the_systems_service_answers() {
    let key = key(Fake::default());
    let world = World::new(Some(Portal::Accepts), &[&key]);
    assert!(async_io::block_on(async {
        credential_portal(&session().await.unwrap()).await.is_some()
    }));
    let options = creation("preferred", "required", &[], "none");
    assert_eq!(
        asking(Ask::Create, options.clone()).join().unwrap(),
        Ok("the answer".into())
    );
    let sign_in = request("preferred", &[]);
    assert_eq!(
        asking(Ask::Get, sign_in.clone()).join().unwrap(),
        Ok("the answer".into())
    );
    // The options pass through as the server wrote them, and no key is asked.
    let expected = [
        format!("create https://example.com {options}"),
        format!("get https://example.com {sign_in}"),
    ];
    assert_eq!(world.log(), expected);
    assert!(lock(&key).log.is_empty());
}

#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn the_systems_service_refuses() {
    for (portal, expected) in [
        (Portal::Cancelled, PasskeyError::Cancelled),
        (
            Portal::Fails,
            PasskeyError::Failed("the system's service refused".into()),
        ),
        (
            Portal::Stops,
            PasskeyError::Failed("the system's service stopped".into()),
        ),
    ] {
        let key = key(Fake::default());
        let _world = World::new(Some(portal), &[&key]);
        let answer = asking(Ask::Create, creation("preferred", "required", &[], "none"));
        assert_eq!(answer.join().unwrap(), Err(expected));
        assert!(lock(&key).log.is_empty(), "the person is not asked twice");
    }
}

/// **A service that cannot name the application** is no reason to leave the person without
/// their key.
#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn a_key_is_asked_when_the_service_does_not_know_the_application() {
    let key = key(Fake::default());
    let _world = World::new(Some(Portal::Unknown), &[&key]);
    let answer = asking(Ask::Create, creation("preferred", "required", &[], "none"));
    registered(answer.join().unwrap());
}

// --- a security key ---

#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn a_key_makes_a_passkey_and_signs_in_with_it() {
    let key = key(Fake::default());
    let world = World::new(None, &[&key]);
    assert!(is_supported());
    let made = asking(Ask::Create, creation("preferred", "required", &[], "none"));
    let (id, public, checked, format) = registered(made.join().unwrap());
    assert!(!checked, "there is no PIN");
    assert_eq!(format, "none", "the make of the key was not asked for");
    let answer = asking(Ask::Get, request("preferred", &[]));
    assert_eq!(
        signed_in(answer.join().unwrap(), &public),
        (id.clone(), Some(b"user-123".to_vec()), false)
    );
    // The server names it: the key may then leave its id out.
    let answer = asking(Ask::Get, request("preferred", &[&id]));
    assert_eq!(signed_in(answer.join().unwrap(), &public).0, id);
    let log = world.log();
    assert_eq!(
        log[..2],
        [
            "Create a passkey for example.com|Touch your security key.|cancel,Cancel",
            "close 7",
        ]
    );
    assert!(log[2].starts_with("Sign in to example.com|"));
}

#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn the_make_of_the_key_is_told_to_a_server_that_asks() {
    let key = key(Fake::default());
    let _world = World::new(None, &[&key]);
    let made = asking(
        Ask::Create,
        creation("preferred", "required", &[], "direct"),
    );
    assert_eq!(registered(made.join().unwrap()).3, "packed");
}

#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn the_pin_is_typed_until_it_is_right() {
    let key = key(Fake {
        pin: Some("12 %4"),
        ..Fake::default()
    });
    let world = World::new(None, &[&key]);
    world.zenity(&["0000", "", "12 %4"]);
    let made = asking(Ask::Create, creation("required", "required", &[], "none"));
    let (_, public, checked, _) = registered(made.join().unwrap());
    assert!(checked);
    assert_eq!(
        lock(&key).log,
        [
            "wrong PIN",
            "right PIN",
            "made example.com ada@example.com kept=true"
        ]
    );
    let asked = world.asked();
    assert!(asked.contains("Wrong PIN. 7 tries left."), "{asked}");
    assert!(asked.contains("A PIN has 4 to 63 characters."), "{asked}");
    assert!(asked.contains("--hide-text"), "{asked}");
    assert!(!asked.contains("0000"), "a PIN on a command line: {asked}");

    world.program("pinentry-gnome3", PINENTRY, &["12 %254"]);
    let answer = asking(Ask::Get, request("required", &[]));
    assert!(signed_in(answer.join().unwrap(), &public).2);
    let asked = world.asked();
    assert!(
        asked.contains("pinentry-gnome3 SETTITLE Sign in to example.com"),
        "{asked}"
    );
}

/// Programs that fail give way to the next; one the person closes does not.
#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn the_pin_is_asked_with_what_the_desktop_has() {
    let key = key(Fake {
        pin: Some("1234"),
        ..Fake::default()
    });
    let world = World::new(None, &[&key]);
    let make = || asking(Ask::Create, creation("required", "required", &[], "none"));
    let none = failure(make().join().unwrap());
    assert!(none.contains("install pinentry"), "{none}");
    world.program("pinentry-qt", PINENTRY, &["broken", "broken", "1234"]);
    world.program("zenity", DIALOG, &[]);
    world.program("kdialog", DIALOG, &["broken", "broken", "1234"]);
    registered(make().join().unwrap());
    let asked = world.asked();
    assert!(asked.contains("kdialog --title"), "{asked}");
    for name in ["pinentry-qt", "zenity"] {
        world.program(
            name,
            if name == "zenity" { DIALOG } else { PINENTRY },
            &["cancel"],
        );
        assert_eq!(make().join().unwrap(), Err(PasskeyError::Cancelled));
        std::fs::remove_file(world.folder.join(name)).unwrap();
    }
    assert_eq!(lock(&key).stored.len(), 1);
}

#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn too_many_wrong_pins_stop() {
    let key = key(Fake {
        pin: Some("1234"),
        ..Fake::default()
    });
    let world = World::new(None, &[&key]);
    world.zenity(&["0", "1", "2", "1234"]);
    let options = || creation("required", "required", &[], "none");
    let why = failure(asking(Ask::Create, options()).join().unwrap());
    assert!(why.contains("put it back"), "{why}");
    // The last one there is.
    {
        let mut key = lock(&key);
        key.tries = 2;
        key.wrong_in_a_row = 0;
    }
    world.zenity(&["0", "1", "1234"]);
    let why = failure(asking(Ask::Create, options()).join().unwrap());
    assert!(why.contains("locked"), "{why}");
    assert!(world
        .asked()
        .contains("One more and the security key locks"));
}

/// The key wants its PIN although the server does not; without any, a server that insists is
/// told so.
#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn the_pin_is_asked_for_only_when_needed() {
    let with = key(Fake {
        pin: Some("1234"),
        ..Fake::default()
    });
    let world = World::new(None, &[&with]);
    world.zenity(&["1234"]);
    let made = asking(
        Ask::Create,
        creation("discouraged", "required", &[], "none"),
    );
    let (_, public, checked, _) = registered(made.join().unwrap());
    assert!(checked);
    // Signing in is let through without: nothing would answer if it were asked.
    let answer = asking(Ask::Get, request("discouraged", &[]));
    assert!(!signed_in(answer.join().unwrap(), &public).2);

    let without = key(Fake::default());
    world.plug(&[&without]);
    let why = failure(asking(Ask::Get, request("required", &[])).join().unwrap());
    assert!(why.contains("has no PIN"), "{why}");
}

#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn a_finger_on_the_key_does_for_the_pin() {
    let key = key(Fake {
        pin: Some("1234"),
        fingers: Some(vec![false, true, false, false, false]),
        ..Fake::default()
    });
    let world = World::new(None, &[&key]);
    let made = asking(Ask::Create, creation("required", "required", &[], "none"));
    let (_, public, checked, _) = registered(made.join().unwrap());
    assert!(checked);
    world.said("Not recognised.");
    // Never recognised: the PIN is asked for.
    world.zenity(&["1234"]);
    let answer = asking(Ask::Get, request("required", &[]));
    assert!(signed_in(answer.join().unwrap(), &public).2);
    assert!(lock(&key).log.contains(&"right PIN".to_string()));
}

#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn it_is_called_off_from_the_notification() {
    let key = key(Fake {
        pin: Some("1234"),
        touch: Touch::Waited,
        ..Fake::default()
    });
    let world = World::new(None, &[&key]);
    // While the PIN is asked for: the window goes too.
    world.zenity(&["wait"]);
    let make = || asking(Ask::Create, creation("required", "required", &[], "none"));
    let making = make();
    world.until("the window", || world.asked().contains("zenity"));
    assert_eq!(make().join().unwrap(), Err(PasskeyError::Busy));
    let pressed = Instant::now();
    world.press("cancel");
    assert_eq!(making.join().unwrap(), Err(PasskeyError::Cancelled));
    assert!(pressed.elapsed() < Duration::from_secs(5));
    // While the key waits for a touch.
    world.zenity(&["1234"]);
    let making = make();
    world.said("Touch your security key.");
    world.press("cancel");
    assert_eq!(making.join().unwrap(), Err(PasskeyError::Cancelled));
    assert_eq!(lock(&key).log, ["right PIN", "cancelled"]);
    assert_eq!(world.log().last().unwrap(), "close 7");
    // While there is no key.
    world.plug(&[]);
    let making = make();
    world.said("Insert your security key.");
    world.press("cancel");
    assert_eq!(making.join().unwrap(), Err(PasskeyError::Cancelled));
}

#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn nobody_comes() {
    let key = key(Fake {
        touch: Touch::Waited,
        ..Fake::default()
    });
    let world = World::new(None, &[&key]);
    let options = creation("preferred", "required", &[], "none").replace("20000", "700");
    let asked = Instant::now();
    let answer = asking(Ask::Create, options.clone()).join().unwrap();
    assert_eq!(answer, Err(PasskeyError::Cancelled));
    assert!((700..5_000).contains(&(asked.elapsed().as_millis() as u64)));
    world.plug(&[]);
    let answer = asking(Ask::Create, options).join().unwrap();
    assert_eq!(answer, Err(PasskeyError::Cancelled));
}

/// A key waits for less long than a server does: it is asked again.
#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn a_key_that_gives_up_is_asked_again() {
    let key = key(Fake {
        gives_up: true,
        ..Fake::default()
    });
    let _world = World::new(None, &[&key]);
    let made = asking(Ask::Create, creation("preferred", "required", &[], "none"));
    registered(made.join().unwrap());
    assert_eq!(lock(&key).log[0], "gave up");
}

#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn a_key_put_in_late_is_used() {
    let key = key(Fake::default());
    let world = World::new(None, &[]);
    let made = asking(Ask::Create, creation("preferred", "required", &[], "none"));
    world.said("Insert your security key.");
    world.plug(&[&key]);
    registered(made.join().unwrap());
}

#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn the_key_touched_is_the_one_used() {
    let waited = || {
        key(Fake {
            touch: Touch::Waited,
            ..Fake::default()
        })
    };
    let (first, second) = (waited(), waited());
    let world = World::new(None, &[&first, &second]);
    let making = asking(Ask::Create, creation("preferred", "required", &[], "none"));
    world.said("Touch the security key you want to use.");
    lock(&second).touch = Touch::Done;
    world.said("|Touch your security key.|");
    lock(&second).touch = Touch::Done;
    registered(making.join().unwrap());
    assert_eq!(lock(&first).log, ["cancelled"]);
    assert!(lock(&second).log[1].starts_with("made example.com"));
}

#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn a_key_that_does_not_open_says_why() {
    let _world = World::new(None, &[]);
    *lock(&KEYS) = Some(vec![("locked".into(), None)]);
    let why = failure(asking(Ask::Get, request("preferred", &[])).join().unwrap());
    assert!(why.contains("udev"), "{why}");
}

#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn the_account_is_chosen() {
    let key = key(Fake {
        pin: Some("1234"),
        ..Fake::default()
    });
    lock(&key).store("example.com", b"ada", "ada", true);
    lock(&key).store("example.com", b"bob", "--bob", true);
    lock(&key).store("elsewhere.com", b"eve", "eve", true);
    let world = World::new(None, &[&key]);
    // The latest comes first.
    world.zenity(&["1234", "ada"]);
    let answer = asking(Ask::Get, request("required", &[]));
    let (_, user, _) = signed_in(answer.join().unwrap(), &public_of(&key, 0));
    assert_eq!(user, Some(b"ada".to_vec()));
    let asked = world.asked();
    assert!(asked.contains("--hide-header -- --bob ada\n"), "{asked}");
    // Without a program for it, the notification has the buttons.
    std::fs::remove_file(world.folder.join("zenity")).unwrap();
    world.program("pinentry", PINENTRY, &["1234"]);
    let answer = asking(Ask::Get, request("required", &[]));
    world.said("Choose an account.|0,--bob,1,ada,cancel,Cancel");
    world.press("0");
    let (_, user, _) = signed_in(answer.join().unwrap(), &public_of(&key, 1));
    assert_eq!(user, Some(b"bob".to_vec()));
}

#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn a_key_without_the_passkey_says_so() {
    let key = key(Fake::default());
    let _world = World::new(None, &[&key]);
    for allowed in [&[][..], &[&[1u8, 2, 3][..]][..]] {
        let answer = asking(Ask::Get, request("preferred", allowed));
        assert_eq!(answer.join().unwrap(), Err(PasskeyError::NoCredential));
    }
}

/// The server names more passkeys than the key takes at once.
#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn long_lists_are_given_in_parts() {
    let key = key(Fake {
        most: 2,
        ..Fake::default()
    });
    let own = lock(&key).store("example.com", b"ada", "ada", false);
    let _world = World::new(None, &[&key]);
    let others: Vec<Vec<u8>> = (0..4u8).map(|i| vec![i; 16]).collect();
    let mut ids: Vec<&[u8]> = others.iter().map(Vec::as_slice).collect();
    let made = asking(Ask::Create, creation("preferred", "required", &ids, "none"));
    registered(made.join().unwrap());
    let answer = asking(Ask::Get, request("preferred", &ids));
    assert_eq!(answer.join().unwrap(), Err(PasskeyError::NoCredential));
    ids.push(&own);
    let answer = asking(Ask::Get, request("preferred", &ids));
    assert_eq!(
        signed_in(answer.join().unwrap(), &public_of(&key, 0)).0,
        own
    );
    let made = asking(Ask::Create, creation("preferred", "required", &ids, "none"));
    assert_eq!(made.join().unwrap(), Err(PasskeyError::AlreadyRegistered));
}

/// A full key still makes a passkey the server will name, unless it must be kept.
#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn a_full_key_keeps_none() {
    let key = key(Fake::default());
    for i in 0..3u8 {
        lock(&key).store("elsewhere.com", &[i], "someone", true);
    }
    let _world = World::new(None, &[&key]);
    let made = asking(Ask::Create, creation("preferred", "preferred", &[], "none"));
    registered(made.join().unwrap());
    assert!(lock(&key).log[0].ends_with("kept=false"));
    let made = asking(Ask::Create, creation("preferred", "required", &[], "none"));
    let why = failure(made.join().unwrap());
    assert!(why.contains("no room"), "{why}");
}

/// A key of before passkeys signs for a passkey the server names. It answers at once that it
/// was not touched, so it is asked until it is.
#[test]
#[ignore = "needs dbus-daemon and libfido2"]
fn an_older_key_signs_too() {
    let key = key(Fake {
        old: true,
        touch: Touch::Waited,
        ..Fake::default()
    });
    let id = lock(&key).store("example.com", b"ada", "ada", false);
    let world = World::new(None, &[&key]);
    let answer = asking(Ask::Get, request("preferred", &[&id]));
    world.said("Touch your security key.");
    std::thread::sleep(SLICE + Duration::from_millis(500));
    lock(&key).touch = Touch::Done;
    let (signed, user, _) = signed_in(answer.join().unwrap(), &public_of(&key, 0));
    assert_eq!((signed, user), (id.clone(), None));
    let answer = asking(Ask::Get, request("preferred", &[&id]));
    world.until("the second question", || {
        world.log().iter().filter(|l| l.contains("Touch")).count() == 2
    });
    world.press("cancel");
    assert_eq!(answer.join().unwrap(), Err(PasskeyError::Cancelled));
    let made = asking(Ask::Create, creation("preferred", "required", &[], "none"));
    let why = failure(made.join().unwrap());
    assert!(why.contains("cannot keep"), "{why}");
}

#[test]
fn how_the_person_is_checked() {
    use Verify::{Discouraged, Preferred, Required};
    for (wanted, reader, pin, expected) in [
        (Required, true, true, Some(By::Reader)),
        (Required, false, true, Some(By::Pin)),
        (Required, false, false, None),
        (Preferred, false, true, Some(By::Pin)),
        (Preferred, false, false, Some(By::Nothing)),
        (Discouraged, true, true, Some(By::Nothing)),
    ] {
        assert_eq!(proof(wanted, reader, pin), expected);
    }
}

#[test]
fn the_computer_itself_keeps_no_passkey() {
    if fido2::api().is_none() {
        return;
    }
    let options = CreationOptions::parse(&creation("preferred", "required", &[], "none").replace(
        "\"residentKey\"",
        "\"authenticatorAttachment\":\"platform\",\"residentKey\"",
    ))
    .unwrap();
    assert_eq!(make(options, "example.com"), Err(PasskeyError::Unsupported));
}
