//! Safe wrappers for Windows APIs used by the workspace.

use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::{io, ptr, slice};

pub mod ime;
pub mod library;
pub mod mapped_file;
mod text;
pub(crate) use text::system_text_mask;

#[derive(Default)]
#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Default, PartialEq, Eq)]
struct Guid(u32, u16, u16, [u8; 8]);

const LOCAL_APP_DATA: Guid = Guid(
    0xf1b32785,
    0x6fba,
    0x4fcf,
    [0x9d, 0x55, 0x7b, 0x8e, 0x7f, 0x15, 0x70, 0x91],
);

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(
        folder_id: *const Guid,
        flags: u32,
        token: *mut c_void,
        path: *mut *mut u16,
    ) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, mode: u32) -> i32;
    fn CoUninitialize();
    fn CoTaskMemFree(memory: *mut c_void);
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetKeyboardLayout(thread_id: u32) -> *mut c_void;
    fn GetKeyState(virtual_key: i32) -> i16;
    fn GetClientRect(window: *mut c_void, rect: *mut Rect) -> i32;
    fn GetWindowLongPtrW(window: *mut c_void, index: i32) -> isize;
    fn IsIconic(window: *mut c_void) -> i32;
}

pub(crate) fn window_instance(window: *mut c_void) -> io::Result<*mut c_void> {
    let instance = unsafe { GetWindowLongPtrW(window, -6) } as *mut c_void; // GWLP_HINSTANCE
    if instance.is_null() {
        return Err(io::Error::other("The window has no Win32 instance"));
    }
    Ok(instance)
}

pub(crate) fn client_size(window: *mut c_void) -> io::Result<(u32, u32)> {
    if unsafe { IsIconic(window) } != 0 {
        return Ok((0, 0));
    }
    let mut rect = Rect::default();
    if unsafe { GetClientRect(window, &mut rect) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((rect.right.max(0) as u32, rect.bottom.max(0) as u32))
}

/// Returns the current user's LocalAppData known folder.
pub fn local_app_data() -> io::Result<PathBuf> {
    const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;

    // COM may already be initialized with a different apartment on this thread.
    let initialization = unsafe { CoInitializeEx(ptr::null_mut(), 0) };
    if initialization < 0 && initialization != RPC_E_CHANGED_MODE {
        return Err(io::Error::from_raw_os_error(initialization));
    }

    let mut path = ptr::null_mut();
    let result = unsafe { SHGetKnownFolderPath(&LOCAL_APP_DATA, 0, ptr::null_mut(), &mut path) };
    let directory = if result < 0 {
        Err(io::Error::from_raw_os_error(result))
    } else {
        // A successful call supplies a NUL-terminated UTF-16 path.
        let length = unsafe { (0..).take_while(|&offset| *path.add(offset) != 0).count() };
        let wide = unsafe { slice::from_raw_parts(path, length) };
        Ok(PathBuf::from(OsString::from_wide(wide)))
    };

    unsafe {
        CoTaskMemFree(path.cast());
        if initialization >= 0 {
            CoUninitialize();
        }
    }
    directory
}

/// Returns the Windows input locale handle for a thread. Pass zero for the current thread.
pub fn keyboard_layout(thread_id: u32) -> Option<usize> {
    let layout = unsafe { GetKeyboardLayout(thread_id) };
    (!layout.is_null()).then_some(layout as usize)
}

/// Returns the Num Lock toggle state associated with the calling thread's input queue.
pub fn num_lock_enabled() -> bool {
    const VK_NUMLOCK: i32 = 0x90;
    (unsafe { GetKeyState(VK_NUMLOCK) } & 1) != 0
}

/// Converts a VK_NUMPAD0 through VK_NUMPAD9 virtual key into its digit.
pub fn numpad_digit(virtual_key: u32) -> Option<u8> {
    match virtual_key {
        0x60..=0x69 => Some((virtual_key - 0x60) as u8),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_only_numpad_digit_virtual_keys() {
        for digit in 0..=9 {
            assert_eq!(numpad_digit(0x60 + digit), Some(digit as u8));
            assert_eq!(numpad_digit(0x30 + digit), None);
        }
        assert_eq!(numpad_digit(0x6a), None);
    }
}
