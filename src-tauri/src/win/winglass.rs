//! Les versions 0.1.37 à 0.1.42 pouvaient mettre en verre les fenêtres de l'Explorateur
//! et de Spotify. Evan n'en veut pas : au démarrage, on remet ces fenêtres normales.

use super::apps::{class_name, process_path, window_pid};
use super::taskbar::{swca, AccentPolicy, CompositionData, WCA_ACCENT_POLICY};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, GWL_EXSTYLE,
    LWA_ALPHA, WS_EX_LAYERED,
};

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
    let list = &mut *(lparam.0 as *mut Vec<HWND>);
    list.push(hwnd);
    true.into()
}

pub fn reset_old_glass() {
    let mut list: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut list as *mut _ as isize));
    }
    for hwnd in list {
        let explorer = class_name(hwnd) == "CabinetWClass";
        let spotify = !explorer
            && process_path(window_pid(hwnd))
                .map(|p| p.to_lowercase().ends_with("\\spotify.exe"))
                .unwrap_or(false);
        if !explorer && !spotify {
            continue;
        }
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if ex as u32 & WS_EX_LAYERED.0 == 0 {
                continue;
            }
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            if explorer {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
            }
            if let Some(f) = swca() {
                let mut accent = AccentPolicy { state: 0, flags: 0, gradient_color: 0, animation_id: 0 };
                let mut data = CompositionData {
                    attribute: WCA_ACCENT_POLICY,
                    data: &mut accent as *mut _ as *mut core::ffi::c_void,
                    size: std::mem::size_of::<AccentPolicy>(),
                };
                f(hwnd, &mut data);
            }
        }
    }
}
