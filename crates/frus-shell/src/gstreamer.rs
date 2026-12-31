// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! **GStreamer**, the Linux desktops' media framework, looked up at run time (milestone 1025):
//! what plays a video or a sound on Linux, records from the microphone, and reads a HEIC where
//! libheif does not (milestone 1052).
//!
//! GNOME and KDE install it, so most desktops have it; a machine without it must still start
//! the application. So nothing is linked: the libraries are opened the first time a clip or a
//! recording asks for them, building an application needs no `-dev` package, and where they are
//! missing the caller gets an error that names them.
//!
//! Only what the two callers use is declared here, from GStreamer 1.0's stable C interface.

// The recorders' part.
#![cfg_attr(
    not(all(feature = "audio", feature = "video-recording", feature = "images")),
    allow(dead_code)
)]

use std::ffi::{c_char, c_double, c_int, c_uint, c_ulong, c_void, CStr, CString};
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::time::Duration;

/// Why nothing plays or records without the libraries.
pub(crate) const MISSING: &str = "sound and video on Linux need GStreamer 1.0 \
     (libgstreamer-1.0.so.0 and libgstapp-1.0.so.0), which is not installed";

/// Any of GStreamer's objects: only ever handed back to it.
pub(crate) type Ptr = *mut c_void;

pub(crate) const STATE_NULL: c_int = 1;
pub(crate) const STATE_PAUSED: c_int = 3;
pub(crate) const STATE_PLAYING: c_int = 4;
/// `GST_STATE_CHANGE_FAILURE`.
pub(crate) const FAILURE: c_int = 0;

pub(crate) const MESSAGE_EOS: c_uint = 1;
pub(crate) const MESSAGE_ERROR: c_uint = 1 << 1;
pub(crate) const MESSAGE_WARNING: c_uint = 1 << 2;
pub(crate) const MESSAGE_BUFFERING: c_uint = 1 << 5;
pub(crate) const MESSAGE_CLOCK_LOST: c_uint = 1 << 10;
pub(crate) const MESSAGE_ASYNC_DONE: c_uint = 1 << 21;

/// `GST_FORMAT_TIME`: positions and durations in nanoseconds.
const FORMAT_TIME: c_int = 3;
/// `GST_SEEK_FLAG_FLUSH | GST_SEEK_FLAG_ACCURATE`.
const SEEK_FLAGS: c_int = 1 | 2;
const SEEK_SET: c_int = 1;
const SEEK_NONE: c_int = 0;
const MAP_READ: c_int = 1;
const PAD_PROBE_BUFFER: c_int = 1 << 4;
const PAD_PROBE_OK: c_int = 1;
#[cfg(feature = "video-reduction")]
const PAD_PROBE_EVENT: c_int = 1 << 6;
#[cfg(feature = "video-reduction")]
const PAD_PROBE_DROP: c_int = 0;
/// `G_TYPE_INT`.
#[cfg(feature = "video-reduction")]
const TYPE_INT: usize = 6 << 2;

/// The head every one of GStreamer's small objects starts with.
#[repr(C)]
struct MiniObject {
    kind: usize,
    refcount: c_int,
    lockstate: c_int,
    flags: c_uint,
    copy: Ptr,
    dispose: Ptr,
    free: Ptr,
    priv_uint: c_uint,
    priv_pointer: Ptr,
}

/// The start of a `GstMessage`: the rest is read through its functions.
#[repr(C)]
struct MessageHead {
    mini_object: MiniObject,
    kind: c_uint,
}

#[repr(C)]
struct GError {
    domain: u32,
    code: c_int,
    message: *mut c_char,
}

#[repr(C)]
struct MapInfo {
    memory: Ptr,
    flags: c_int,
    data: *mut u8,
    size: usize,
    maxsize: usize,
    user_data: [Ptr; 4],
    reserved: [Ptr; 4],
}

/// The start of a `GstPadProbeInfo`.
#[repr(C)]
struct ProbeInfoHead {
    kind: c_int,
    id: c_ulong,
    data: Ptr,
}

type NewPicture = unsafe extern "C" fn(sink: Ptr, user: Ptr) -> c_int;

/// `GstAppSinkCallbacks`: seven pointers in every 1.x version, the last ones reserved in the
/// older ones.
#[repr(C)]
pub(crate) struct AppSinkCallbacks {
    pub eos: Option<unsafe extern "C" fn(Ptr, Ptr)>,
    pub new_preroll: Option<NewPicture>,
    pub new_sample: Option<NewPicture>,
    pub rest: [Ptr; 4],
}

type BusHandler = unsafe extern "C" fn(bus: Ptr, message: Ptr, user: Ptr) -> c_int;
type Probe = unsafe extern "C" fn(pad: Ptr, info: Ptr, user: Ptr) -> c_int;

/// Declares the functions, and looks every one of them up in its library.
macro_rules! api {
    ($($lib:ident: $name:ident($($arg:ty),* $(,)?) $(-> $ret:ty)?;)*) => {
        #[allow(non_snake_case)]
        pub(crate) struct Api {
            $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
        }

        impl Api {
            unsafe fn look_up(libs: &Libraries) -> Option<Self> {
                Some(Self {
                    $($name: {
                        let name = concat!(stringify!($name), "\0");
                        let found = libc::dlsym(libs.$lib, name.as_ptr().cast());
                        if found.is_null() {
                            log::warn!("GStreamer: no `{}`", stringify!($name));
                            return None;
                        }
                        std::mem::transmute::<
                            *mut c_void,
                            unsafe extern "C" fn($($arg),*) $(-> $ret)?,
                        >(found)
                    },)*
                })
            }
        }
    };
}

struct Libraries {
    gst: Ptr,
    app: Ptr,
    glib: Ptr,
}

api! {
    gst: gst_init_check(Ptr, Ptr, *mut *mut GError) -> c_int;
    gst: gst_element_factory_make(*const c_char, *const c_char) -> Ptr;
    gst: gst_parse_launch(*const c_char, *mut *mut GError) -> Ptr;
    gst: gst_util_set_object_arg(Ptr, *const c_char, *const c_char);
    gst: gst_element_set_state(Ptr, c_int) -> c_int;
    gst: gst_element_get_state(Ptr, *mut c_int, *mut c_int, u64) -> c_int;
    gst: gst_element_get_bus(Ptr) -> Ptr;
    gst: gst_element_query_position(Ptr, c_int, *mut i64) -> c_int;
    gst: gst_element_query_duration(Ptr, c_int, *mut i64) -> c_int;
    gst: gst_element_seek(Ptr, c_double, c_int, c_int, c_int, i64, c_int, i64) -> c_int;
    gst: gst_element_send_event(Ptr, Ptr) -> c_int;
    gst: gst_element_get_static_pad(Ptr, *const c_char) -> Ptr;
    gst: gst_event_new_eos() -> Ptr;
    gst: gst_stream_error_quark() -> u32;
    gst: gst_bin_get_by_name(Ptr, *const c_char) -> Ptr;
    gst: gst_bus_set_sync_handler(Ptr, Option<BusHandler>, Ptr, Ptr);
    gst: gst_bus_timed_pop_filtered(Ptr, u64, c_uint) -> Ptr;
    gst: gst_message_parse_error(Ptr, *mut *mut GError, *mut *mut c_char);
    gst: gst_message_parse_warning(Ptr, *mut *mut GError, *mut *mut c_char);
    gst: gst_message_parse_buffering(Ptr, *mut c_int);
    gst: gst_mini_object_unref(Ptr);
    gst: gst_object_unref(Ptr);
    gst: gst_pad_add_probe(Ptr, c_int, Probe, Ptr, Ptr) -> c_ulong;
    gst: gst_caps_from_string(*const c_char) -> Ptr;
    gst: gst_caps_get_structure(Ptr, c_uint) -> Ptr;
    gst: gst_structure_get_int(Ptr, *const c_char, *mut c_int) -> c_int;
    gst: gst_structure_get_string(Ptr, *const c_char) -> *const c_char;
    gst: gst_sample_get_buffer(Ptr) -> Ptr;
    gst: gst_sample_get_caps(Ptr) -> Ptr;
    gst: gst_buffer_map(Ptr, *mut MapInfo, c_int) -> c_int;
    gst: gst_buffer_unmap(Ptr, *mut MapInfo);
    gst: gst_buffer_new_allocate(Ptr, usize, Ptr) -> Ptr;
    gst: gst_buffer_fill(Ptr, usize, *const c_void, usize) -> usize;
    app: gst_app_src_push_buffer(Ptr, Ptr) -> c_int;
    app: gst_app_src_end_of_stream(Ptr) -> c_int;
    app: gst_app_src_get_current_level_bytes(Ptr) -> u64;
    app: gst_app_sink_set_caps(Ptr, Ptr);
    app: gst_app_sink_set_callbacks(Ptr, *mut AppSinkCallbacks, Ptr, Ptr);
    app: gst_app_sink_pull_preroll(Ptr) -> Ptr;
    app: gst_app_sink_pull_sample(Ptr) -> Ptr;
    glib: g_object_set_property(Ptr, *const c_char, *const Value);
    glib: g_value_init(*mut Value, usize) -> *mut Value;
    glib: g_value_set_object(*mut Value, Ptr);
    glib: g_object_get_property(Ptr, *const c_char, *mut Value);
    glib: g_value_get_int(*const Value) -> c_int;
    glib: g_value_unset(*mut Value);
    glib: g_object_get_type() -> usize;
    glib: g_error_free(*mut GError);
    glib: g_free(Ptr);
}

/// A `GValue`.
#[repr(C)]
struct Value {
    kind: usize,
    data: [u64; 2],
}

/// GStreamer, opened and initialised; `None` where it is not installed.
pub(crate) fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        // SAFETY: the libraries stay open for the life of the process; each function is
        // declared as GStreamer's headers declare it.
        unsafe {
            let open = |name: &CStr| {
                let lib = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
                if lib.is_null() {
                    log::info!("GStreamer: {} is not installed", name.to_string_lossy());
                }
                (!lib.is_null()).then_some(lib)
            };
            let libs = Libraries {
                gst: open(c"libgstreamer-1.0.so.0")?,
                app: open(c"libgstapp-1.0.so.0")?,
                glib: open(c"libgobject-2.0.so.0")?,
            };
            let api = Api::look_up(&libs)?;
            let mut error = null_mut();
            if (api.gst_init_check)(null_mut(), null_mut(), &mut error) == 0 {
                log::warn!("GStreamer: {}", api.take_error(error).text);
                return None;
            }
            Some(api)
        }
    })
    .as_ref()
}

/// One of GStreamer's errors.
#[derive(Debug)]
pub(crate) struct Refusal {
    pub text: String,
    /// GStreamer only says that the data stopped ("Internal data stream error"), as it does
    /// when a server cannot be reached.
    pub vague: bool,
}

/// Names are ours, without a NUL; one in a value coming from the application cuts it there.
fn c_string(text: &str) -> CString {
    let end = text.find('\0').unwrap_or(text.len());
    CString::new(&text[..end]).unwrap_or_default()
}

/// An element, a pipeline, a bus or a pad, released with its last owner.
///
/// GStreamer's objects count their references atomically and lock themselves: any thread may
/// use them.
pub(crate) struct Object {
    api: &'static Api,
    ptr: Ptr,
}

// SAFETY: see the type.
unsafe impl Send for Object {}
unsafe impl Sync for Object {}

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: the one reference this value owns.
        unsafe { (self.api.gst_object_unref)(self.ptr) }
    }
}

impl Api {
    /// The text of `error`, which is freed.
    unsafe fn take_error(&self, error: *mut GError) -> Refusal {
        if error.is_null() {
            return Refusal {
                text: "an unknown error".into(),
                vague: true,
            };
        }
        let message = (*error).message;
        let text = if message.is_null() {
            "an unknown error".into()
        } else {
            CStr::from_ptr(message).to_string_lossy().into_owned()
        };
        // `GST_STREAM_ERROR_FAILED`.
        let vague = (*error).domain == (self.gst_stream_error_quark)() && (*error).code == 1;
        (self.g_error_free)(error);
        Refusal { text, vague }
    }

    /// A new element of the kind `factory`; `None` if no plugin has it. It is **floating**:
    /// what it is given to owns it.
    fn make(&self, factory: &CStr) -> Option<Ptr> {
        // SAFETY: a NUL-terminated name; no name of its own.
        let element =
            unsafe { (self.gst_element_factory_make)(factory.as_ptr(), std::ptr::null()) };
        (!element.is_null()).then_some(element)
    }

    /// The pipeline `description` writes out, in `gst-launch`'s words.
    pub(crate) fn parse(&'static self, description: &str) -> Result<Object, Refusal> {
        let description = c_string(description);
        let mut error = null_mut();
        // SAFETY: a NUL-terminated description, and somewhere to put the error.
        unsafe {
            let ptr = (self.gst_parse_launch)(description.as_ptr(), &mut error);
            // An error may come with a pipeline made as far as it could be.
            let pipeline = (!ptr.is_null()).then(|| Object { api: self, ptr });
            match pipeline {
                Some(pipeline) if error.is_null() => Ok(pipeline),
                _ => Err(self.take_error(error)),
            }
        }
    }

    /// A `playbin`, whose pictures go to `callbacks` with `user`, as `caps` describes them.
    ///
    /// # Safety
    /// `user` must stay valid until the player's state is `STATE_NULL` again.
    pub(crate) unsafe fn player(
        &'static self,
        caps: &CStr,
        mut callbacks: AppSinkCallbacks,
        user: Ptr,
    ) -> Option<Object> {
        let ptr = self.make(c"playbin")?;
        let player = Object { api: self, ptr };
        let sink = self.make(c"appsink")?;
        let caps = (self.gst_caps_from_string)(caps.as_ptr());
        (self.gst_app_sink_set_caps)(sink, caps);
        (self.gst_mini_object_unref)(caps);
        (self.gst_util_set_object_arg)(sink, c"enable-last-sample".as_ptr(), c"false".as_ptr());
        // A picture too late to be shown is dropped before it is decoded.
        (self.gst_util_set_object_arg)(sink, c"qos".as_ptr(), c"true".as_ptr());
        (self.gst_app_sink_set_callbacks)(sink, &mut callbacks, user, null_mut());
        player.set_object(c"video-sink", sink);
        // A phone's video says how it was held; the players of the other platforms turn it.
        if let Some(turn) = self.make(c"videoflip") {
            (self.gst_util_set_object_arg)(turn, c"video-direction".as_ptr(), c"auto".as_ptr());
            player.set_object(c"video-filter", turn);
        }
        // Voices keep their pitch at another speed, as they do on the other platforms.
        if let Some(tempo) = self.make(c"scaletempo") {
            player.set_object(c"audio-filter", tempo);
        }
        Some(player)
    }
}

impl Object {
    /// Sets a property that holds an object, which takes over a floating `value`.
    unsafe fn set_object(&self, name: &CStr, value: Ptr) {
        let mut held = Value {
            kind: 0,
            data: [0; 2],
        };
        (self.api.g_value_init)(&mut held, (self.api.g_object_get_type)());
        (self.api.g_value_set_object)(&mut held, value);
        (self.api.g_object_set_property)(self.ptr, name.as_ptr(), &held);
        (self.api.g_value_unset)(&mut held);
    }

    /// Sets a property from its text, whatever its type.
    pub(crate) fn set(&self, name: &CStr, value: &str) {
        let value = c_string(value);
        // SAFETY: an object of GStreamer's; an unknown name is ignored with a warning.
        unsafe { (self.api.gst_util_set_object_arg)(self.ptr, name.as_ptr(), value.as_ptr()) }
    }

    /// Asks for `state`; `false` if it is refused at once. The rest is said on the bus.
    pub(crate) fn set_state(&self, state: c_int) -> bool {
        // SAFETY: an element.
        unsafe { (self.api.gst_element_set_state)(self.ptr, state) != FAILURE }
    }

    /// Waits for the state asked for; `false` if it failed.
    pub(crate) fn wait_state(&self, longest: Duration) -> bool {
        // SAFETY: an element; neither state is wanted.
        unsafe {
            (self.api.gst_element_get_state)(
                self.ptr,
                null_mut(),
                null_mut(),
                longest.as_nanos() as u64,
            ) != FAILURE
        }
    }

    pub(crate) fn position(&self) -> Option<Duration> {
        self.time(self.api.gst_element_query_position)
    }

    pub(crate) fn duration(&self) -> Option<Duration> {
        self.time(self.api.gst_element_query_duration)
    }

    fn time(&self, query: unsafe extern "C" fn(Ptr, c_int, *mut i64) -> c_int) -> Option<Duration> {
        let mut at = -1i64;
        // SAFETY: an element, and somewhere to put the answer.
        let known = unsafe { query(self.ptr, FORMAT_TIME, &mut at) } != 0;
        (known && at >= 0).then(|| Duration::from_nanos(at as u64))
    }

    /// Goes to `position`, to play from there at `speed`.
    pub(crate) fn seek(&self, position: Duration, speed: f64) -> bool {
        // SAFETY: an element; plain numbers.
        unsafe {
            (self.api.gst_element_seek)(
                self.ptr,
                speed,
                FORMAT_TIME,
                SEEK_FLAGS,
                SEEK_SET,
                position.as_nanos() as i64,
                SEEK_NONE,
                -1,
            ) != 0
        }
    }

    /// Says the source has ended, so that a file being written is closed properly.
    pub(crate) fn send_end(&self) {
        // SAFETY: the event is given away.
        unsafe {
            (self.api.gst_element_send_event)(self.ptr, (self.api.gst_event_new_eos)());
        }
    }

    pub(crate) fn bus(&self) -> Object {
        // SAFETY: a pipeline always has a bus; the reference is ours.
        let ptr = unsafe { (self.api.gst_element_get_bus)(self.ptr) };
        Object { api: self.api, ptr }
    }

    /// Hands every message of this bus to `handler`, on the thread that posts it, instead of
    /// queueing it; `None` stops.
    ///
    /// # Safety
    /// `user` must stay valid until the handler is taken away.
    pub(crate) unsafe fn on_message(&self, handler: Option<BusHandler>, user: Ptr) {
        (self.api.gst_bus_set_sync_handler)(self.ptr, handler, user, null_mut());
    }

    /// The next message of `kinds` queued on this bus, waited for at most `longest`.
    pub(crate) fn next_message(&self, kinds: c_uint, longest: Duration) -> Option<Message> {
        // SAFETY: a bus; the message is ours.
        let ptr = unsafe {
            (self.api.gst_bus_timed_pop_filtered)(self.ptr, longest.as_nanos() as u64, kinds)
        };
        (!ptr.is_null()).then(|| Message { api: self.api, ptr })
    }

    /// The element called `name` of this pipeline.
    pub(crate) fn element(&self, name: &CStr) -> Option<Object> {
        // SAFETY: a pipeline and a NUL-terminated name; the reference is ours.
        let ptr = unsafe { (self.api.gst_bin_get_by_name)(self.ptr, name.as_ptr()) };
        (!ptr.is_null()).then(|| Object { api: self.api, ptr })
    }

    /// Hands a copy of `data` to this `appsrc`; `false` once it takes no more.
    pub(crate) fn push(&self, data: &[u8]) -> bool {
        // SAFETY: an `appsrc`; the buffer is as long as `data`, and given away.
        unsafe {
            let buffer = (self.api.gst_buffer_new_allocate)(null_mut(), data.len(), null_mut());
            if buffer.is_null() {
                return false;
            }
            (self.api.gst_buffer_fill)(buffer, 0, data.as_ptr().cast(), data.len());
            (self.api.gst_app_src_push_buffer)(self.ptr, buffer) == FLOW_OK
        }
    }

    /// The bytes this `appsrc` was given that nothing has taken yet.
    pub(crate) fn waiting(&self) -> u64 {
        // SAFETY: an `appsrc`.
        unsafe { (self.api.gst_app_src_get_current_level_bytes)(self.ptr) }
    }

    /// Says this `appsrc` gets nothing more.
    pub(crate) fn end(&self) {
        // SAFETY: an `appsrc`.
        unsafe { (self.api.gst_app_src_end_of_stream)(self.ptr) };
    }

    /// A property that is a whole number; 0 when there is none of that name.
    #[cfg(feature = "video-reduction")]
    pub(crate) fn int(&self, name: &CStr) -> i32 {
        let mut held = Value {
            kind: 0,
            data: [0; 2],
        };
        // SAFETY: an object of GStreamer's, and a value of the property's type; an unknown name
        // is ignored with a warning, and leaves the value at 0.
        unsafe {
            (self.api.g_value_init)(&mut held, TYPE_INT);
            (self.api.g_object_get_property)(self.ptr, name.as_ptr(), &mut held);
            let value = (self.api.g_value_get_int)(&held);
            (self.api.g_value_unset)(&mut held);
            value
        }
    }

    /// Leaves out what the file said beside its pictures and sound (a title, the place it was
    /// filmed at) from what goes out of the element `name`.
    #[cfg(feature = "video-reduction")]
    pub(crate) fn drop_tags(&self, name: &CStr) {
        unsafe extern "C" fn tags(_: Ptr, info: Ptr, _: Ptr) -> c_int {
            /// `GST_EVENT_TAG`'s number, above its flags.
            const TAG: c_uint = 80;
            let event = (*info.cast::<ProbeInfoHead>()).data;
            // An event begins as a message does, its kind after the same head.
            if !event.is_null() && (*event.cast::<MessageHead>()).kind >> 8 == TAG {
                PAD_PROBE_DROP
            } else {
                PAD_PROBE_OK
            }
        }
        let Some(element) = self.element(name) else {
            return;
        };
        // SAFETY: an element's pad, whose reference is given back; the probe keeps nothing.
        unsafe {
            let pad = (self.api.gst_element_get_static_pad)(element.ptr, c"src".as_ptr());
            if !pad.is_null() {
                (self.api.gst_pad_add_probe)(pad, PAD_PROBE_EVENT, tags, null_mut(), null_mut());
                (self.api.gst_object_unref)(pad);
            }
        }
    }

    /// Hands `callbacks` the pictures that reach this `appsink`, as `caps` describes them.
    ///
    /// # Safety
    /// `user` must stay valid until the pipeline's state is `STATE_NULL` again.
    pub(crate) unsafe fn collect(&self, caps: &CStr, mut callbacks: AppSinkCallbacks, user: Ptr) {
        let caps = (self.api.gst_caps_from_string)(caps.as_ptr());
        (self.api.gst_app_sink_set_caps)(self.ptr, caps);
        (self.api.gst_mini_object_unref)(caps);
        (self.api.gst_app_sink_set_callbacks)(self.ptr, &mut callbacks, user, null_mut());
    }

    /// Calls `probe` with every buffer that leaves the element called `name`.
    ///
    /// # Safety
    /// `user` must stay valid until the pipeline's state is `STATE_NULL` again.
    pub(crate) unsafe fn watch_output(&self, name: &CStr, probe: Probe, user: Ptr) {
        let Some(element) = self.element(name) else {
            return;
        };
        let pad = (self.api.gst_element_get_static_pad)(element.ptr, c"src".as_ptr());
        if !pad.is_null() {
            let pad = Object {
                api: self.api,
                ptr: pad,
            };
            (self.api.gst_pad_add_probe)(pad.ptr, PAD_PROBE_BUFFER, probe, user, null_mut());
        }
    }
}

/// A message from a pipeline.
pub(crate) struct Message {
    api: &'static Api,
    ptr: Ptr,
}

impl Drop for Message {
    fn drop(&mut self) {
        // SAFETY: the one reference this value owns.
        unsafe { (self.api.gst_mini_object_unref)(self.ptr) }
    }
}

impl Message {
    /// The message a bus handler was given, which must then answer [`HANDLED`].
    ///
    /// # Safety
    /// `ptr` is the message a handler was called with.
    pub(crate) unsafe fn handed(ptr: Ptr) -> Option<Self> {
        Some(Self { api: api()?, ptr })
    }

    pub(crate) fn kind(&self) -> c_uint {
        // SAFETY: a message, whose head is laid out so in all of GStreamer 1.x.
        unsafe { (*self.ptr.cast::<MessageHead>()).kind }
    }

    /// The error or the warning it carries.
    pub(crate) fn refusal(&self) -> Refusal {
        let parse = if self.kind() == MESSAGE_WARNING {
            self.api.gst_message_parse_warning
        } else {
            self.api.gst_message_parse_error
        };
        let (mut error, mut debug) = (null_mut(), null_mut());
        // SAFETY: a message of that kind; what it gives is freed.
        unsafe {
            parse(self.ptr, &mut error, &mut debug);
            if !debug.is_null() {
                log::debug!("GStreamer: {}", CStr::from_ptr(debug).to_string_lossy());
                (self.api.g_free)(debug.cast());
            }
            self.api.take_error(error)
        }
    }

    /// How much of a network buffer is filled, in hundredths.
    pub(crate) fn buffered(&self) -> i32 {
        let mut percent = 100;
        // SAFETY: a buffering message.
        unsafe { (self.api.gst_message_parse_buffering)(self.ptr, &mut percent) };
        percent
    }
}

/// `GST_BUS_DROP`: the handler took the message.
pub(crate) const HANDLED: c_int = 0;

/// `GST_FLOW_OK`.
pub(crate) const FLOW_OK: c_int = 0;

/// The picture an `appsink` announces, read by `read` with its format.
///
/// # Safety
/// `sink` is the `appsink` a callback was called with.
pub(crate) unsafe fn picture(sink: Ptr, preroll: bool, read: impl FnOnce(&Picture<'_>, &[u8])) {
    let Some(api) = api() else { return };
    let sample = if preroll {
        (api.gst_app_sink_pull_preroll)(sink)
    } else {
        (api.gst_app_sink_pull_sample)(sink)
    };
    if sample.is_null() {
        return;
    }
    let caps = (api.gst_sample_get_caps)(sample);
    let buffer = (api.gst_sample_get_buffer)(sample);
    if !caps.is_null() && !buffer.is_null() {
        let format = (api.gst_caps_get_structure)(caps, 0);
        let int = |name: &CStr| {
            let mut value = 0;
            (api.gst_structure_get_int)(format, name.as_ptr(), &mut value);
            value.max(0) as u32
        };
        let text = |name: &CStr| {
            let value = (api.gst_structure_get_string)(format, name.as_ptr());
            if value.is_null() {
                ""
            } else {
                CStr::from_ptr(value).to_str().unwrap_or("")
            }
        };
        let picture = Picture {
            width: int(c"width"),
            height: int(c"height"),
            format: text(c"format"),
            colorimetry: text(c"colorimetry"),
        };
        read_buffer(api, buffer, |data| read(&picture, data));
    }
    (api.gst_mini_object_unref)(sample);
}

/// What a picture's caps say of it.
pub(crate) struct Picture<'a> {
    pub width: u32,
    pub height: u32,
    pub format: &'a str,
    pub colorimetry: &'a str,
}

unsafe fn read_buffer(api: &Api, buffer: Ptr, read: impl FnOnce(&[u8])) {
    let mut map = MapInfo {
        memory: null_mut(),
        flags: 0,
        data: null_mut(),
        size: 0,
        maxsize: 0,
        user_data: [null_mut(); 4],
        reserved: [null_mut(); 4],
    };
    if (api.gst_buffer_map)(buffer, &mut map, MAP_READ) != 0 {
        if !map.data.is_null() {
            read(std::slice::from_raw_parts(map.data, map.size));
        }
        (api.gst_buffer_unmap)(buffer, &mut map);
    }
}

/// The bytes a [`Object::watch_output`] probe was called for. Answers what the probe must.
///
/// # Safety
/// `info` is what the probe was called with.
pub(crate) unsafe fn probed(info: Ptr, read: impl FnOnce(&[u8])) -> c_int {
    let buffer = (*info.cast::<ProbeInfoHead>()).data;
    if let (Some(api), false) = (api(), buffer.is_null()) {
        read_buffer(api, buffer, read);
    }
    PAD_PROBE_OK
}

/// Whether some plugin has the element `factory`.
pub(crate) fn has(api: &'static Api, factory: &CStr) -> bool {
    match api.make(factory) {
        // Floating: this drops its only reference.
        Some(ptr) => {
            drop(Object { api, ptr });
            true
        }
        None => false,
    }
}
