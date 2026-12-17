// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **Bluetooth Low Energy on Android** (milestone 941), through `FrusBle` in the bundled dex.
//!
//! Scans and connections are numbered here; `FrusBle` answers with those numbers from the
//! system's Bluetooth threads, and the answers go to the [`Feed`]s registered under them. A
//! scan's results come with their raw advertising data, read by
//! [`crate::ble::from_advertising_data`]. GATT operations are queued on the Java side: Android
//! refuses a second while one is under way.
//!
//! The permissions are asked for on first use: from Android 12, `BLUETOOTH_SCAN` and
//! `BLUETOOTH_CONNECT`; before, the precise location to scan (and the location switched on, or
//! Android delivers no result).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock};

use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JString, JValue};
use jni::sys::{jboolean, jint, jlong};
use jni::{JNIEnv, JavaVM};

use crate::ble::{
    self, Advertisement, Availability, BleError, DeviceId, Feed, ScanFilter, Service, Uuid,
};
use crate::PermissionStatus;

/// A scan hears every device until it is dropped.
pub(crate) const ONE_DEVICE_PER_SCAN: bool = false;

struct Handle {
    vm: JavaVM,
    class: GlobalRef,
    activity: GlobalRef,
}

// SAFETY: JavaVM and the GlobalRefs are shareable across threads, per the JNI contract.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

static HANDLE: OnceLock<Handle> = OnceLock::new();

/// Scans, connections and operations share one numbering; 0 means "nobody waits".
static NEXT: AtomicI64 = AtomicI64::new(1);

fn next_id() -> i64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

static SCANS: LazyLock<Mutex<HashMap<i64, Arc<Feed<Advertisement>>>>> =
    LazyLock::new(Default::default);
static LINKS: LazyLock<Mutex<HashMap<i64, Arc<Link>>>> = LazyLock::new(Default::default);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn clear_exception(env: &mut JNIEnv) {
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
}

/// Loads `FrusBle` from the bundled dex and wires its natives. A failure costs only Bluetooth.
pub(crate) fn install(env: &mut JNIEnv, loader: &JObject, activity: &JObject) {
    let loaded = (|| -> Result<GlobalRef, jni::errors::Error> {
        let name = env.new_string("dev.frus.input.FrusBle")?;
        let class = env
            .call_method(
                loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&name)],
            )?
            .l()?;
        let class: JClass = class.into();
        env.register_native_methods(
            &class,
            &[
                jni::NativeMethod {
                    name: "nativeAdvertisement".into(),
                    sig: "(JLjava/lang/String;Ljava/lang/String;I[B)V".into(),
                    fn_ptr: native_advertisement as *mut _,
                },
                jni::NativeMethod {
                    name: "nativeScanFailed".into(),
                    sig: "(JI)V".into(),
                    fn_ptr: native_scan_failed as *mut _,
                },
                jni::NativeMethod {
                    name: "nativeConnection".into(),
                    sig: "(JII)V".into(),
                    fn_ptr: native_connection as *mut _,
                },
                jni::NativeMethod {
                    name: "nativeDone".into(),
                    sig: "(JJII[B)V".into(),
                    fn_ptr: native_done as *mut _,
                },
                jni::NativeMethod {
                    name: "nativeChanged".into(),
                    sig: "(JLjava/lang/String;Ljava/lang/String;[B)V".into(),
                    fn_ptr: native_changed as *mut _,
                },
            ],
        )?;
        env.new_global_ref(&class)
    })();
    let class = match loaded {
        Ok(class) => class,
        Err(err) => {
            clear_exception(env);
            log::warn!("Bluetooth unavailable ({err})");
            return;
        }
    };
    let (Ok(vm), Ok(activity)) = (env.get_java_vm(), env.new_global_ref(activity)) else {
        clear_exception(env);
        return;
    };
    let _ = HANDLE.set(Handle {
        vm,
        class,
        activity,
    });
}

/// Calls `FrusBle` with the activity, on the calling thread.
fn call<T>(
    work: impl FnOnce(&mut JNIEnv, &JClass, &JObject) -> Result<T, jni::errors::Error>,
) -> Option<T> {
    let handle = HANDLE.get()?;
    let mut env = handle.vm.attach_current_thread_permanently().ok()?;
    let class: &JClass = handle.class.as_obj().into();
    let result = work(&mut env, class, handle.activity.as_obj());
    if let Err(err) = &result {
        clear_exception(&mut env);
        log::warn!("Bluetooth: {err}");
    }
    result.ok()
}

pub(crate) fn availability() -> Availability {
    let state = call(|env, class, activity| {
        env.call_static_method(
            class,
            "state",
            "(Landroid/app/Activity;)I",
            &[JValue::Object(activity)],
        )?
        .i()
    });
    match state {
        Some(1) => Availability::Enabled,
        Some(0) => Availability::Disabled,
        Some(-3) => {
            log::warn!(
                "Bluetooth is refused: the application's manifest does not name \
                 android.permission.BLUETOOTH (declare `bluetooth` in \
                 [package.metadata.frus.permissions])"
            );
            Availability::Unsupported
        }
        _ => Availability::Unsupported,
    }
}

fn ready() -> Result<(), BleError> {
    match availability() {
        Availability::Enabled => Ok(()),
        Availability::Disabled => Err(BleError::Disabled),
        _ => Err(BleError::Unsupported),
    }
}

/// What scanning needs asked: from Android 12 its own two permissions, before the location.
const SCAN_31: &[&str] = &[
    "android.permission.BLUETOOTH_SCAN",
    "android.permission.BLUETOOTH_CONNECT",
];
const SCAN_OLD: &[&str] = &["android.permission.ACCESS_FINE_LOCATION"];
/// Connecting from Android 12; before, `BLUETOOTH` is granted on install.
const CONNECT_31: &[&str] = &["android.permission.BLUETOOTH_CONNECT"];

/// Asks for `names` if needed, blocking: never on the interface's thread.
fn allowed(names: &'static [&'static str]) -> Result<(), BleError> {
    match crate::android_permission::ask_every(names, "Bluetooth") {
        PermissionStatus::Granted => Ok(()),
        _ => Err(BleError::PermissionDenied),
    }
}

/// What keeps a scan going; dropped, it stops.
pub(crate) struct Scanning {
    id: i64,
}

impl Drop for Scanning {
    fn drop(&mut self) {
        lock(&SCANS).remove(&self.id);
        let id = self.id;
        call(|env, class, activity| {
            env.call_static_method(
                class,
                "stopScan",
                "(Landroid/app/Activity;J)V",
                &[JValue::Object(activity), JValue::Long(id)],
            )?
            .v()
        });
    }
}

pub(crate) fn scan(
    filter: &ScanFilter,
    feed: Arc<Feed<Advertisement>>,
) -> Result<Scanning, BleError> {
    if HANDLE.get().is_none() {
        return Err(BleError::Unsupported);
    }
    ready()?;
    let id = next_id();
    lock(&SCANS).insert(id, feed.clone());
    let services: Vec<String> = filter.services.iter().map(Uuid::to_string).collect();
    // The permission's question blocks: on a thread of its own, the feed answering.
    std::thread::Builder::new()
        .name("frus-ble-scan".into())
        .spawn(move || {
            let names = if crate::android_permission::sdk() >= 31 {
                SCAN_31
            } else {
                SCAN_OLD
            };
            if let Err(error) = allowed(names) {
                lock(&SCANS).remove(&id);
                feed.end(error);
                return;
            }
            // Held while starting, so that a scan dropped meanwhile is not started.
            let scans = lock(&SCANS);
            if !scans.contains_key(&id) {
                return;
            }
            let code = call(|env, class, activity| {
                let array = env.new_object_array(
                    services.len() as i32,
                    "java/lang/String",
                    JObject::null(),
                )?;
                for (index, service) in services.iter().enumerate() {
                    let service = env.new_string(service)?;
                    env.set_object_array_element(&array, index as i32, service)?;
                }
                env.call_static_method(
                    class,
                    "startScan",
                    "(Landroid/app/Activity;J[Ljava/lang/String;)I",
                    &[
                        JValue::Object(activity),
                        JValue::Long(id),
                        JValue::Object(&array),
                    ],
                )?
                .i()
            });
            drop(scans);
            if let Err(error) = ble::android_started(code.unwrap_or(4)) {
                lock(&SCANS).remove(&id);
                feed.end(error);
            }
        })
        .map_err(|e| BleError::Failed(e.to_string()))?;
    Ok(Scanning { id })
}

/// One connection's state, shared with the Java side's answers.
struct Link {
    /// Its readiness: a value once its services are discovered, the end when closed.
    state: Arc<Feed<()>>,
    closed: AtomicBool,
    /// The operations waiting for their answer, with the service and characteristic named.
    ops: Mutex<HashMap<i64, Operation>>,
    /// The followed characteristics, by service and characteristic.
    followers: Mutex<HashMap<(Uuid, Uuid), Values>>,
}

/// Where a characteristic's values go.
type Values = Arc<Feed<Vec<u8>>>;

impl Link {
    fn close(&self, error: BleError) {
        self.closed.store(true, Ordering::SeqCst);
        self.state.end(error.clone());
        for (_, op) in lock(&self.ops).drain() {
            op.feed.end(error.clone());
        }
        for (_, follower) in lock(&self.followers).drain() {
            follower.end(BleError::Disconnected);
        }
    }
}

struct Operation {
    feed: Arc<Feed<Vec<u8>>>,
    service: Uuid,
    characteristic: Uuid,
}

/// An open connection; dropped, it closes.
pub(crate) struct Connection {
    id: i64,
    link: Arc<Link>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        lock(&LINKS).remove(&self.id);
        self.link.close(BleError::Disconnected);
        let id = self.id;
        call(|env, class, _| {
            env.call_static_method(class, "disconnect", "(J)V", &[JValue::Long(id)])?
                .v()
        });
    }
}

pub(crate) async fn connect(device: &DeviceId) -> Result<Connection, BleError> {
    if HANDLE.get().is_none() {
        return Err(BleError::Unsupported);
    }
    let address = device.as_str().to_string();
    let connection = blocking::unblock(move || -> Result<Connection, BleError> {
        ready()?;
        if crate::android_permission::sdk() >= 31 {
            allowed(CONNECT_31)?;
        }
        let id = next_id();
        let link = Arc::new(Link {
            state: Feed::new(),
            closed: AtomicBool::new(false),
            ops: Mutex::new(HashMap::new()),
            followers: Mutex::new(HashMap::new()),
        });
        lock(&LINKS).insert(id, link.clone());
        let connection = Connection { id, link };
        let code = call(|env, class, activity| {
            let address = env.new_string(&address)?;
            env.call_static_method(
                class,
                "connect",
                "(Landroid/app/Activity;JLjava/lang/String;)I",
                &[
                    JValue::Object(activity),
                    JValue::Long(id),
                    JValue::Object(&address),
                ],
            )?
            .i()
        });
        ble::android_started(code.unwrap_or(4))?;
        Ok(connection)
    })
    .await?;
    connection.link.state.next().await?;
    Ok(connection)
}

/// The kinds of operation `FrusBle.enqueue` takes.
const READ: i32 = 0;
const WRITE: i32 = 1;
const FOLLOW: i32 = 2;

/// Queues operation `op` on connection `id`: `Some(false)` when it is not connected.
fn enqueue(
    id: i64,
    op: i64,
    kind: i32,
    service: Uuid,
    characteristic: Uuid,
    value: &[u8],
    flag: bool,
) -> Option<bool> {
    call(|env, class, _| {
        let service = env.new_string(service.to_string())?;
        let characteristic = env.new_string(characteristic.to_string())?;
        let value = env.byte_array_from_slice(value)?;
        env.call_static_method(
            class,
            "enqueue",
            "(JJILjava/lang/String;Ljava/lang/String;[BZ)Z",
            &[
                JValue::Long(id),
                JValue::Long(op),
                JValue::Int(kind),
                JValue::Object(&service),
                JValue::Object(&characteristic),
                JValue::Object(&value),
                JValue::Bool(jboolean::from(flag)),
            ],
        )?
        .z()
    })
}

impl Connection {
    pub(crate) async fn services(&self) -> Result<Vec<Service>, BleError> {
        if self.link.closed.load(Ordering::SeqCst) {
            return Err(BleError::Disconnected);
        }
        let id = self.id;
        let text = call(|env, class, _| {
            let text = env
                .call_static_method(
                    class,
                    "services",
                    "(J)Ljava/lang/String;",
                    &[JValue::Long(id)],
                )?
                .l()?;
            if text.is_null() {
                return Ok(None);
            }
            let text = JString::from(text);
            let read = String::from(env.get_string(&text)?);
            Ok(Some(read))
        });
        match text {
            Some(Some(text)) => Ok(ble::android_services(&text)),
            Some(None) => Err(BleError::Disconnected),
            None => Err(BleError::Failed(
                "the Bluetooth bridge did not answer".into(),
            )),
        }
    }

    /// Queues an operation and waits for its answer.
    async fn operation(
        &self,
        kind: i32,
        service: Uuid,
        characteristic: Uuid,
        value: &[u8],
        flag: bool,
    ) -> Result<Vec<u8>, BleError> {
        if self.link.closed.load(Ordering::SeqCst) {
            return Err(BleError::Disconnected);
        }
        let op = next_id();
        let feed = Feed::new();
        lock(&self.link.ops).insert(
            op,
            Operation {
                feed: feed.clone(),
                service,
                characteristic,
            },
        );
        if self.link.closed.load(Ordering::SeqCst) {
            // Closed between the two looks: `close` may have drained before the insert.
            lock(&self.link.ops).remove(&op);
            return Err(BleError::Disconnected);
        }
        let queued = enqueue(self.id, op, kind, service, characteristic, value, flag);
        if queued != Some(true) {
            lock(&self.link.ops).remove(&op);
            return Err(match queued {
                Some(_) => BleError::Disconnected,
                None => BleError::Failed("the Bluetooth bridge did not answer".into()),
            });
        }
        let answer = feed.next().await;
        lock(&self.link.ops).remove(&op);
        answer
    }

    pub(crate) async fn read(
        &self,
        service: Uuid,
        characteristic: Uuid,
    ) -> Result<Vec<u8>, BleError> {
        self.operation(READ, service, characteristic, &[], false)
            .await
    }

    pub(crate) async fn write(
        &self,
        service: Uuid,
        characteristic: Uuid,
        value: &[u8],
        with_response: bool,
    ) -> Result<(), BleError> {
        self.operation(WRITE, service, characteristic, value, with_response)
            .await
            .map(|_| ())
    }

    pub(crate) async fn subscribe(
        &self,
        service: Uuid,
        characteristic: Uuid,
        feed: Arc<Feed<Vec<u8>>>,
    ) -> Result<Subscription, BleError> {
        // Registered first: the first value may come before the descriptor's answer.
        lock(&self.link.followers).insert((service, characteristic), feed);
        if let Err(error) = self
            .operation(FOLLOW, service, characteristic, &[], true)
            .await
        {
            lock(&self.link.followers).remove(&(service, characteristic));
            return Err(error);
        }
        Ok(Subscription {
            id: self.id,
            link: self.link.clone(),
            service,
            characteristic,
        })
    }
}

/// A followed characteristic; dropped, its notifications are turned off.
pub(crate) struct Subscription {
    id: i64,
    link: Arc<Link>,
    service: Uuid,
    characteristic: Uuid,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        lock(&self.link.followers).remove(&(self.service, self.characteristic));
        if self.link.closed.load(Ordering::SeqCst) {
            return;
        }
        // Nobody waits for the answer (operation 0).
        enqueue(
            self.id,
            0,
            FOLLOW,
            self.service,
            self.characteristic,
            &[],
            false,
        );
    }
}

fn bytes(env: &mut JNIEnv, array: &JByteArray) -> Vec<u8> {
    if array.is_null() {
        return Vec::new();
    }
    env.convert_byte_array(array).unwrap_or_default()
}

fn text(env: &mut JNIEnv, string: &JString) -> Option<String> {
    if string.is_null() {
        return None;
    }
    env.get_string(string).ok().map(String::from)
}

/// `FrusBle.nativeAdvertisement`: a device heard by scan `scan`.
extern "system" fn native_advertisement(
    mut env: JNIEnv,
    _class: JClass,
    scan: jlong,
    address: JString,
    name: JString,
    rssi: jint,
    record: JByteArray,
) {
    let address = text(&mut env, &address).unwrap_or_default();
    let name = text(&mut env, &name);
    let record = bytes(&mut env, &record);
    clear_exception(&mut env);
    let feed = lock(&SCANS).get(&scan).cloned();
    let Some(feed) = feed else {
        return;
    };
    let mut advertisement = ble::from_advertising_data(DeviceId(address), &record);
    advertisement.rssi = Some(rssi.clamp(i16::MIN.into(), i16::MAX.into()) as i16);
    if advertisement.name.is_none() {
        advertisement.name = name.filter(|name| !name.is_empty());
    }
    feed.push(advertisement);
}

/// `FrusBle.nativeScanFailed`: the system stopped scan `scan`.
extern "system" fn native_scan_failed(_env: JNIEnv, _class: JClass, scan: jlong, code: jint) {
    log::warn!("Bluetooth: the scan stopped (code {code})");
    if let Some(feed) = lock(&SCANS).remove(&scan) {
        feed.end(ble::android_scan_failed(code));
    }
}

/// `FrusBle.nativeConnection`: connection `link` ready, or closed.
extern "system" fn native_connection(
    _env: JNIEnv,
    _class: JClass,
    link: jlong,
    state: jint,
    status: jint,
) {
    let Some(found) = lock(&LINKS).get(&link).cloned() else {
        return;
    };
    if state == 1 {
        found.state.push(());
    } else {
        lock(&LINKS).remove(&link);
        log::debug!("Bluetooth: connection closed (status {status})");
        found.close(ble::android_closed(status));
    }
}

/// `FrusBle.nativeDone`: operation `op` of connection `link` answered.
extern "system" fn native_done(
    mut env: JNIEnv,
    _class: JClass,
    link: jlong,
    op: jlong,
    code: jint,
    status: jint,
    value: JByteArray,
) {
    let value = bytes(&mut env, &value);
    clear_exception(&mut env);
    let Some(found) = lock(&LINKS).get(&link).cloned() else {
        return;
    };
    let Some(waiting) = lock(&found.ops).remove(&op) else {
        return;
    };
    match ble::android_done(code, status, waiting.service, waiting.characteristic) {
        Ok(()) => waiting.feed.push(value),
        Err(error) => waiting.feed.end(error),
    }
}

/// `FrusBle.nativeChanged`: a followed characteristic's new value.
extern "system" fn native_changed(
    mut env: JNIEnv,
    _class: JClass,
    link: jlong,
    service: JString,
    characteristic: JString,
    value: JByteArray,
) {
    let service = text(&mut env, &service).and_then(|s| Uuid::parse(&s));
    let characteristic = text(&mut env, &characteristic).and_then(|s| Uuid::parse(&s));
    let value = bytes(&mut env, &value);
    clear_exception(&mut env);
    let (Some(service), Some(characteristic)) = (service, characteristic) else {
        return;
    };
    let Some(found) = lock(&LINKS).get(&link).cloned() else {
        return;
    };
    let follower = lock(&found.followers)
        .get(&(service, characteristic))
        .cloned();
    if let Some(follower) = follower {
        follower.push(value);
    }
}
