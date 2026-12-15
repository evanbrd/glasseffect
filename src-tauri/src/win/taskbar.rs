//! Cacher / remontrer la barre des tâches de Windows (écran principal et secondaires).

use super::to_wide;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, IsWindowVisible, ShowWindow, SW_HIDE, SW_SHOWNA,
};

const CLASSES: [&str; 2] = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
    let list = &mut *(lparam.0 as *mut Vec<HWND>);
    let mut buf = [0u16; 64];
    let n = GetClassNameW(hwnd, &mut buf) as usize;
    let class = String::from_utf16_lossy(&buf[..n]);
    if CLASSES.contains(&class.as_str()) {
        list.push(hwnd);
    }
    true.into()
}

fn taskbars() -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut list as *mut _ as isize));
        if list.is_empty() {
            let class = to_wide(CLASSES[0]);
            if let Ok(h) = FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) {
                list.push(h);
            }
        }
    }
    list
}

/// Affiche ou cache toutes les barres des tâches.
pub fn set_visible(visible: bool) {
    for h in taskbars() {
        unsafe {
            let shown = IsWindowVisible(h).as_bool();
            if shown != visible {
                let _ = ShowWindow(h, if visible { SW_SHOWNA } else { SW_HIDE });
            }
        }
    }
}
