use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr::{self, NonNull};
use std::{io, slice};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateFileMappingW(
        file: *mut c_void,
        attributes: *mut c_void,
        protection: u32,
        high: u32,
        low: u32,
        name: *const u16,
    ) -> *mut c_void;
    fn MapViewOfFile(
        mapping: *mut c_void,
        access: u32,
        high: u32,
        low: u32,
        bytes: usize,
    ) -> *mut c_void;
    fn UnmapViewOfFile(base: *const c_void) -> i32;
    fn CloseHandle(handle: *mut c_void) -> i32;
}

/// A read-only mapping whose underlying file remains open without write sharing.
pub struct MappedFile {
    view: NonNull<u8>,
    length: usize,
    _file: File,
}

impl MappedFile {
    pub fn open(path: &Path) -> io::Result<Self> {
        const FILE_SHARE_READ: u32 = 1;
        const PAGE_READONLY: u32 = 2;
        const FILE_MAP_READ: u32 = 4;
        let file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(path)?;
        let length = file.metadata()?.len();
        if length == 0 || length > isize::MAX as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid mapping length",
            ));
        }
        let length = length as usize;
        let mapping = unsafe {
            CreateFileMappingW(
                file.as_raw_handle(),
                ptr::null_mut(),
                PAGE_READONLY,
                0,
                0,
                ptr::null(),
            )
        };
        if mapping.is_null() {
            return Err(io::Error::last_os_error());
        }
        let view =
            NonNull::new(unsafe { MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, length) }.cast())
                .ok_or_else(io::Error::last_os_error);
        unsafe { CloseHandle(mapping) };
        Ok(Self {
            view: view?,
            length,
            _file: file,
        })
    }

    pub fn as_bytes(&self) -> &[u8] {
        unsafe { slice::from_raw_parts(self.view.as_ptr(), self.length) }
    }
}

impl Drop for MappedFile {
    fn drop(&mut self) {
        unsafe { UnmapViewOfFile(self.view.as_ptr().cast()) };
    }
}
