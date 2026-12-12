//! Shared configuration, Windows and UI infrastructure for JiujianIME.

#[cfg(not(all(
    windows,
    target_env = "msvc",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
compile_error!("JiujianIME Base requires Windows MSVC (AMD64 or ARM64)");

pub mod config_db;
pub mod ui_compose;
pub mod ui_renderer;
pub mod windows_call;

mod exports;
mod ui_exports;
