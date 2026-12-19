//! Aperçus en direct des fenêtres (miniatures DWM) dessinés dans la fenêtre du dock.

use super::hwnd_from_raw;
use std::collections::HashMap;
use std::sync::Mutex;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};

/// Fenêtre source -> miniature enregistrée.
static THUMBS: Mutex<Option<HashMap<isize, isize>>> = Mutex::new(None);

/// Une zone (pixels physiques, dans la fenêtre du dock) où dessiner une fenêtre.
pub struct Slot {
    pub hwnd: isize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Montre exactement ces aperçus (les autres sont retirés).
pub fn show(dock: HWND, slots: &[Slot]) {
    let mut guard = THUMBS.lock().unwrap();
    let map = guard.get_or_insert_with(HashMap::new);
    let wanted: Vec<isize> = slots.iter().map(|s| s.hwnd).collect();
    map.retain(|src, th| {
        let keep = wanted.contains(src);
        if !keep {
            unsafe {
                let _ = DwmUnregisterThumbnail(*th);
            }
        }
        keep
    });
    for s in slots {
        let th = match map.get(&s.hwnd) {
            Some(&t) => t,
            None => match unsafe { DwmRegisterThumbnail(dock, hwnd_from_raw(s.hwnd)) } {
                Ok(t) => {
                    map.insert(s.hwnd, t);
                    t
                }
                Err(_) => continue,
            },
        };
        // Garde les proportions de la fenêtre, centrée dans la zone.
        let (mut w, mut h) = (s.w, s.h);
        if let Ok(size) = unsafe { DwmQueryThumbnailSourceSize(th) } {
            if size.cx > 0 && size.cy > 0 {
                let k = (s.w as f64 / size.cx as f64).min(s.h as f64 / size.cy as f64);
                w = (size.cx as f64 * k).round() as i32;
                h = (size.cy as f64 * k).round() as i32;
            }
        }
        let x = s.x + (s.w - w) / 2;
        let y = s.y + (s.h - h) / 2;
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT { left: x, top: y, right: x + w, bottom: y + h },
            opacity: 255,
            fVisible: true.into(),
            fSourceClientAreaOnly: false.into(),
            ..Default::default()
        };
        unsafe {
            let _ = DwmUpdateThumbnailProperties(th, &props);
        }
    }
}

pub fn hide() {
    if let Some(map) = THUMBS.lock().unwrap().as_mut() {
        for (_, th) in map.drain() {
            unsafe {
                let _ = DwmUnregisterThumbnail(th);
            }
        }
    }
}
