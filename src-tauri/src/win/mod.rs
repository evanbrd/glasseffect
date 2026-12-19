//! Tout ce qui parle directement à Windows.

pub mod apps;
pub mod audio;
pub mod autostart;
pub mod capture;
pub mod events;
pub mod media;
pub mod system;
pub mod glass;
pub mod hotkey;
pub mod launcher;
pub mod icons;
pub mod taskbar;
pub mod update;
pub mod remap;
pub mod winglass;
pub mod tray;
pub mod thumbs;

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

/// Même chose pour une fenêtre sans vue web (le verre).
pub fn plain_hwnd(w: &tauri::Window) -> Option<HWND> {
    w.hwnd().ok().map(|h| hwnd_from_raw(h.0 as isize))
}

/// Une fenêtre au premier plan couvre-t-elle tout son écran (jeu, vidéo) ?
/// `dock` : seule une app en plein écran sur l'écran du dock le fait disparaître.
pub fn is_fullscreen(hwnd: isize, dock: Option<HWND>) -> bool {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowRect};
    if hwnd == 0 {
        return false;
    }
    let h = hwnd_from_raw(hwnd);
    unsafe {
        let mut buf = [0u16; 64];
        let n = GetClassNameW(h, &mut buf) as usize;
        let class = String::from_utf16_lossy(&buf[..n]);
        if class == "Progman" || class == "WorkerW" {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() {
            return false;
        }
        let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        if let Some(d) = dock {
            if MonitorFromWindow(d, MONITOR_DEFAULTTONEAREST) != mon {
                return false;
            }
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut info).as_bool() {
            return false;
        }
        let m = info.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}
