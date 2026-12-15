//! Le verre : une fenêtre floutée (acrylique) placée juste sous le dock,
//! découpée en rectangle arrondi à la taille du panneau.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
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
pub fn place(glass: HWND, dock: HWND, x: i32, y: i32, w: i32, h: i32, radius: i32) {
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
        let d = radius * 2;
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d);
        // Windows devient propriétaire de la région : pas de DeleteObject.
        SetWindowRgn(glass, Some(rgn), true);
    }
}

pub fn hide(glass: HWND) {
    unsafe {
        let _ = ShowWindow(glass, SW_HIDE);
    }
}
