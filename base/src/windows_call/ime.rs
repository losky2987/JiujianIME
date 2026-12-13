//! Text Services Framework support for Windows input method profiles.

use super::{CoInitializeEx, CoUninitialize, Guid};
use std::ffi::c_void;
use std::io;
use std::ptr::{self, NonNull};

const INPUT_PROCESSOR_PROFILES: Guid = Guid(
    0x33c53a50,
    0xf456,
    0x4884,
    [0xb0, 0x49, 0x85, 0xfd, 0x64, 0x3e, 0xcf, 0xed],
);
const IID_INPUT_PROCESSOR_PROFILES: Guid = Guid(
    0x1f02b6c5,
    0x7842,
    0x4ee6,
    [0x8a, 0x0b, 0x9a, 0x24, 0x18, 0x3a, 0x95, 0xca],
);

#[link(name = "ole32")]
unsafe extern "system" {
    fn CLSIDFromString(text: *const u16, guid: *mut Guid) -> i32;
    fn CoCreateInstance(
        class: *const Guid,
        outer: *mut c_void,
        context: u32,
        interface: *const Guid,
        output: *mut *mut Profiles,
    ) -> i32;
}

#[repr(C)]
struct Profiles {
    methods: *const ProfileMethods,
}

// Slots follow ITfInputProcessorProfiles in the Windows SDK's msctf.h.
#[repr(C)]
struct ProfileMethods {
    _query_interface: usize,
    _add_ref: usize,
    release: unsafe extern "system" fn(*mut Profiles) -> u32,
    _registration_and_defaults: [usize; 7],
    activate: unsafe extern "system" fn(*mut Profiles, *const Guid, u16, *const Guid) -> i32,
    get_active: unsafe extern "system" fn(*mut Profiles, *const Guid, *mut u16, *mut Guid) -> i32,
    _get_description: usize,
    current_language: unsafe extern "system" fn(*mut Profiles, *mut u16) -> i32,
    change_language: unsafe extern "system" fn(*mut Profiles, u16) -> i32,
    _language_list_and_enable: [usize; 3],
    is_enabled:
        unsafe extern "system" fn(*mut Profiles, *const Guid, u16, *const Guid, *mut i32) -> i32,
}

struct Apartment(bool);

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

struct ProfileManager(NonNull<Profiles>);

impl Drop for ProfileManager {
    fn drop(&mut self) {
        let profiles = self.0.as_ptr();
        unsafe { ((*(*profiles).methods).release)(profiles) };
    }
}

struct InputProfile {
    language: u16,
    class: Guid,
    profile: Guid,
}

impl InputProfile {
    fn parse(tip: &str) -> Option<Self> {
        let (language, ids) = tip.split_once(':')?;
        if language.len() != 4 || !language.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        Some(Self {
            language: u16::from_str_radix(language, 16).ok()?,
            class: parse_guid(ids.get(..38)?)?,
            profile: parse_guid(ids.get(38..)?)?,
        })
    }
}

fn parse_guid(text: &str) -> Option<Guid> {
    if text.len() != 38 || !text.is_ascii() || !text.starts_with('{') || !text.ends_with('}') {
        return None;
    }
    let mut buffer = [0; 39];
    for (out, byte) in buffer.iter_mut().zip(text.bytes()) {
        *out = u16::from(byte);
    }
    let mut guid = Guid::default();
    (unsafe { CLSIDFromString(buffer.as_ptr(), &mut guid) } == 0).then_some(guid)
}

/// Activates an installed and enabled TSF profile on the calling input thread.
/// The identifier is a Windows InputMethodTip in LANGID:{CLSID}{PROFILE-GUID} form.
/// Returns false when the selected profile is unavailable.
pub fn activate_input_profile(tip: &str) -> io::Result<bool> {
    let target = InputProfile::parse(tip)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid TSF profile"))?;
    const COINIT_APARTMENTTHREADED: u32 = 2;
    const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;
    let result = unsafe { CoInitializeEx(ptr::null_mut(), COINIT_APARTMENTTHREADED) };
    if result < 0 && result != RPC_E_CHANGED_MODE {
        return Err(io::Error::from_raw_os_error(result));
    }
    let _apartment = Apartment(result >= 0);

    const CLSCTX_INPROC_SERVER: u32 = 1;
    let mut profiles = ptr::null_mut();
    let result = unsafe {
        CoCreateInstance(
            &INPUT_PROCESSOR_PROFILES,
            ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_INPUT_PROCESSOR_PROFILES,
            &mut profiles,
        )
    };
    if result < 0 {
        return Err(io::Error::from_raw_os_error(result));
    }
    let _manager = ProfileManager(
        NonNull::new(profiles)
            .ok_or_else(|| io::Error::other("TSF returned no profile manager"))?,
    );
    let methods = unsafe { &*(*profiles).methods };
    let mut enabled = 0;
    let result = unsafe {
        (methods.is_enabled)(
            profiles,
            &target.class,
            target.language,
            &target.profile,
            &mut enabled,
        )
    };
    if result < 0 {
        return Err(io::Error::from_raw_os_error(result));
    }
    if enabled == 0 {
        return Ok(false);
    }

    let mut current = 0;
    let result = unsafe { (methods.current_language)(profiles, &mut current) };
    if result < 0 {
        return Err(io::Error::from_raw_os_error(result));
    }
    if current == target.language {
        let mut active_language = 0;
        let mut active_profile = Guid::default();
        let result = unsafe {
            (methods.get_active)(
                profiles,
                &target.class,
                &mut active_language,
                &mut active_profile,
            )
        };
        if result == 0 && active_language == target.language && active_profile == target.profile {
            return Ok(true);
        }
    } else {
        let result = unsafe { (methods.change_language)(profiles, target.language) };
        if result < 0 {
            return Err(io::Error::from_raw_os_error(result));
        }
    }

    let result =
        unsafe { (methods.activate)(profiles, &target.class, target.language, &target.profile) };
    if result == 0 {
        return Ok(true);
    }
    if current != target.language {
        // The language switch may already have succeeded even though activation failed.
        unsafe { (methods.change_language)(profiles, current) };
    }
    if result < 0 {
        Err(io::Error::from_raw_os_error(result))
    } else {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_text_service_identifiers_in_language_class_profile_order() {
        let tip =
            "0804:{81D4E9C9-1D3B-41BC-9E6C-4B40BF79E35E}{FA550B04-5AD7-411F-A5AC-CA038EC515D7}";
        let profile = InputProfile::parse(tip).unwrap();
        assert_eq!(profile.language, 0x0804);
        assert_eq!(profile.class.0, 0x81d4e9c9);
        assert_eq!(profile.profile.0, 0xfa550b04);
        for invalid in ["0409:00000409", "Microsoft Pinyin", &tip[..43], "0804:你好"] {
            assert!(InputProfile::parse(invalid).is_none());
        }
    }
}
