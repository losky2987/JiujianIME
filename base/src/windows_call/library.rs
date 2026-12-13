//! Win32 loader helpers, also used to bootstrap the Base DLL.

use std::ffi::{CStr, OsString, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::{io, ptr::NonNull};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn FreeLibrary(module: *mut c_void) -> i32;
    fn GetProcAddress(module: *mut c_void, name: *const i8) -> Option<unsafe extern "system" fn()>;
    fn GetModuleHandleExW(flags: u32, address: *const c_void, module: *mut *mut c_void) -> i32;
    fn GetModuleFileNameW(module: *mut c_void, path: *mut u16, size: u32) -> u32;
}

pub struct Library(NonNull<c_void>);

impl Library {
    pub fn open(path: &Path) -> io::Result<Self> {
        let path = std::path::absolute(path)?;
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        if wide.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "DLL path contains NUL",
            ));
        }
        wide.push(0);
        const DLL_LOAD_DIR_AND_SYSTEM32: u32 = 0x100 | 0x800;
        NonNull::new(unsafe {
            LoadLibraryExW(
                wide.as_ptr(),
                std::ptr::null_mut(),
                DLL_LOAD_DIR_AND_SYSTEM32,
            )
        })
        .map(Self)
        .ok_or_else(io::Error::last_os_error)
    }

    /// The caller must use the exported function's actual signature and retain this library.
    pub unsafe fn symbol<T: Copy>(&self, name: &CStr) -> io::Result<T> {
        let symbol = unsafe { GetProcAddress(self.0.as_ptr(), name.as_ptr()) }
            .ok_or_else(io::Error::last_os_error)?;
        Ok(unsafe { std::mem::transmute_copy(&symbol) })
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.0.as_ptr()) };
    }
}

/// Resolves the DLL or executable containing a known function address in this process.
pub fn containing_module(address: *const c_void) -> io::Result<PathBuf> {
    let mut module = std::ptr::null_mut();
    const FROM_ADDRESS_UNCHANGED_REFCOUNT: u32 = 0x4 | 0x2;
    if unsafe { GetModuleHandleExW(FROM_ADDRESS_UNCHANGED_REFCOUNT, address, &mut module) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0; 260];
    loop {
        let length = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) }
            as usize;
        match length {
            0 => return Err(io::Error::last_os_error()),
            length if length < buffer.len() => {
                return Ok(OsString::from_wide(&buffer[..length]).into());
            }
            _ if buffer.len() >= 32_768 => {
                return Err(io::Error::other(
                    "module path exceeds the Windows path limit",
                ));
            }
            _ => buffer.resize((buffer.len() * 2).min(32_768), 0),
        }
    }
}
