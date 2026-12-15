//! Lancement automatique avec Windows (clé Run de l'utilisateur, sans droits admin).

use super::to_wide;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE: PCWSTR = w!("GlassEffect");

fn open(access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Option<HKEY> {
    let mut key = HKEY::default();
    unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, access, &mut key) }
        .is_ok()
        .then_some(key)
}

pub fn is_enabled() -> bool {
    let Some(key) = open(KEY_READ) else { return false };
    let found = unsafe { RegQueryValueExW(key, VALUE, None, None, None, None) }.is_ok();
    unsafe {
        let _ = RegCloseKey(key);
    }
    found
}

pub fn set_enabled(on: bool) -> Result<(), String> {
    let key = open(KEY_SET_VALUE).ok_or("clé de démarrage inaccessible")?;
    let res = unsafe {
        if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = to_wide(&format!("\"{}\"", exe.display()));
            let bytes = std::slice::from_raw_parts(cmd.as_ptr() as *const u8, cmd.len() * 2);
            RegSetValueExW(key, VALUE, None, REG_SZ, Some(bytes))
        } else {
            RegDeleteValueW(key, VALUE)
        }
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    if on {
        res.ok().map_err(|e| e.message())
    } else {
        Ok(())
    }
}
