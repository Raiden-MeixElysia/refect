//! Outputs, app sessions and their volume, through Core Audio.

use crate::devices::{AppStream, OutputDevice, Snapshot, app_failed, unreadable, unrouted};
use std::path::Path;
use windows::Win32::Devices::FunctionDiscovery::{PKEY_Device_DeviceDesc, PKEY_Device_FriendlyName};
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, ERROR_NOT_FOUND, PROPERTYKEY, S_OK};
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CO_MTA_USAGE_COOKIE, CoCreateInstance, CoDecrementMTAUsage, CoIncrementMTAUsage, CoTaskMemFree, STGM_READ};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::core::{HSTRING, Interface, PWSTR, Result as WinResult};

/// Lets a thread without COM use it; declared first, so that it outlives every COM object.
pub(super) struct Com(CO_MTA_USAGE_COOKIE);

impl Com {
    pub(super) fn enter() -> WinResult<Com> {
        unsafe { CoIncrementMTAUsage() }.map(Com)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if let Err(e) = unsafe { CoDecrementMTAUsage(self.0) } {
            eprintln!("refect: COM was not released: {e}");
        }
    }
}

fn devices() -> WinResult<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

pub(super) fn device(id: &str) -> WinResult<IMMDevice> {
    unsafe { devices()?.GetDevice(&HSTRING::from(id)) }
}

/// The system's default output, or an empty name when there is none.
pub(super) fn default_output() -> WinResult<String> {
    match unsafe { devices()?.GetDefaultAudioEndpoint(eRender, eConsole) } {
        Ok(device) => id_of(&device),
        Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => Ok(String::new()),
        Err(e) => Err(e),
    }
}

fn id_of(device: &IMMDevice) -> WinResult<String> {
    Ok(owned(unsafe { device.GetId() }?))
}

/// Copies a string that Core Audio allocated, and frees it.
fn owned(text: PWSTR) -> String {
    unsafe {
        let copy = String::from_utf16_lossy(text.as_wide());
        CoTaskMemFree(Some(text.0.cast()));
        copy
    }
}

fn property(device: &IMMDevice, key: &PROPERTYKEY) -> WinResult<String> {
    unsafe { Ok(device.OpenPropertyStore(STGM_READ)?.GetValue(key)?.to_string()) }
}

pub(super) fn label(id: &str) -> WinResult<String> {
    property(&device(id)?, &PKEY_Device_DeviceDesc)
}

fn active_outputs() -> WinResult<Vec<IMMDevice>> {
    unsafe {
        let list = devices()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        (0..list.GetCount()?).map(|i| list.Item(i)).collect()
    }
}

/// The app sessions on an output; system sounds and ended sessions are left out.
fn sessions(device: &IMMDevice) -> WinResult<Vec<IAudioSessionControl2>> {
    unsafe {
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let list = manager.GetSessionEnumerator()?;
        let mut sessions = Vec::new();
        for i in 0..list.GetCount()? {
            let session: IAudioSessionControl2 = list.GetSession(i)?.cast()?;
            let kind = session.IsSystemSoundsSession();
            kind.ok()?;
            if kind != S_OK && session.GetState()? != AudioSessionStateExpired {
                sessions.push(session);
            }
        }
        Ok(sessions)
    }
}

fn app_name(session: &IAudioSessionControl2, process: u32) -> WinResult<String> {
    let name = owned(unsafe { session.GetDisplayName() }?);
    // A name that starts with @ points into a resource file.
    if !name.trim().is_empty() && !name.starts_with('@') {
        return Ok(name.trim().to_string());
    }
    match program(process) {
        Ok(path) => Ok(Path::new(&path).file_stem().map_or(path.clone(), |stem| stem.to_string_lossy().into_owned())),
        // The process is protected, or has just ended.
        Err(e) if [ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER].iter().any(|known| e.code() == known.to_hresult()) => Ok(format!("Process {process}")),
        Err(e) => Err(e),
    }
}

fn program(process: u32) -> WinResult<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process)?;
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let read = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len);
        CloseHandle(handle)?;
        read.map(|()| String::from_utf16_lossy(&path[..len as usize]))
    }
}

/// The outputs Refect can play into, the apps, and the output it plays into now.
pub fn snapshot() -> Result<Snapshot, String> {
    let _com = Com::enter().map_err(unreadable)?;
    read().map(|(snapshot, _)| snapshot).map_err(unreadable)
}

/// Reads a snapshot that also names an app playing around Refect; Windows offers no way to move it.
pub fn sync_snapshot() -> Result<Snapshot, String> {
    let _com = Com::enter().map_err(unreadable)?;
    let (mut snapshot, stray) = read().map_err(unreadable)?;
    snapshot.route_error = stray.map(unrouted);
    Ok(snapshot)
}

fn read() -> WinResult<(Snapshot, Option<String>)> {
    let default_sink = default_output()?;
    let mut devices = active_outputs()?.into_iter().map(|d| Ok((id_of(&d)?, d))).collect::<WinResult<Vec<_>>>()?;
    // An app on several outputs is listed once: where it plays, or else on the default one.
    devices.sort_by_key(|(id, _)| *id != default_sink);
    let (mut outputs, mut apps) = (Vec::new(), Vec::<(bool, AppStream)>::new());
    let (mut playback_sink, mut stray) = (None, None);
    for (id, device) in devices {
        let label = property(&device, &PKEY_Device_DeviceDesc)?;
        let mut running = false;
        for session in sessions(&device)? {
            let (process, active) = unsafe { (session.GetProcessId()?, session.GetState()? == AudioSessionStateActive) };
            running |= active;
            if process == std::process::id() {
                if active && id != default_sink {
                    playback_sink = Some(id.clone());
                }
                continue;
            }
            let name = app_name(&session, process)?;
            if active && id != default_sink && stray.is_none() {
                stray = Some(format!("{name}: it plays into {label}"));
            }
            let listed = apps.iter().position(|(_, a)| a.id == process);
            if listed.is_some_and(|i| apps[i].0 || !active) {
                continue;
            }
            let volume: ISimpleAudioVolume = session.cast()?;
            let (volume, mute) = unsafe { (volume.GetMasterVolume()?, volume.GetMute()?.as_bool()) };
            let app = (active, AppStream { id: process, name, detail: String::new(), volume, mute, sink: id.clone() });
            match listed {
                Some(i) => apps[i] = app,
                None => apps.push(app),
            }
        }
        if id != default_sink {
            outputs.push(OutputDevice { name: id, label, detail: property(&device, &PKEY_Device_FriendlyName)?, running });
        }
    }
    let mut apps: Vec<AppStream> = apps.into_iter().map(|(_, app)| app).collect();
    apps.sort_by_key(|a| a.id);
    Ok((Snapshot { outputs, apps, playback_sink, default_sink, route_error: None }, stray))
}

/// Applies a change to every session of an app.
fn change_app(id: u32, change: impl Fn(&ISimpleAudioVolume) -> WinResult<()>) -> Result<(), String> {
    let _com = Com::enter().map_err(app_failed)?;
    let changed = || -> WinResult<usize> {
        let mut changed = 0;
        for device in active_outputs()? {
            for session in sessions(&device)? {
                if unsafe { session.GetProcessId() }? == id {
                    change(&session.cast()?)?;
                    changed += 1;
                }
            }
        }
        Ok(changed)
    };
    match changed() {
        Ok(0) => Err(app_failed(format!("process {id} plays no audio"))),
        Ok(_) => Ok(()),
        Err(e) => Err(app_failed(e)),
    }
}

pub fn set_app_volume(id: u32, volume: f32) -> Result<(), String> {
    change_app(id, |app| unsafe { app.SetMasterVolume(volume.clamp(0.0, 1.0), std::ptr::null()) })
}

pub fn set_app_mute(id: u32, mute: bool) -> Result<(), String> {
    change_app(id, |app| unsafe { app.SetMute(mute, std::ptr::null()) })
}
