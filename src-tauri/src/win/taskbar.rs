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

// ---------- Barre des tâches Windows en verre ----------
// Même technique que les utilitaires de transparence : on demande à Windows
// de flouter l'arrière-plan des fenêtres de la barre des tâches.

#[repr(C)]
pub(crate) struct AccentPolicy {
    pub state: u32,
    pub flags: u32,
    pub gradient_color: u32,
    pub animation_id: u32,
}

#[repr(C)]
pub(crate) struct CompositionData {
    pub attribute: u32,
    pub data: *mut core::ffi::c_void,
    pub size: usize,
}

pub(crate) type SetWindowCompositionAttribute = unsafe extern "system" fn(HWND, *mut CompositionData) -> i32;

pub(crate) const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

pub(crate) fn swca() -> Option<SetWindowCompositionAttribute> {
    use windows::core::s;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    unsafe {
        let user32 = GetModuleHandleW(windows::core::w!("user32.dll")).ok()?;
        let f = GetProcAddress(user32, s!("SetWindowCompositionAttribute"))?;
        Some(std::mem::transmute::<_, SetWindowCompositionAttribute>(f))
    }
}

/// Applique (ou retire) le verre sur toutes les barres des tâches visibles.
/// Windows remet parfois sa couleur : on rappelle cette fonction régulièrement.
pub fn set_glass(on: bool, dark: bool) {
    let Some(f) = swca() else { return };
    // Couleur ABGR : un voile léger, sombre ou clair.
    let tint = if dark { 0x40_1c_1c_1c } else { 0x30_f0_f0_f0 };
    for h in taskbars() {
        unsafe {
            if !IsWindowVisible(h).as_bool() {
                continue;
            }
            let mut accent = AccentPolicy {
                state: if on { ACCENT_ENABLE_ACRYLICBLURBEHIND } else { ACCENT_DISABLED },
                flags: 2,
                gradient_color: tint,
                animation_id: 0,
            };
            let mut data = CompositionData {
                attribute: WCA_ACCENT_POLICY,
                data: &mut accent as *mut _ as *mut core::ffi::c_void,
                size: std::mem::size_of::<AccentPolicy>(),
            };
            f(h, &mut data);
        }
    }
}
