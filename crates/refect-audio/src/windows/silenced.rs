//! The outputs Refect has muted, kept on disk so that none stays muted after a crash or a failed restore.

use super::system;
use refect_core::paths::{cache_dir, write_atomic};
use std::io::ErrorKind;
use std::path::PathBuf;
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Media::Audio::DEVICE_STATE_ACTIVE;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::core::Result as WinResult;

fn file() -> Result<PathBuf, String> {
    Ok(cache_dir()?.join("silenced.txt"))
}

fn read() -> Result<Vec<String>, String> {
    let file = file()?;
    match std::fs::read_to_string(&file) {
        Ok(text) => Ok(text.lines().map(String::from).collect()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("{}: {e}", file.display())),
    }
}

fn write(ids: &[String]) -> Result<(), String> {
    let file = file()?;
    write_atomic(&file, &ids.join("\n")).map_err(|e| format!("{}: {e}", file.display()))
}

pub(super) fn add(id: &str) -> Result<(), String> {
    let mut ids = read()?;
    if !ids.iter().any(|known| known == id) {
        ids.push(id.into());
        write(&ids)?;
    }
    Ok(())
}

pub(super) fn remove(id: &str) -> Result<(), String> {
    let mut ids = read()?;
    if ids.iter().any(|known| known == id) {
        ids.retain(|known| known != id);
        write(&ids)?;
    }
    Ok(())
}

/// Whether Refect left `id` muted, so that its mute is not the user's.
pub(super) fn lists(id: &str) -> Result<bool, String> {
    Ok(read()?.iter().any(|known| known == id))
}

/// Unmutes an output; false when it is not connected.
fn unmute(id: &str) -> Result<bool, String> {
    let still_muted = || -> WinResult<Option<bool>> {
        unsafe {
            let device = match system::device(id) {
                Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(None),
                device => device?,
            };
            if device.GetState()? != DEVICE_STATE_ACTIVE {
                return Ok(None);
            }
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            volume.SetMute(false, std::ptr::null())?;
            Ok(Some(volume.GetMute()?.as_bool()))
        }
    };
    match still_muted().map_err(|e| e.to_string())? {
        Some(true) => Err("the output stays muted".into()),
        unmuted => Ok(unmuted.is_some()),
    }
}

/// Unmutes `id`, which Refect plays into, if Refect left it muted.
pub(super) fn release(id: &str) -> Result<(), String> {
    if !lists(id)? {
        return Ok(());
    }
    let listed = |e: String| format!("{} lists {id}: {e}", file().map_or_else(|e| e, |file| file.display().to_string()));
    if !unmute(id).map_err(listed)? {
        return Err(listed("it is not connected".into()));
    }
    eprintln!("refect: unmuted {id}, which Refect had left muted");
    remove(id)
}

/// Unmutes everything Refect left muted while it captures nothing; an output that is not connected stays listed.
pub(super) fn recover() -> Result<(), String> {
    let ids = read()?;
    let (mut left, mut failures) = (Vec::new(), Vec::new());
    for id in &ids {
        match unmute(id) {
            Ok(true) => {
                eprintln!("refect: unmuted {id}, which Refect had left muted");
                continue;
            }
            Ok(false) => eprintln!("refect: {id} was left muted and is not connected"),
            Err(e) => failures.push(format!("{} lists {id}: {e}", file()?.display())),
        }
        left.push(id.clone());
    }
    if left.len() < ids.len() {
        failures.extend(write(&left).err());
    }
    if failures.is_empty() { Ok(()) } else { Err(failures.join("; ")) }
}
