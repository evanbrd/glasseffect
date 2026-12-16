//! Le verre : une fenêtre floutée (acrylique) placée juste sous le dock,
//! découpée en rectangle arrondi à la taille du panneau.

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{CreatePolygonRgn, CreateRoundRectRgn, SetWindowRgn, WINDING};
use windows::Win32::UI::WindowsAndMessaging::{
    SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_SHOWWINDOW, SW_HIDE,
};

pub fn disable_system_corners(hwnd: HWND) {
    let pref: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_DONOTROUND;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
    }
}

/// Place le verre (coordonnées physiques, écran) juste sous la fenêtre du dock.
/// `shape` : contour libre (points relatifs au coin haut-gauche), sinon rectangle arrondi.
pub fn place(glass: HWND, dock: HWND, x: i32, y: i32, w: i32, h: i32, radius: i32, shape: Option<&[(i32, i32)]>) {
    unsafe {
        let _ = SetWindowPos(
            glass,
            Some(dock),
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
        );
        let rgn = match shape {
            Some(pts) if pts.len() >= 3 => {
                let pts: Vec<POINT> = pts.iter().map(|&(x, y)| POINT { x, y }).collect();
                CreatePolygonRgn(&pts, WINDING)
            }
            _ => {
                let d = radius * 2;
                CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d)
            }
        };
        // Windows devient propriétaire de la région : pas de DeleteObject.
        SetWindowRgn(glass, Some(rgn), true);
    }
}

pub fn hide(glass: HWND) {
    unsafe {
        let _ = ShowWindow(glass, SW_HIDE);
    }
}

/// Flou « verre clair » : un vrai flou de ce qui est derrière, avec un voile très léger
/// (couleur ABGR). Plus transparent que l'acrylique de Windows 11, et sans décalage
/// quand le verre change de taille. Renvoie faux si Windows ne le permet pas.
pub fn set_clear_blur(hwnd: HWND, tint_abgr: u32) -> bool {
    use super::taskbar::{swca, AccentPolicy, CompositionData, WCA_ACCENT_POLICY};
    const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
    let Some(f) = swca() else { return false };
    let mut accent = AccentPolicy {
        state: ACCENT_ENABLE_BLURBEHIND,
        flags: 2,
        gradient_color: tint_abgr,
        animation_id: 0,
    };
    let mut data = CompositionData {
        attribute: WCA_ACCENT_POLICY,
        data: &mut accent as *mut _ as *mut core::ffi::c_void,
        size: std::mem::size_of::<AccentPolicy>(),
    };
    unsafe { f(hwnd, &mut data) != 0 }
}
