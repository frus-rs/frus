// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The owner's check on Linux against a polkit, a fingerprint reader and a notification server
//! made for the tests, on a bus of their own: nothing of the machine's is asked. They need
//! `dbus-daemon`, so they are ignored where it may be missing, and run by CI on Linux:
//! `cargo test -p frus-shell --lib -- --ignored owner_`.

use std::io::BufRead;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use zbus5::object_server::SignalEmitter;
use zbus5::zvariant::{ObjectPath, OwnedValue};
// The macros write paths into a crate of this name.
use zbus5 as zbus;
use zbus5::{fdo, interface};

use super::*;
use crate::local_auth;

static ADDRESS: Mutex<Option<String>> = Mutex::new(None);
static TURN: Mutex<()> = Mutex::new(());

pub(super) fn address() -> Option<String> {
    lock(&ADDRESS).clone()
}

type Log = Arc<Mutex<Vec<String>>>;

/// How the fake polkit answers.
#[derive(Clone, Copy, PartialEq)]
enum Polkit {
    Missing,
    /// Our action's file is not installed.
    Unknown,
    /// Lets the caller through without a question, as it does for root.
    LetsThrough,
    Accepts,
    Refuses,
    Dismissed,
    NoAgent,
    /// The dialog stays until it is called off.
    Waits,
}

struct Authority {
    log: Log,
    polkit: Polkit,
    called_off: Arc<Stop>,
}

type Subject = (String, HashMap<String, OwnedValue>);
type Decision = (bool, bool, HashMap<String, String>);

#[interface(name = "org.freedesktop.PolicyKit1.Authority")]
impl Authority {
    async fn check_authorization(
        &self,
        subject: Subject,
        action: String,
        details: HashMap<String, String>,
        flags: u32,
        id: String,
    ) -> fdo::Result<(Decision,)> {
        assert_eq!(subject.0, "system-bus-name");
        assert!(subject.1.contains_key("name"));
        // An ordinary program is refused when it passes any.
        assert!(details.is_empty());
        let answer = |authorized, challenge| Ok(((authorized, challenge, HashMap::new()),));
        if self.polkit == Polkit::Unknown {
            return Err(fdo::Error::Failed(format!(
                "Action {action} is not registered"
            )));
        }
        if self.polkit == Polkit::LetsThrough {
            return answer(true, false);
        }
        if flags == 0 {
            return answer(false, true);
        }
        lock(&self.log).push(format!("dialog {action} {id}"));
        match self.polkit {
            Polkit::Accepts => answer(true, false),
            Polkit::Refuses => answer(false, false),
            Polkit::Dismissed => {
                let details = HashMap::from([("polkit.dismissed".into(), "true".into())]);
                Ok(((false, false, details),))
            }
            Polkit::NoAgent => answer(false, true),
            _ => {
                self.called_off.stopped().await;
                answer(false, false)
            }
        }
    }

    fn cancel_check_authorization(&self, id: String) {
        lock(&self.log).push(format!("cancel {id}"));
        self.called_off.stop();
    }
}

#[derive(Debug, zbus5::DBusError)]
#[zbus(prefix = "net.reactivated.Fprint.Error")]
enum FprintError {
    #[zbus(error)]
    ZBus(zbus5::Error),
    NoSuchDevice(String),
    NoEnrolledPrints(String),
    AlreadyInUse(String),
}

struct Manager {
    there: bool,
}

#[interface(name = "net.reactivated.Fprint.Manager")]
impl Manager {
    fn get_default_device(&self) -> Result<ObjectPath<'static>, FprintError> {
        if self.there {
            Ok(ObjectPath::from_static_str_unchecked(READER_PATH))
        } else {
            Err(FprintError::NoSuchDevice("No devices available".into()))
        }
    }
}

const READER_PATH: &str = "/net/reactivated/Fprint/Device/0";

struct Reader {
    log: Log,
    enrolled: bool,
    busy: bool,
    /// What each `VerifyStart` reads, in turn; nothing is a finger that never comes.
    fingers: Vec<Vec<&'static str>>,
    reading: bool,
}

#[interface(name = "net.reactivated.Fprint.Device")]
impl Reader {
    fn list_enrolled_fingers(&self, user: String) -> Result<Vec<String>, FprintError> {
        assert_eq!(user, "");
        if self.enrolled {
            Ok(vec!["right-index-finger".into()])
        } else {
            Err(FprintError::NoEnrolledPrints("none".into()))
        }
    }

    fn claim(&self, _user: String) -> Result<(), FprintError> {
        if self.busy {
            return Err(FprintError::AlreadyInUse("busy".into()));
        }
        lock(&self.log).push("claim".into());
        Ok(())
    }

    fn release(&self) {
        lock(&self.log).push("release".into());
    }

    async fn verify_start(
        &mut self,
        finger: String,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> Result<(), FprintError> {
        assert_eq!(finger, "any");
        if std::mem::replace(&mut self.reading, true) {
            return Err(FprintError::AlreadyInUse("already verifying".into()));
        }
        lock(&self.log).push("read".into());
        if !self.fingers.is_empty() {
            for result in self.fingers.remove(0) {
                let done = matches!(result, "verify-match" | "verify-no-match");
                Self::verify_status(&emitter, result, done).await?;
            }
        }
        Ok(())
    }

    fn verify_stop(&mut self) {
        self.reading = false;
        lock(&self.log).push("stop".into());
    }

    #[zbus(signal)]
    async fn verify_status(
        emitter: &SignalEmitter<'_>,
        result: &str,
        done: bool,
    ) -> zbus5::Result<()>;
}

struct Notifications {
    log: Log,
    last: AtomicU32,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Notifications {
    fn get_capabilities(&self) -> Vec<String> {
        vec!["actions".into(), "body".into(), "body-markup".into()]
    }

    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        _app: String,
        replaces: u32,
        _icon: String,
        title: String,
        body: String,
        actions: Vec<String>,
        _hints: HashMap<String, OwnedValue>,
        _expires: i32,
    ) -> u32 {
        lock(&self.log).push(format!("say {title}|{body}|{}", actions[1]));
        if replaces != 0 {
            assert_eq!(replaces, self.last.load(Ordering::Relaxed));
            return replaces;
        }
        self.last.store(7, Ordering::Relaxed);
        7
    }

    fn close_notification(&self, id: u32) {
        lock(&self.log).push(format!("close {id}"));
    }
}

/// What a test starts from.
struct Setup {
    polkit: Polkit,
    reader: bool,
    enrolled: bool,
    busy: bool,
    fingers: Vec<Vec<&'static str>>,
    notifications: bool,
}

impl Default for Setup {
    fn default() -> Setup {
        Setup {
            polkit: Polkit::Missing,
            reader: true,
            enrolled: true,
            busy: false,
            fingers: Vec::new(),
            notifications: true,
        }
    }
}

struct World {
    daemon: Child,
    service: Connection,
    log: Log,
    _turn: MutexGuard<'static, ()>,
}

impl Drop for World {
    fn drop(&mut self) {
        *lock(&ADDRESS) = None;
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

impl World {
    fn new(setup: Setup) -> World {
        let turn = lock(&TURN);
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon is needed (package dbus)");
        let mut address = String::new();
        std::io::BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        *lock(&ADDRESS) = Some(address.trim().to_string());
        let log = Log::default();
        let service = async_io::block_on(async {
            let service = system().await.unwrap();
            let server = service.object_server();
            let authority = Authority {
                log: log.clone(),
                polkit: setup.polkit,
                called_off: Arc::default(),
            };
            server.at(POLKIT_PATH, authority).await.unwrap();
            let manager = Manager {
                there: setup.reader,
            };
            server.at(FPRINT_PATH, manager).await.unwrap();
            let reader = Reader {
                log: log.clone(),
                enrolled: setup.enrolled,
                busy: setup.busy,
                fingers: setup.fingers,
                reading: false,
            };
            server.at(READER_PATH, reader).await.unwrap();
            let notifications = Notifications {
                log: log.clone(),
                last: AtomicU32::new(0),
            };
            server.at(NOTIFICATIONS_PATH, notifications).await.unwrap();
            if setup.polkit != Polkit::Missing {
                service.request_name(POLKIT).await.unwrap();
            }
            service.request_name(FPRINT).await.unwrap();
            if setup.notifications {
                service.request_name(NOTIFICATIONS).await.unwrap();
            }
            service
        });
        World {
            daemon,
            service,
            log,
            _turn: turn,
        }
    }

    fn log(&self) -> Vec<String> {
        lock(&self.log).clone()
    }

    fn wait(&self, what: &str) {
        for _ in 0..200 {
            if self.log().iter().any(|l| l.starts_with(what)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("never came: {what}; {:?}", self.log());
    }

    /// Sends `VerifyStatus` as the reader does, from `client`.
    fn verified(&self, client: &Connection) {
        let body = ("verify-match", true);
        async_io::block_on(client.emit_signal(
            None::<&str>,
            READER_PATH,
            READER,
            "VerifyStatus",
            &body,
        ))
        .unwrap();
    }
}

/// Runs a check on another thread, as an application's task does.
fn check(request: LocalAuth) -> std::thread::JoinHandle<Result<(), LocalAuthError>> {
    std::thread::spawn(move || async_io::block_on(request.authenticate()))
}

fn answer(request: LocalAuth) -> Result<(), LocalAuthError> {
    check(request).join().unwrap()
}

#[test]
#[ignore = "needs dbus-daemon"]
fn owner_polkit_asks_with_the_desktops_dialog() {
    for (polkit, expected) in [
        (Polkit::Accepts, Ok(())),
        (Polkit::Refuses, Err(LocalAuthError::LockedOut)),
        (Polkit::Dismissed, Err(LocalAuthError::Cancelled)),
        (Polkit::NoAgent, Err(LocalAuthError::NotAvailable)),
    ] {
        let world = World::new(Setup {
            polkit,
            reader: false,
            ..Setup::default()
        });
        assert!(async_io::block_on(local_auth::is_device_supported()));
        assert_eq!(
            async_io::block_on(local_auth::availability()),
            Availability::NoHardware
        );
        assert_eq!(answer(LocalAuth::new("Pay")), expected);
        let dialog = format!("dialog {} frus-local-auth", own_action());
        assert_eq!(world.log(), [dialog]);
    }
}

#[test]
#[ignore = "needs dbus-daemon"]
fn owner_polkit_dialog_is_called_off() {
    let world = World::new(Setup {
        polkit: Polkit::Waits,
        ..Setup::default()
    });
    let check = check(LocalAuth::new("Pay"));
    world.wait("dialog");
    assert_eq!(
        async_io::block_on(LocalAuth::new("Again").authenticate()),
        Err(LocalAuthError::Busy)
    );
    assert!(local_auth::stop_authentication());
    assert_eq!(check.join().unwrap(), Err(LocalAuthError::Cancelled));
    world.wait("cancel frus-local-auth");
    assert!(!local_auth::stop_authentication());
}

/// **A caller that stops waiting leaves the place free**, once the dialog is closed.
#[test]
#[ignore = "needs dbus-daemon"]
fn owner_check_nobody_waits_for_ends() {
    let world = World::new(Setup {
        polkit: Polkit::Waits,
        ..Setup::default()
    });
    async_io::block_on(futures_lite::future::or(
        async { drop(LocalAuth::new("Pay").authenticate().await) },
        async {
            async_io::Timer::after(Duration::from_millis(500)).await;
        },
    ));
    world.wait("dialog");
    assert!(local_auth::stop_authentication());
    world.wait("cancel");
    for _ in 0..100 {
        if !local_auth::IN_PROGRESS.load(Ordering::Acquire) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("still busy");
}

/// **Being let through without a question is no check**: the reader is asked instead.
#[test]
#[ignore = "needs dbus-daemon"]
fn owner_polkit_without_a_question_is_not_trusted() {
    for polkit in [Polkit::LetsThrough, Polkit::Unknown, Polkit::Missing] {
        let world = World::new(Setup {
            polkit,
            fingers: vec![vec!["verify-match"]],
            ..Setup::default()
        });
        assert_eq!(answer(LocalAuth::new("Pay")), Ok(()));
        world.wait("read");
        drop(world);
        let _world = World::new(Setup {
            polkit,
            reader: false,
            ..Setup::default()
        });
        assert!(!async_io::block_on(local_auth::is_device_supported()));
        assert_eq!(
            answer(LocalAuth::new("Pay")),
            Err(LocalAuthError::NotAvailable)
        );
    }
}

#[test]
#[ignore = "needs dbus-daemon"]
fn owner_finger_is_read_with_a_notification() {
    let world = World::new(Setup {
        // Even where the password could be asked.
        polkit: Polkit::Accepts,
        fingers: vec![
            vec!["verify-retry-scan", "verify-no-match"],
            vec!["verify-match"],
        ],
        ..Setup::default()
    });
    assert_eq!(
        async_io::block_on(local_auth::available_biometrics()),
        [BiometricKind::Fingerprint]
    );
    let request = LocalAuth::new("Pay <42 €>")
        .title("The bank")
        .subtitle("To Ada")
        .cancel_label("Not now")
        .biometric_only(true);
    assert_eq!(answer(request), Ok(()));
    let said = |hint: &str| format!("say The bank|To Ada\nPay &lt;42 €&gt;\n{hint}|Not now");
    assert_eq!(
        world.log(),
        [
            "claim".to_string(),
            said("Touch the fingerprint reader."),
            "read".into(),
            said("Not read. Touch the fingerprint reader again."),
            "stop".into(),
            said("Not recognised. Touch the fingerprint reader again."),
            "read".into(),
            "stop".into(),
            "release".into(),
            "close 7".into(),
        ]
    );
}

#[test]
#[ignore = "needs dbus-daemon"]
fn owner_finger_that_never_matches_or_cannot_be_read() {
    let world = World::new(Setup {
        fingers: vec![vec!["verify-no-match"]; 5],
        ..Setup::default()
    });
    assert_eq!(
        answer(LocalAuth::new("Pay")),
        Err(LocalAuthError::LockedOut)
    );
    let log = world.log();
    assert_eq!(log.iter().filter(|l| *l == "read").count(), TRIES);
    assert!(log.contains(&"release".to_string()));
    drop(world);

    for (setup, available, expected) in [
        (
            Setup {
                enrolled: false,
                ..Setup::default()
            },
            Availability::NotEnrolled,
            LocalAuthError::NotEnrolled,
        ),
        (
            Setup {
                busy: true,
                ..Setup::default()
            },
            Availability::Available,
            LocalAuthError::NotAvailable,
        ),
        (
            Setup {
                fingers: vec![vec!["verify-disconnected"]],
                ..Setup::default()
            },
            Availability::Available,
            LocalAuthError::NotAvailable,
        ),
        // Nobody would know what the finger is for.
        (
            Setup {
                fingers: vec![vec!["verify-match"]],
                notifications: false,
                ..Setup::default()
            },
            Availability::Available,
            LocalAuthError::NotAvailable,
        ),
    ] {
        let _world = World::new(setup);
        assert_eq!(async_io::block_on(local_auth::availability()), available);
        assert_eq!(answer(LocalAuth::new("Pay")), Err(expected));
    }
}

#[test]
#[ignore = "needs dbus-daemon"]
fn owner_finger_is_called_off() {
    // By the application, by the notification's button, by closing it.
    for how in ["stop", "ActionInvoked", "NotificationClosed"] {
        let world = World::new(Setup::default());
        let check = check(LocalAuth::new("Pay"));
        world.wait("read");
        let say = |member: &str, id: u32| {
            let send = async {
                let (path, name) = (NOTIFICATIONS_PATH, NOTIFICATIONS);
                let service = &world.service;
                if member == "ActionInvoked" {
                    let body = (id, "cancel");
                    service
                        .emit_signal(None::<&str>, path, name, member, &body)
                        .await
                } else {
                    let body = (id, 2u32);
                    service
                        .emit_signal(None::<&str>, path, name, member, &body)
                        .await
                }
            };
            async_io::block_on(send).unwrap();
        };
        if how == "stop" {
            assert!(local_auth::stop_authentication());
        } else {
            // Another application's notification changes nothing.
            say(how, 3);
            std::thread::sleep(Duration::from_millis(100));
            assert!(!check.is_finished(), "{how}");
            say(how, 7);
        }
        assert_eq!(check.join().unwrap(), Err(LocalAuthError::Cancelled));
        let log = world.log();
        assert_eq!(log[log.len() - 3..], ["stop", "release", "close 7"]);
    }
}

/// **A stranger's word does not recognise a finger**: only the reader's own service is heard.
#[test]
#[ignore = "needs dbus-daemon"]
fn owner_finger_is_not_recognised_by_a_stranger() {
    let world = World::new(Setup::default());
    let check = check(LocalAuth::new("Pay"));
    world.wait("read");
    let stranger = async_io::block_on(system()).unwrap();
    world.verified(&stranger);
    // Straight to the application, past what it asked the bus to hear.
    let names: Vec<String> = async_io::block_on(async {
        let reply = stranger.call_method(Some(BUS), "/", Some(BUS), "ListNames", &());
        reply.await.unwrap().body().deserialize().unwrap()
    });
    for name in names.iter().filter(|n| n.starts_with(':')) {
        let body = ("verify-match", true);
        async_io::block_on(stranger.emit_signal(
            Some(name.as_str()),
            READER_PATH,
            READER,
            "VerifyStatus",
            &body,
        ))
        .unwrap();
    }
    std::thread::sleep(Duration::from_millis(300));
    assert!(!check.is_finished());
    world.verified(&world.service);
    assert_eq!(check.join().unwrap(), Ok(()));
}

#[test]
fn the_action_is_named_after_the_program() {
    assert_eq!(action("My_App"), "dev.frus.my-app.check-owner");
    assert_eq!(action("notes2.beta"), "dev.frus.notes2.beta.check-owner");
}

#[test]
fn every_reading_has_a_meaning() {
    assert_eq!(finger("verify-match"), Finger::Match);
    assert_eq!(finger("verify-no-match"), Finger::NoMatch);
    assert!(matches!(finger("verify-too-fast"), Finger::Again(_)));
    assert_eq!(finger("verify-disconnected"), Finger::Gone);
    assert_eq!(finger("verify-unknown-error"), Finger::Failed);
    assert_eq!(finger("anything else"), Finger::Failed);
}
