use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use std::{ptr, slice, str};

use crate::{config_db::ConfigDb, windows_call};
use windows_call::mapped_file::MappedFile;

const NOT_FOUND: isize = -1;
const INVALID_ARGUMENT: isize = -2;
const DATABASE_ERROR: isize = -3;

pub(super) unsafe fn utf8<'a>(data: *const u8, length: usize) -> Option<&'a str> {
    if length == 0 {
        return Some("");
    }
    if data.is_null() || length > isize::MAX as usize {
        return None;
    }
    str::from_utf8(unsafe { slice::from_raw_parts(data, length) }).ok()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_config_get(
    key: *const u8,
    key_length: usize,
    output: *mut u8,
    capacity: usize,
) -> isize {
    let Some(key) = (unsafe { utf8(key, key_length) }) else {
        return INVALID_ARGUMENT;
    };
    if output.is_null() && capacity != 0 {
        return INVALID_ARGUMENT;
    }

    read_setting(
        ConfigDb::open_default().and_then(|database| database.get(key)),
        output,
        capacity,
    )
}

fn read_setting(
    value: Result<Option<String>, crate::config_db::ConfigDbError>,
    output: *mut u8,
    capacity: usize,
) -> isize {
    match value {
        Ok(Some(value)) => {
            if capacity >= value.len() && !output.is_null() {
                unsafe { ptr::copy_nonoverlapping(value.as_ptr(), output, value.len()) };
            }
            value.len() as isize
        }
        Ok(None) => NOT_FOUND,
        Err(_) => DATABASE_ERROR,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_config_set(
    key: *const u8,
    key_length: usize,
    value: *const u8,
    value_length: usize,
) -> isize {
    let (Some(key), Some(value)) = (unsafe { (utf8(key, key_length), utf8(value, value_length)) })
    else {
        return INVALID_ARGUMENT;
    };
    match ConfigDb::open_default().and_then(|database| database.set(key, value)) {
        Ok(()) => 0,
        Err(_) => DATABASE_ERROR,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_config_remove(key: *const u8, key_length: usize) -> isize {
    let Some(key) = (unsafe { utf8(key, key_length) }) else {
        return INVALID_ARGUMENT;
    };
    match ConfigDb::open_default().and_then(|database| database.remove(key)) {
        Ok(true) => 0,
        Ok(false) => NOT_FOUND,
        Err(_) => DATABASE_ERROR,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_config_open(
    directory: *const u16,
    length: usize,
) -> *mut ConfigDb {
    let database = if directory.is_null() && length == 0 {
        ConfigDb::open_default()
    } else {
        let Some(directory) = (unsafe { wide_path(directory, length) }) else {
            return ptr::null_mut();
        };
        ConfigDb::open_in(directory)
    };
    database.map_or(ptr::null_mut(), |database| {
        Box::into_raw(Box::new(database))
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_config_read(
    database: *const ConfigDb,
    key: *const u8,
    key_length: usize,
    output: *mut u8,
    capacity: usize,
) -> isize {
    let (Some(database), Some(key)) = (unsafe { (database.as_ref(), utf8(key, key_length)) })
    else {
        return INVALID_ARGUMENT;
    };
    if output.is_null() && capacity != 0 {
        return INVALID_ARGUMENT;
    }
    read_setting(database.get(key), output, capacity)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_config_compare_exchange(
    database: *const ConfigDb,
    key: *const u8,
    key_length: usize,
    expected: *const u8,
    expected_length: usize,
    value: *const u8,
    value_length: usize,
) -> isize {
    let (Some(database), Some(key), Some(value)) = (unsafe {
        (
            database.as_ref(),
            utf8(key, key_length),
            utf8(value, value_length),
        )
    }) else {
        return INVALID_ARGUMENT;
    };
    let expected = if expected.is_null() && expected_length == 0 {
        None
    } else {
        let Some(expected) = (unsafe { utf8(expected, expected_length) }) else {
            return INVALID_ARGUMENT;
        };
        Some(expected)
    };
    match database.compare_exchange(key, expected, value) {
        Ok(changed) => isize::from(changed),
        Err(_) => DATABASE_ERROR,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_config_close(database: *mut ConfigDb) {
    if !database.is_null() {
        unsafe { drop(Box::from_raw(database)) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn jiujianime_base_numpad_digit(virtual_key: u32) -> i32 {
    windows_call::numpad_digit(virtual_key).map_or(-1, i32::from)
}

#[unsafe(no_mangle)]
pub extern "C" fn jiujianime_base_keyboard_layout(thread_id: u32) -> usize {
    windows_call::keyboard_layout(thread_id).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn jiujianime_base_num_lock_enabled() -> i32 {
    i32::from(windows_call::num_lock_enabled())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_activate_input_profile(
    tip: *const u8,
    length: usize,
) -> i32 {
    let Some(tip) = (unsafe { utf8(tip, length) }) else {
        return -1;
    };
    match windows_call::ime::activate_input_profile(tip) {
        Ok(active) => i32::from(active),
        Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => -1,
        Err(_) => -2,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_map_open(
    path: *const u16,
    length: usize,
) -> *mut MappedFile {
    let Some(path) = (unsafe { wide_path(path, length) }) else {
        return ptr::null_mut();
    };
    MappedFile::open(Path::new(&path))
        .map_or(ptr::null_mut(), |mapping| Box::into_raw(Box::new(mapping)))
}

unsafe fn wide_path(path: *const u16, length: usize) -> Option<OsString> {
    if path.is_null() || length == 0 || length > isize::MAX as usize / 2 {
        return None;
    }
    let path = unsafe { slice::from_raw_parts(path, length) };
    (!path.contains(&0)).then(|| OsString::from_wide(path))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_map_bytes(
    mapping: *const MappedFile,
    length: *mut usize,
) -> *const u8 {
    let (Some(mapping), Some(length)) = (unsafe { (mapping.as_ref(), length.as_mut()) }) else {
        return ptr::null();
    };
    let bytes = mapping.as_bytes();
    *length = bytes.len();
    bytes.as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn jiujianime_base_map_close(mapping: *mut MappedFile) {
    if !mapping.is_null() {
        unsafe { drop(Box::from_raw(mapping)) };
    }
}
