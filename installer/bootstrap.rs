#![windows_subsystem = "windows"]

use std::ffi::{OsString, c_void};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::process::{self, Command};
use std::ptr;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(package_amd64)]
const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
#[cfg(package_arm64)]
const IMAGE_FILE_MACHINE_ARM64: u16 = 0xaa64;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn IsWow64Process2(
        process: *mut c_void,
        process_machine: *mut u16,
        native_machine: *mut u16,
    ) -> i32;
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxW(window: *mut c_void, text: *const u16, caption: *const u16, style: u32) -> i32;
}

fn main() {
    let exit_code = match install() {
        Ok(code) => code,
        Err(error) => {
            let caption: Vec<u16> = "JiujianIME 安装程序\0".encode_utf16().collect();
            let text: Vec<u16> = format!("{error}\0").encode_utf16().collect();
            unsafe { MessageBoxW(ptr::null_mut(), text.as_ptr(), caption.as_ptr(), 0x10) };
            1
        }
    };
    process::exit(exit_code);
}

fn install() -> Result<i32, Box<dyn std::error::Error>> {
    let mut machine = 0;
    let mut process_machine = 0;
    if unsafe { IsWow64Process2(GetCurrentProcess(), &mut process_machine, &mut machine) } == 0 {
        return Err(io::Error::last_os_error().into());
    }

    let payload: &[u8] = match machine {
        #[cfg(package_amd64)]
        IMAGE_FILE_MACHINE_AMD64 => include_bytes!(env!("JIUJIANIME_INSTALLER_AMD64")),
        #[cfg(package_arm64)]
        IMAGE_FILE_MACHINE_ARM64 => include_bytes!(env!("JIUJIANIME_INSTALLER_ARM64")),
        _ => {
            return Err(
                format!("此安装包不包含当前 Windows 架构的组件（0x{machine:04X}）。").into(),
            );
        }
    };

    let mut system = vec![0_u16; 260];
    let length = unsafe { GetSystemDirectoryW(system.as_mut_ptr(), system.len() as u32) } as usize;
    if length == 0 {
        return Err(io::Error::last_os_error().into());
    }
    if length >= system.len() {
        return Err("Windows 系统目录路径过长。".into());
    }
    let msiexec = PathBuf::from(OsString::from_wide(&system[..length])).join("msiexec.exe");

    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let directory = std::env::temp_dir().join(format!("JiujianIME-{}-{timestamp}", process::id()));
    fs::create_dir(&directory)?;
    let package = directory.join("JiujianIME.msi");
    let result = (|| {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&package)?
            .write_all(payload)?;
        Command::new(msiexec).arg("/i").arg(&package).status()
    })();
    let _ = fs::remove_file(package);
    let _ = fs::remove_dir(directory);

    Ok(result?.code().unwrap_or(1))
}
