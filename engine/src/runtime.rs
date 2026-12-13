use crate::dictionary::Dictionary;
use crate::{Error, learning};
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{self, NonNull};

// The shared loader is needed before Base can be called. SQLite and the file mapping
// are accessed exclusively through the loaded DLL's C ABI.
#[path = "../../base/src/windows_call/library.rs"]
mod library;
use library::Library;

#[cfg(target_arch = "x86_64")]
const ARCH: &str = "AMD64";
#[cfg(target_arch = "aarch64")]
const ARCH: &str = "ARM64";

type Handle = *mut c_void;
type Open = unsafe extern "C" fn(*const u16, usize) -> Handle;
type Close = unsafe extern "C" fn(Handle);
type Bytes = unsafe extern "C" fn(Handle, *mut usize) -> *const u8;
type Read = unsafe extern "C" fn(Handle, *const u8, usize, *mut u8, usize) -> isize;
type CompareExchange =
    unsafe extern "C" fn(Handle, *const u8, usize, *const u8, usize, *const u8, usize) -> isize;
type NumLock = unsafe extern "C" fn() -> i32;
type ActivateInputProfile = unsafe extern "C" fn(*const u8, usize) -> i32;

struct Resource {
    handle: NonNull<c_void>,
    close: Close,
}

impl Drop for Resource {
    fn drop(&mut self) {
        unsafe { (self.close)(self.handle.as_ptr()) };
    }
}

pub struct Base {
    _mapping: Resource,
    database: Resource,
    bytes: NonNull<u8>,
    length: usize,
    read: Read,
    compare_exchange: CompareExchange,
    num_lock: NumLock,
    activate_input_profile: ActivateInputProfile,
    _library: Library,
}

impl Base {
    pub fn open(anchor: *const c_void, config_dir: &[u16]) -> Result<Self, Error> {
        let module = library::containing_module(anchor).map_err(|_| Error::Base)?;
        let directory = module.parent().ok_or(Error::Base)?;
        Self::open_in(directory, config_dir)
    }

    pub fn open_in(directory: &Path, config_dir: &[u16]) -> Result<Self, Error> {
        let library = Library::open(&directory.join(format!("JiujianIME.Base.{ARCH}.dll")))
            .map_err(|_| Error::Base)?;
        let (
            map_open,
            map_close,
            bytes,
            config_open,
            config_close,
            read,
            compare_exchange,
            num_lock,
            activate_input_profile,
        ): (
            Open,
            Close,
            Bytes,
            Open,
            Close,
            Read,
            CompareExchange,
            NumLock,
            ActivateInputProfile,
        ) = unsafe {
            (|| {
                Ok::<_, std::io::Error>((
                    library.symbol(c"jiujianime_base_map_open")?,
                    library.symbol(c"jiujianime_base_map_close")?,
                    library.symbol(c"jiujianime_base_map_bytes")?,
                    library.symbol(c"jiujianime_base_config_open")?,
                    library.symbol(c"jiujianime_base_config_close")?,
                    library.symbol(c"jiujianime_base_config_read")?,
                    library.symbol(c"jiujianime_base_config_compare_exchange")?,
                    library.symbol(c"jiujianime_base_num_lock_enabled")?,
                    library.symbol(c"jiujianime_base_activate_input_profile")?,
                ))
            })()
        }
        .map_err(|_| Error::Base)?;
        let path = directory.join(format!("JiujianIME.Engine.{ARCH}.dict"));
        let path: Vec<u16> = path.as_os_str().encode_wide().collect();
        let mapping = Resource {
            handle: NonNull::new(unsafe { map_open(path.as_ptr(), path.len()) })
                .ok_or(Error::Dictionary)?,
            close: map_close,
        };
        let mut length = 0;
        let data = unsafe { bytes(mapping.handle.as_ptr(), &mut length) };
        let data = NonNull::new(data.cast_mut()).ok_or(Error::Dictionary)?;
        if length == 0 || length > isize::MAX as usize {
            return Err(Error::Dictionary);
        }
        let mapped = unsafe { std::slice::from_raw_parts(data.as_ptr(), length) };
        Dictionary::open(mapped).ok_or(Error::Dictionary)?;
        let path = if config_dir.is_empty() {
            ptr::null()
        } else {
            config_dir.as_ptr()
        };
        let database = Resource {
            handle: NonNull::new(unsafe { config_open(path, config_dir.len()) })
                .ok_or(Error::Config)?,
            close: config_close,
        };
        Ok(Self {
            _mapping: mapping,
            database,
            bytes: data,
            length,
            read,
            compare_exchange,
            num_lock,
            activate_input_profile,
            _library: library,
        })
    }

    pub fn dictionary(&self) -> Dictionary<'_> {
        let bytes = unsafe { std::slice::from_raw_parts(self.bytes.as_ptr(), self.length) };
        Dictionary::view(bytes)
    }

    pub fn num_lock_enabled(&self) -> bool {
        unsafe { (self.num_lock)() != 0 }
    }

    pub fn activate_input_profile(&self, tip: &str) -> bool {
        unsafe { (self.activate_input_profile)(tip.as_ptr(), tip.len()) == 1 }
    }

    pub fn get(&self, key: &str) -> Result<Option<String>, Error> {
        let mut output = Vec::new();
        for _ in 0..8 {
            let size = unsafe {
                (self.read)(
                    self.database.handle.as_ptr(),
                    key.as_ptr(),
                    key.len(),
                    output.as_mut_ptr(),
                    output.len(),
                )
            };
            if size == -1 {
                return Ok(None);
            }
            let size = usize::try_from(size).map_err(|_| Error::Config)?;
            if size > learning::MAX_BYTES {
                return Err(Error::Config);
            }
            if size <= output.len() {
                output.truncate(size);
                return String::from_utf8(output)
                    .map(Some)
                    .map_err(|_| Error::Config);
            }
            output.resize(size, 0);
        }
        Err(Error::Conflict)
    }

    pub fn compare_exchange(
        &self,
        key: &str,
        expected: Option<&str>,
        value: &str,
    ) -> Result<bool, Error> {
        let (ptr, length) = expected.map_or((ptr::null(), 0), |text| (text.as_ptr(), text.len()));
        match unsafe {
            (self.compare_exchange)(
                self.database.handle.as_ptr(),
                key.as_ptr(),
                key.len(),
                ptr,
                length,
                value.as_ptr(),
                value.len(),
            )
        } {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Error::Config),
        }
    }
}
