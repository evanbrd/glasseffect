//! Tout ce qui parle directement à Windows.

pub mod apps;
pub mod audio;
pub mod autostart;
pub mod media;
pub mod system;
pub mod glass;
pub mod hotkey;
pub mod launcher;
pub mod icons;
pub mod taskbar;

use windows::Win32::Foundation::HWND;

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Convertit le HWND renvoyé par Tauri (autre version du crate `windows`) en le nôtre.
pub fn hwnd_from_raw(raw: isize) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

pub fn window_hwnd(w: &tauri::WebviewWindow) -> Option<HWND> {
    w.hwnd().ok().map(|h| hwnd_from_raw(h.0 as isize))
}
