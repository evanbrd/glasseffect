//! Verre liquide : capture, en petit, de ce qui se trouve derrière le dock.
//!
//! Le dock et ses verres sont exclus des captures (SetWindowDisplayAffinity),
//! sinon il se verrait lui-même. Pendant une capture d'écran de l'utilisateur,
//! on lève cette exclusion pour que le dock apparaisse bien sur ses images.

use base64::Engine;
use std::ffi::c_void;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    SetStretchBltMode, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    HALFTONE, HGDIOBJ, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
};

pub fn exclude_from_capture(hwnd: HWND, exclude: bool) {
    unsafe {
        let _ = SetWindowDisplayAffinity(
            hwnd,
            if exclude { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE },
        );
    }
}

/// Capture la zone (pixels physiques) réduite `scale` fois, en BMP (data URL).
pub fn grab(x: i32, y: i32, w: i32, h: i32, scale: i32) -> Option<String> {
    if w <= 0 || h <= 0 {
        return None;
    }
    let (ow, oh) = ((w / scale).max(1), (h / scale).max(1));
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: ow,
                biHeight: -oh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let result = match CreateDIBSection(Some(mem), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(dib) if !bits.is_null() => {
                let old = SelectObject(mem, HGDIOBJ(dib.0));
                SetStretchBltMode(mem, HALFTONE);
                let ok = StretchBlt(mem, 0, 0, ow, oh, Some(screen), x, y, w, h, SRCCOPY).as_bool();
                let out = ok.then(|| {
                    let len = (ow * oh * 4) as usize;
                    let px = std::slice::from_raw_parts(bits as *const u8, len);
                    // Rien n'a bougé derrière depuis la dernière capture de cette zone :
                    // on n'envoie pas l'image (moins de travail pour l'interface).
                    if unchanged((x, y, w, h), px) {
                        return "same".to_string();
                    }
                    bmp_data_url(ow, oh, px)
                });
                SelectObject(mem, old);
                let _ = DeleteObject(HGDIOBJ(dib.0));
                out
            }
            _ => None,
        };
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        result
    }
}

/// BMP 32 bits (lignes du haut vers le bas), le plus rapide à produire.
fn bmp_data_url(w: i32, h: i32, bgra: &[u8]) -> String {
    let data_len = bgra.len() as u32;
    let mut b = Vec::with_capacity(54 + bgra.len());
    b.extend_from_slice(b"BM");
    b.extend_from_slice(&(54 + data_len).to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&54u32.to_le_bytes());
    b.extend_from_slice(&40u32.to_le_bytes());
    b.extend_from_slice(&w.to_le_bytes());
    b.extend_from_slice(&(-h).to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    b.extend_from_slice(&data_len.to_le_bytes());
    b.extend_from_slice(&[0u8; 16]);
    let start = b.len();
    b.extend_from_slice(bgra);
    // Alpha à 255 partout : certains décodeurs le prennent en compte.
    for p in b[start..].chunks_exact_mut(4) {
        p[3] = 255;
    }
    format!(
        "data:image/bmp;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(b)
    )
}

/// Empreinte rapide des pixels de chaque zone capturée.
static LAST: std::sync::Mutex<Option<std::collections::HashMap<(i32, i32, i32, i32), u64>>> =
    std::sync::Mutex::new(None);

fn unchanged(zone: (i32, i32, i32, i32), px: &[u8]) -> bool {
    // FNV-1a sur des mots de 64 bits : quelques microsecondes pour une petite image.
    let mut h: u64 = 0xcbf29ce484222325;
    for c in px.chunks_exact(8) {
        h ^= u64::from_le_bytes(c.try_into().unwrap());
        h = h.wrapping_mul(0x100000001b3);
    }
    let mut last = LAST.lock().unwrap();
    let map = last.get_or_insert_with(std::collections::HashMap::new);
    if map.len() > 32 {
        map.clear();
    }
    map.insert(zone, h) == Some(h)
}
