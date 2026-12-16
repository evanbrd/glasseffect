//! Redirection de la touche Windows au niveau du clavier (« Scancode Map »).
//! Windows ne voit alors plus jamais de touche Windows : le clavier envoie F24 à la
//! place, que GlassEffect transforme en menu des apps (appui seul) ou rejoue en
//! vrai raccourci Win+… (Win+E, Win+D…). Il faut les droits administrateur pour
//! l'activer ou la retirer, et un redémarrage pour que le clavier la prenne en compte.

use super::to_wide;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_BINARY,
};

const KEY: PCWSTR = w!("SYSTEM\\CurrentControlSet\\Control\\Keyboard Layout");
const VALUE: PCWSTR = w!("Scancode Map");
/// Code clavier de F24 (celui que reçoit Windows à la place de la touche Windows).
pub const VK_F24: u32 = 0x87;

/// Table : touche Windows gauche (E0 5B) et droite (E0 5C) -> F24 (00 76).
fn our_map() -> Vec<u8> {
    let mut v = vec![0u8; 8];
    v.extend(3u32.to_le_bytes()); // 2 redirections + la fin
    v.extend(0xE05B_0076u32.to_le_bytes());
    v.extend(0xE05C_0076u32.to_le_bytes());
    v.extend(0u32.to_le_bytes());
    v
}

fn read() -> Option<Vec<u8>> {
    unsafe {
        let mut key = HKEY::default();
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, KEY, None, KEY_READ, &mut key).ok().ok()?;
        let mut buf = vec![0u8; 256];
        let mut len = buf.len() as u32;
        let res = RegQueryValueExW(key, VALUE, None, None, Some(buf.as_mut_ptr()), Some(&mut len));
        let _ = RegCloseKey(key);
        res.ok().ok()?;
        buf.truncate(len as usize);
        Some(buf)
    }
}

/// La redirection est-elle enregistrée ? (elle agit après le prochain redémarrage)
pub fn is_set() -> bool {
    read().map(|v| v == our_map()).unwrap_or(false)
}

/// Écrit ou retire la redirection. Appelé dans un GlassEffect lancé en administrateur.
pub fn apply(on: bool) -> i32 {
    let current = read();
    if on && current.as_ref().is_some_and(|v| *v != our_map()) {
        return 3; // une autre redirection existe déjà : on n'y touche pas
    }
    if !on && current.as_ref().is_some_and(|v| *v != our_map()) {
        return 0; // ce n'est pas la nôtre
    }
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, KEY, None, KEY_SET_VALUE, &mut key).is_err() {
            return 2;
        }
        let res = if on {
            RegSetValueExW(key, VALUE, None, REG_BINARY, Some(&our_map()))
        } else {
            RegDeleteValueW(key, VALUE)
        };
        let _ = RegCloseKey(key);
        if res.is_ok() || !on { 0 } else { 2 }
    }
}

/// Relance GlassEffect en administrateur pour écrire la redirection, et attend la fin.
pub fn set_elevated(on: bool) -> Result<(), String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let file = to_wide(&exe.to_string_lossy());
    let args = to_wide(if on { "--winkey-remap on" } else { "--winkey-remap off" });
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: 0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info).map_err(|_| "autorisation refusée".to_string())?;
        if info.hProcess.is_invalid() {
            return Ok(());
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 0u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        match code {
            0 => Ok(()),
            3 => Err("une autre redirection du clavier existe déjà".into()),
            _ => Err("écriture impossible".into()),
        }
    }
}
