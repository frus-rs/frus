// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Windows' own push service, WNS (milestone 1056), through the Windows App Runtime that Microsoft
//! installs beside applications. Windows keeps the one connection, and starts the application when
//! a message comes while it is closed: no process of ours stays.

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_core::{EventRevoker, Interface, GUID};
use windows_future::AsyncStatus;

use crate::wns_bindings::{
    AppInstance, PushNotificationManager, PushNotificationReceivedEventArgs,
};

/// The Windows App Runtimes that will do, the newest first. Each is a package of its own.
const RUNTIMES: [&str; 5] = ["2", "1.8", "1.7", "1.6", "1.5"];

/// What `frus::main!` gives [`listen`](crate::listen) in a process Windows started for a message it
/// has yet to hand over: the argument itself.
pub(crate) const SERVES: &str = "----WindowsAppRuntimePushServer:";

/// The registration of this process, for as long as it lasts.
static REGISTERED: Mutex<Option<Registration>> = Mutex::new(None);

/// Held for its drop, which takes the handler away.
struct Registration(#[allow(dead_code)] EventRevoker);

// SAFETY: the manager it holds is agile, as the classes of the Windows App SDK are: its methods may
// be called from any thread of the process, which `CoIncrementMTAUsage` keeps COM alive in.
unsafe impl Send for Registration {}

/// An Azure identifier, as its portal writes it.
pub(crate) fn guid(text: &str) -> Option<GUID> {
    let parts: Vec<&str> = text.split('-').collect();
    let lengths = [8, 4, 4, 4, 12];
    let right = parts.len() == 5
        && parts.iter().zip(lengths).all(|(part, length)| {
            part.len() == length && part.bytes().all(|byte| byte.is_ascii_hexdigit())
        });
    let number = u128::from_str_radix(&parts.concat(), 16).ok()?;
    (right && number != 0).then(|| GUID::from_u128(number))
}

/// Whether this computer can receive through WNS: the runtime is there, and is taken into this
/// process at the first call. The error says what is missing.
pub(crate) fn here() -> Result<(), String> {
    static HERE: OnceLock<Result<(), String>> = OnceLock::new();
    HERE.get_or_init(|| {
        // SAFETY: no argument to get wrong; it keeps COM alive for the threads that call below.
        let mut cookie = std::ptr::null_mut();
        let com = unsafe { windows_sys::Win32::System::Com::CoIncrementMTAUsage(&mut cookie) };
        if com < 0 {
            return Err(format!("COM is not available ({com:#010x})"));
        }
        runtime()?;
        match PushNotificationManager::IsSupported() {
            Ok(true) => Ok(()),
            Ok(false) => Err("the Windows App Runtime has no push here".into()),
            Err(why) => Err(format!("the Windows App Runtime does not answer: {why}")),
        }
    })
    .clone()
}

/// Adds the newest runtime there is to what this process loads from. Windows 11 does it itself;
/// its functions are looked up, for the program to start on a Windows without them.
fn runtime() -> Result<(), String> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

    type Create = unsafe extern "system" fn(
        *const c_void,
        *const u16,
        u64,
        u32,
        i32,
        *const u16,
        u32,
        *mut *mut u16,
    ) -> i32;
    type Add =
        unsafe extern "system" fn(*const u16, i32, u32, *mut *mut c_void, *mut *mut u16) -> i32;

    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain(Some(0)).collect() };
    // SAFETY: a library every process has, live strings that end with a NUL, and the two
    // functions' types as `appmodel.h` declares them.
    let (create, add) = unsafe {
        let library = GetModuleHandleW(wide("kernelbase.dll").as_ptr());
        let create = GetProcAddress(library, c"TryCreatePackageDependency".as_ptr().cast());
        let add = GetProcAddress(library, c"AddPackageDependency".as_ptr().cast());
        let (Some(create), Some(add)) = (create, add) else {
            return Err("this version of Windows is too old: it takes Windows 11".into());
        };
        (
            std::mem::transmute::<unsafe extern "system" fn() -> isize, Create>(create),
            std::mem::transmute::<unsafe extern "system" fn() -> isize, Add>(add),
        )
    };
    for version in RUNTIMES {
        let family = wide(&format!(
            "Microsoft.WindowsAppRuntime.{version}_8wekyb3d8bbwe"
        ));
        let mut id = std::ptr::null_mut();
        // SAFETY: a live string, no user, version or file asked for, and a place for the answer.
        // It lasts as long as the process; the few bytes of the answers are left to it.
        let added = unsafe {
            create(
                std::ptr::null(),
                family.as_ptr(),
                0,
                0,
                0,
                std::ptr::null(),
                0,
                &mut id,
            ) >= 0
                && add(
                    id,
                    0,
                    0,
                    &mut std::ptr::null_mut(),
                    &mut std::ptr::null_mut(),
                ) >= 0
        };
        if added {
            return Ok(());
        }
    }
    Err("the Windows App Runtime is not installed on this computer \
         (winget install Microsoft.WindowsAppRuntime.1.8)"
        .into())
}

/// The manager, with this process registered to be given the messages.
fn registered(
    received: impl Fn(&[u8]) + Send + Sync + 'static,
) -> windows_core::Result<PushNotificationManager> {
    let manager = PushNotificationManager::Default()?;
    let mut registered = REGISTERED.lock().unwrap_or_else(|lock| lock.into_inner());
    if registered.is_none() {
        // The handler first: registering without one is refused.
        let handler = manager.PushReceived(move |_, event| {
            if let Some(payload) = event.as_ref().and_then(|event| event.Payload().ok()) {
                received(&payload);
            }
        })?;
        manager.Register()?;
        *registered = Some(Registration(handler));
    }
    drop(registered);
    Ok(manager)
}

/// The address Windows gives this application, for the Azure application `object`. Messages that
/// come while this process lives go to `received`. `patience` is how long a computer without a
/// network is waited for.
pub(crate) fn address(
    object: GUID,
    received: impl Fn(&[u8]) + Send + Sync + 'static,
    patience: Duration,
) -> Result<String, String> {
    here()?;
    let said = |why: windows_core::Error| why.to_string();
    let manager = registered(received).map_err(said)?;
    let asked = manager.CreateChannelAsync(object).map_err(said)?;
    let since = Instant::now();
    while asked.Status().map_err(said)? == AsyncStatus::Started {
        if since.elapsed() > patience {
            let _ = asked.Cancel();
            return Err("Windows' push service does not answer".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let answer = asked.GetResults().map_err(said)?;
    let error = answer.ExtendedError().map_err(said)?;
    if error.is_err() {
        return Err(windows_core::Error::from(error).to_string());
    }
    let uri = answer.Channel().and_then(|channel| channel.Uri());
    uri.and_then(|uri| uri.AbsoluteUri()).map_err(said)
}

/// The message Windows started this process for, when the application is in a package: it comes
/// through COM and not in the arguments. Those that follow go to `received`.
pub(crate) fn started_for(
    received: impl Fn(&[u8]) + Send + Sync + 'static,
) -> Result<Vec<u8>, String> {
    here()?;
    let first = || {
        // Registering is what tells Windows this process is the one it started.
        registered(received)?;
        let event = AppInstance::GetCurrent()?.GetActivatedEventArgs()?.Data()?;
        event.cast::<PushNotificationReceivedEventArgs>()?.Payload()
    };
    first()
        .map(|payload| payload.to_vec())
        .map_err(|why: windows_core::Error| why.to_string())
}

/// Gives the address up: Windows no longer starts the application for it.
pub(crate) fn forget() -> Result<(), String> {
    here()?;
    // Windows only takes it from a process that is registered, which this one may not be yet.
    let done = registered(|_| {}).and_then(|manager| manager.UnregisterAll());
    *REGISTERED.lock().unwrap_or_else(|lock| lock.into_inner()) = None;
    done.map_err(|why| why.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_identifier_is_written_as_azure_writes_it() {
        let id = guid("0f8fad5b-d9cb-469f-a165-70867728950e").unwrap();
        assert_eq!(id, GUID::from_u128(0x0f8fad5bd9cb469fa16570867728950e));
        for wrong in [
            "",
            "frus",
            "00000000-0000-0000-0000-000000000000",
            "0f8fad5bd9cb469fa16570867728950e",
            "0f8fad5b-d9cb-469f-a165-70867728950",
            "0f8fad5b-d9cb-469f-a165-7086772895zz",
        ] {
            assert_eq!(guid(wrong), None, "{wrong}");
        }
    }
}
