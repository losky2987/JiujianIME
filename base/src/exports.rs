use std::{ptr, slice, str};

use crate::{config_db::ConfigDb, windows_call};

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

    match ConfigDb::open_default().and_then(|database| database.get(key)) {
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
