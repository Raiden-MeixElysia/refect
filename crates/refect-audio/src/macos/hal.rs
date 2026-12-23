//! Core Audio properties, read and checked.

use objc2_core_audio::{
    AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectID, AudioObjectPropertyAddress, AudioObjectPropertyScope,
    AudioObjectPropertySelector, kAudioHardwareBadDeviceError, kAudioHardwareBadObjectError, kAudioHardwareBadPropertySizeError,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal,
};
use objc2_core_foundation::CFString;
use std::ffi::c_void;
use std::fmt;
use std::ptr::{NonNull, null};

/// A failed Core Audio call.
#[derive(Clone, Copy, Debug)]
pub(super) struct HalError {
    what: [u8; 4],
    status: i32,
}

impl fmt::Display for HalError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Core Audio {} returned {}", self.what.escape_ascii(), self.status)
    }
}

impl From<HalError> for String {
    fn from(e: HalError) -> String {
        e.to_string()
    }
}

/// Reads nothing from an object that disappeared after it was found.
pub(super) fn present<T>(read: Result<T, HalError>) -> Result<Option<T>, HalError> {
    match read {
        Ok(value) => Ok(Some(value)),
        Err(e) if [kAudioHardwareBadObjectError, kAudioHardwareBadDeviceError].contains(&e.status) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Turns a status into a result; `what` is a property or a four-letter name for the call.
pub(super) fn check(what: u32, status: i32) -> Result<(), HalError> {
    if status == 0 { Ok(()) } else { Err(HalError { what: what.to_be_bytes(), status }) }
}

fn address(selector: AudioObjectPropertySelector, scope: AudioObjectPropertyScope) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { mSelector: selector, mScope: scope, mElement: kAudioObjectPropertyElementMain }
}

/// Values that Core Audio fills in as plain bytes.
pub(super) trait Plain: Copy + Default {}
impl Plain for u32 {}
impl Plain for i32 {}
impl Plain for f64 {}

pub(super) fn get<T: Plain>(object: AudioObjectID, selector: AudioObjectPropertySelector) -> Result<T, HalError> {
    translate(object, selector, &())
}

/// Reads a property that depends on a qualifier, such as a process id.
pub(super) fn translate<Q, T: Plain>(object: AudioObjectID, selector: AudioObjectPropertySelector, qualifier: &Q) -> Result<T, HalError> {
    let (mut value, mut size) = (T::default(), size_of::<T>() as u32);
    let mut address = address(selector, kAudioObjectPropertyScopeGlobal);
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&mut address),
            size_of::<Q>() as u32,
            std::ptr::from_ref(qualifier).cast(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    };
    check(selector, if status == 0 && size as usize != size_of::<T>() { kAudioHardwareBadPropertySizeError } else { status })?;
    Ok(value)
}

/// The objects in a list property.
pub(super) fn list(
    object: AudioObjectID,
    selector: AudioObjectPropertySelector,
    scope: AudioObjectPropertyScope,
) -> Result<Vec<AudioObjectID>, HalError> {
    let (mut address, mut size) = (address(selector, scope), 0u32);
    check(selector, unsafe { AudioObjectGetPropertyDataSize(object, NonNull::from(&mut address), 0, null(), NonNull::from(&mut size)) })?;
    let room = size;
    let fits = |size: u32| check(selector, if size as usize % size_of::<AudioObjectID>() == 0 && size <= room { 0 } else { kAudioHardwareBadPropertySizeError });
    fits(size)?;
    let mut objects = vec![0; size as usize / size_of::<AudioObjectID>()];
    if let Some(data) = NonNull::new(objects.as_mut_ptr()).filter(|_| size > 0) {
        let status = unsafe {
            AudioObjectGetPropertyData(object, NonNull::from(&mut address), 0, null(), NonNull::from(&mut size), data.cast())
        };
        check(selector, status)?;
        fits(size)?;
        // The list may have become shorter since its size was read.
        objects.truncate(size as usize / size_of::<AudioObjectID>());
    }
    Ok(objects)
}

pub(super) fn string(object: AudioObjectID, selector: AudioObjectPropertySelector) -> Result<String, HalError> {
    let (mut value, mut size) = (std::ptr::null_mut::<CFString>(), size_of::<*mut c_void>() as u32);
    let mut address = address(selector, kAudioObjectPropertyScopeGlobal);
    let status = unsafe {
        AudioObjectGetPropertyData(object, NonNull::from(&mut address), 0, null(), NonNull::from(&mut size), NonNull::from(&mut value).cast())
    };
    let whole = size as usize == size_of::<*mut c_void>();
    check(selector, if status == 0 && !whole { kAudioHardwareBadPropertySizeError } else { status })?;
    // Core Audio hands over ownership of the string.
    let text = NonNull::new(value).map(|value| unsafe { objc2_core_foundation::CFRetained::from_raw(value) });
    Ok(text.map(|text| text.to_string()).unwrap_or_default())
}
