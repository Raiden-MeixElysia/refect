//! Shows a folder in the system's file manager.

use std::path::Path;

#[cfg(windows)]
pub fn show(dir: &Path) -> Result<(), String> {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    use windows::core::{HSTRING, w};
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok().map_err(|e| e.to_string())?;
    let code = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(dir), None, None, SW_SHOWNORMAL) }.0 as usize;
    let error = std::io::Error::last_os_error();
    unsafe { CoUninitialize() };
    // Windows answers with more than 32 when it took the request.
    if code > 32 { Ok(()) } else { Err(format!("{} ({code}): {error}", dir.display())) }
}

#[cfg(not(windows))]
pub fn show(dir: &Path) -> Result<(), String> {
    let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let status = std::process::Command::new(program).arg(dir).status().map_err(|e| format!("{program}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{program} ended with {status}")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_does_not_exist_is_an_error() {
        let absent = std::env::temp_dir().join(format!("refect-absent-{}", std::process::id()));
        assert!(show(&absent).is_err());
    }
}
