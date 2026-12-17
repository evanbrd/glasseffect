//! Icône haute définition d'un fichier ou d'une app, renvoyée en PNG (data URL).
//!
//! Les objets du Shell veulent un fil « STA » : toutes les icônes sont donc extraites
//! sur un seul fil dédié, l'une après l'autre. Si la méthode moderne échoue,
//! on reprend l'icône de l'exécutable directement.

use super::to_wide;
use base64::Engine;
use std::ffi::c_void;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use windows::core::PCWSTR;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SHDefExtractIconW, SIIGBF_BIGGERSIZEOK,
    SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

type Job = (String, i32, Sender<Result<String, String>>);

static WORKER: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();

fn worker() -> Sender<Job> {
    WORKER
        .get_or_init(|| {
            let (tx, rx) = channel::<Job>();
            std::thread::spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
                }
                for (path, size, reply) in rx {
                    let _ = reply.send(extract(&path, size));
                }
            });
            Mutex::new(tx)
        })
        .lock()
        .unwrap()
        .clone()
}

/// Bloque jusqu'à ce que l'icône soit prête (à appeler hors du fil principal).
pub fn icon_data_url(path: &str, size: i32) -> Result<String, String> {
    let (tx, rx) = channel();
    worker()
        .send((path.to_string(), size, tx))
        .map_err(|e| e.to_string())?;
    rx.recv().map_err(|e| e.to_string())?
}

fn extract(path: &str, size: i32) -> Result<String, String> {
    let (w, h, pixels) = shell_image(path, size)
        .ok()
        .filter(|(_, _, px)| px.chunks_exact(4).any(|p| p[3] != 0))
        .or_else(|| exe_icon(path, size))
        .ok_or_else(|| format!("pas d'icône pour {path}"))?;
    to_png_url(w, h, &pixels)
}

fn to_png_url(w: u32, h: u32, pixels: &[u8]) -> Result<String, String> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(pixels).map_err(|e| e.to_string())?;
    }
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(out)
    ))
}

/// Méthode moderne : la même image que l'Explorateur (marche aussi pour les apps du Store).
fn shell_image(path: &str, size: i32) -> windows::core::Result<(u32, u32, Vec<u8>)> {
    unsafe {
        let wpath = to_wide(path);
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wpath.as_ptr()), None)?;
        let hbmp = factory.GetImage(
            SIZE { cx: size, cy: size },
            SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
        )?;
        let res = bitmap_rgba(hbmp);
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        res.ok_or_else(windows::core::Error::empty)
    }
}

/// Méthode de secours : l'icône rangée dans l'exécutable lui-même.
fn exe_icon(path: &str, size: i32) -> Option<(u32, u32, Vec<u8>)> {
    if path.starts_with("shell:") {
        return None;
    }
    unsafe {
        let wpath = to_wide(path);
        let mut icon = HICON::default();
        SHDefExtractIconW(
            PCWSTR(wpath.as_ptr()),
            0,
            0,
            Some(&mut icon),
            None,
            size as u32,
        )
        .ok()
        .ok()?;
        if icon.is_invalid() {
            return None;
        }
        let mut info = ICONINFO::default();
        let res = if GetIconInfo(icon, &mut info).is_ok() {
            let r = bitmap_rgba(info.hbmColor);
            let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
            let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
            r
        } else {
            None
        };
        let _ = DestroyIcon(icon);
        res
    }
}

/// Pixels RGBA (alpha non prémultiplié) d'un bitmap GDI.
unsafe fn bitmap_rgba(hbmp: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    if hbmp.is_invalid() {
        return None;
    }
    let mut bmp = BITMAP::default();
    if GetObjectW(
        HGDIOBJ(hbmp.0),
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bmp as *mut BITMAP as *mut c_void),
    ) == 0
    {
        return None;
    }
    let (w, h) = (bmp.bmWidth, bmp.bmHeight.abs());
    if w <= 0 || h <= 0 {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // lignes du haut vers le bas
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let dc = CreateCompatibleDC(None);
    let lines = GetDIBits(
        dc,
        hbmp,
        0,
        h as u32,
        Some(pixels.as_mut_ptr() as *mut c_void),
        &mut info,
        DIB_RGB_COLORS,
    );
    let _ = DeleteDC(dc);
    if lines == 0 {
        return None;
    }

    // BGRA -> RGBA. Les icônes sont souvent en alpha prémultiplié : on le défait.
    let has_alpha = pixels.chunks_exact(4).any(|p| p[3] != 0);
    let premultiplied = pixels
        .chunks_exact(4)
        .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);
    for p in pixels.chunks_exact_mut(4) {
        p.swap(0, 2);
        if !has_alpha {
            p[3] = 255;
        } else if premultiplied && p[3] > 0 && p[3] < 255 {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    Some((w as u32, h as u32, pixels))
}

/// Image PNG (data URL) d'une icône déjà chargée (icônes de la zone de notification).
pub fn hicon_png(icon: HICON) -> Option<String> {
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(icon, &mut info).ok()?;
        let r = bitmap_rgba(info.hbmColor);
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
        }
        let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
        let (w, h, px) = r?;
        to_png_url(w, h, &px).ok()
    }
}
