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
    if CLASSES.contains(&class.as_str()) && hwnd.0 as isize != super::tray::our_window() {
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

static WANT_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// La barre des tâches doit-elle rester cachée ? (lu à chaque fois que Windows la réaffiche)
pub fn wants_hidden() -> bool {
    WANT_HIDDEN.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn is_taskbar_class(class: &str) -> bool {
    CLASSES.contains(&class)
}

// ---------- Zone de recherche de la barre des tâches ----------
// Windows 11 ouvre la recherche dès que la souris SURVOLE la zone de recherche de sa
// barre des tâches. Notre dock est juste à cet endroit : dès que Windows réaffichait
// sa barre (même un instant), la recherche s'ouvrait toute seule. Tant que la barre
// est cachée, on retire donc cette zone (réglage de l'utilisateur, remis à l'identique ensuite).

mod searchbox {
    use windows::core::{w, PCWSTR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegQueryValueExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE,
    };

    const SEARCH: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Search");
    const OURS: PCWSTR = w!("Software\\GlassEffect");
    const VALUE: PCWSTR = w!("SearchboxTaskbarMode");

    fn open(path: PCWSTR) -> Option<HKEY> {
        let mut key = HKEY::default();
        unsafe {
            RegCreateKeyExW(HKEY_CURRENT_USER, path, None, None, REG_OPTION_NON_VOLATILE, KEY_READ | KEY_WRITE, None, &mut key, None)
        }
        .is_ok()
        .then_some(key)
    }

    fn read(key: HKEY) -> Option<u32> {
        let mut v = 0u32;
        let mut len = 4u32;
        unsafe { RegQueryValueExW(key, VALUE, None, None, Some(&mut v as *mut u32 as *mut u8), Some(&mut len)) }
            .is_ok()
            .then_some(v)
    }

    fn write(key: HKEY, v: u32) {
        unsafe {
            let _ = RegSetValueExW(key, VALUE, None, REG_DWORD, Some(&v.to_le_bytes()));
        }
    }

    fn notify() {
        use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};
        let area = super::super::to_wide("TraySettings");
        unsafe {
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                windows::Win32::Foundation::WPARAM(0),
                windows::Win32::Foundation::LPARAM(area.as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                500,
                None,
            );
        }
    }

    /// Retire la zone de recherche (en gardant l'ancien réglage) ou la remet.
    pub fn set_hidden(hidden: bool) {
        let (Some(search), Some(ours)) = (open(SEARCH), open(OURS)) else { return };
        let saved = read(ours);
        if hidden && saved.is_none() {
            let current = read(search).unwrap_or(1);
            if current != 0 {
                write(ours, current);
                write(search, 0);
                notify();
            }
        } else if !hidden {
            if let Some(old) = saved {
                write(search, old);
                unsafe {
                    let _ = RegDeleteValueW(ours, VALUE);
                }
                notify();
            }
        }
        unsafe {
            let _ = RegCloseKey(search);
            let _ = RegCloseKey(ours);
        }
    }
}

/// Affiche ou cache toutes les barres des tâches.
pub fn set_visible(visible: bool) {
    let was = WANT_HIDDEN.swap(!visible, std::sync::atomic::Ordering::Relaxed);
    if was == visible {
        // Changement d'état : on retire ou remet la zone de recherche une seule fois.
        searchbox::set_hidden(!visible);
    }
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
