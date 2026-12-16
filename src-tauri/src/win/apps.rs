//! Fenêtres ouvertes, lancement et activation des applications.

use super::{hwnd_from_raw, to_wide};
use serde::Serialize;
use std::ffi::c_void;
use windows::core::{PCWSTR, w};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetClassNameW, GetWindow, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    PostMessageW, SetForegroundWindow, ShowWindow, GWL_EXSTYLE, GW_OWNER, SW_MINIMIZE,
    SW_RESTORE, SW_SHOWNORMAL, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

#[derive(Clone, Debug, Serialize)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    /// Chemin de l'exécutable, en minuscules, pour regrouper les fenêtres par app.
    pub exe: String,
    /// Identifiant d'app Windows (AppUserModelID) quand la fenêtre en déclare un :
    /// il sépare les apps web installées (Chrome, Edge) et les apps du Store.
    pub aumid: Option<String>,
}

/// AppUserModelID déclaré par une fenêtre (celui que la barre des tâches utilise).
fn window_aumid(hwnd: HWND) -> Option<String> {
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd).ok()?;
        let value = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let text = PropVariantToStringAlloc(&value).ok()?;
        let s = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const c_void));
        s.filter(|s| !s.is_empty())
    }
}

/// Nom affiché d'une app du dossier shell:AppsFolder.
fn shell_display_name(path: &str) -> Option<String> {
    use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};
    use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let wpath = to_wide(path);
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wpath.as_ptr()), None).ok()?;
        let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let s = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const c_void));
        s.filter(|s| !s.is_empty())
    }
}

const IGNORED_CLASSES: [&str; 6] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
];

pub fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

pub fn window_title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(hwnd, &mut buf) as usize;
        String::from_utf16_lossy(&buf[..n])
    }
}

pub(crate) fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let res = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        res.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
    }
}

/// Une fenêtre qui aurait un bouton dans la barre des tâches classique.
pub(crate) fn is_app_window(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || is_cloaked(hwnd) {
            return false;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let has_owner = GetWindow(hwnd, GW_OWNER).map(|h| !h.is_invalid()).unwrap_or(false);
        if ex & WS_EX_TOOLWINDOW.0 != 0 {
            return false;
        }
        if has_owner && ex & WS_EX_APPWINDOW.0 == 0 {
            return false;
        }
    }
    if unsafe { GetWindowTextLengthW(hwnd) } == 0 {
        return false;
    }
    !IGNORED_CLASSES.contains(&class_name(hwnd).as_str())
}


unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
    let list = &mut *(lparam.0 as *mut Vec<HWND>);
    list.push(hwnd);
    true.into()
}

struct ChildSearch {
    frame_pid: u32,
    found: u32,
}

unsafe extern "system" fn find_uwp_child(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
    let search = &mut *(lparam.0 as *mut ChildSearch);
    let pid = window_pid(hwnd);
    if pid != search.frame_pid && pid != 0 {
        search.found = pid;
        return false.into();
    }
    true.into()
}

/// Les apps du Store tournent dans ApplicationFrameHost.exe : on cherche le vrai processus.
fn real_pid(hwnd: HWND, pid: u32, exe: &str) -> u32 {
    if !exe.ends_with("applicationframehost.exe") {
        return pid;
    }
    let mut search = ChildSearch {
        frame_pid: pid,
        found: 0,
    };
    unsafe {
        let _ = EnumChildWindows(
            Some(hwnd),
            Some(find_uwp_child),
            LPARAM(&mut search as *mut _ as isize),
        );
    }
    if search.found != 0 {
        search.found
    } else {
        pid
    }
}

/// Liste les fenêtres d'applications, de la plus haute à la plus basse.
pub fn list_windows() -> Vec<WindowInfo> {
    let own_pid = std::process::id();
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        );
    }
    let mut handles: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut handles as *mut _ as isize));
    }
    handles
        .into_iter()
        .filter(|&h| is_app_window(h))
        .filter_map(|h| {
            let pid = window_pid(h);
            if pid == own_pid {
                return None;
            }
            // Si Windows refuse de dire quel programme possède la fenêtre (app protégée),
            // on la garde quand même : elle aura sa propre icône.
            let exe = process_path(pid).map(|p| p.to_lowercase()).unwrap_or_default();
            let pid = real_pid(h, pid, &exe);
            let exe = if pid != window_pid(h) {
                process_path(pid).map(|p| p.to_lowercase()).unwrap_or(exe)
            } else {
                exe
            };
            Some(WindowInfo {
                hwnd: h.0 as isize,
                title: window_title(h),
                exe,
                aumid: window_aumid(h),
            })
        })
        .collect()
}

/// Nom lisible d'un exécutable (« Microsoft Edge » plutôt que « msedge »).
pub fn file_description(path: &str) -> Option<String> {
    let wpath = to_wide(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(wpath.as_ptr()), None);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        GetFileVersionInfoW(
            PCWSTR(wpath.as_ptr()),
            None,
            size,
            buf.as_mut_ptr() as *mut c_void,
        )
        .ok()?;
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(
            buf.as_ptr() as *const c_void,
            w!("\\VarFileInfo\\Translation"),
            &mut ptr,
            &mut len,
        )
        .as_bool()
            || len < 4
        {
            return None;
        }
        let lang = *(ptr as *const u16);
        let cp = *(ptr as *const u16).add(1);
        let query = to_wide(&format!(
            "\\StringFileInfo\\{lang:04x}{cp:04x}\\FileDescription"
        ));
        if !VerQueryValueW(
            buf.as_ptr() as *const c_void,
            PCWSTR(query.as_ptr()),
            &mut ptr,
            &mut len,
        )
        .as_bool()
            || len == 0
        {
            return None;
        }
        let slice = std::slice::from_raw_parts(ptr as *const u16, len as usize);
        // Le texte s'arrête au premier zéro : certains exe (Spotify) annoncent une
        // longueur qui déborde sur les données suivantes.
        let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        let s = String::from_utf16_lossy(&slice[..end])
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>()
            .trim()
            .to_string();
        (!s.is_empty()).then_some(s)
    }
}

pub fn display_name(path: &str) -> String {
    if path.starts_with("shell:") {
        if let Some(n) = shell_display_name(path) {
            return n;
        }
    }
    file_description(path).unwrap_or_else(|| {
        std::path::Path::new(path)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string())
    })
}

pub fn launch(path: &str, args: &str) -> Result<(), String> {
    let file = to_wide(path);
    let params = to_wide(args);
    let res = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(file.as_ptr()),
            if args.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(params.as_ptr())
            },
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute renvoie une valeur > 32 quand tout va bien.
    if res.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("impossible de lancer {path}"))
    }
}

pub fn focus(hwnd: isize) {
    let h = hwnd_from_raw(hwnd);
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
}

pub fn minimize(hwnd: isize) {
    unsafe {
        let _ = ShowWindow(hwnd_from_raw(hwnd), SW_MINIMIZE);
    }
}

pub fn close(hwnd: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd_from_raw(hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}


pub fn is_minimized(hwnd: isize) -> bool {
    unsafe { IsIconic(hwnd_from_raw(hwnd)).as_bool() }
}

pub fn foreground_window() -> isize {
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow().0 as isize }
}

/// Position du curseur, en pixels physiques de l'écran.
pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut p = windows::Win32::Foundation::POINT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p).ok()? };
    Some((p.x, p.y))
}

/// Un bouton de la souris est-il enfoncé en ce moment ?
pub fn mouse_button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    unsafe {
        (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0
            || (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0
    }
}

// ---------- Apps en arrière-plan (comme la flèche des icônes cachées) ----------

#[derive(Clone, Debug, Serialize)]
pub struct BackgroundApp {
    pub name: String,
    pub path: String,
}

/// Processus qui ne montrent aucune fenêtre mais en gardent une cachée :
/// c'est le cas des apps réduites dans la zone de notification (Discord, Steam…).
const BG_IGNORED: [&str; 14] = [
    "glasseffect.exe",
    "explorer.exe",
    "msedgewebview2.exe",
    "applicationframehost.exe",
    "conhost.exe",
    "crashpad_handler.exe",
    "dllhost.exe",
    "rundll32.exe",
    "nvcontainer.exe",
    "nvidia share.exe",
    "steamwebhelper.exe",
    "cefsharp.browsersubprocess.exe",
    "update.exe",
    "squirrel.exe",
];

pub fn background_apps() -> Vec<BackgroundApp> {
    use std::collections::{HashMap, HashSet};
    let mut list: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut list as *mut _ as isize));
    }
    let own = std::process::id();
    let mut visible: HashSet<u32> = HashSet::new();
    let mut hidden: HashMap<u32, ()> = HashMap::new();
    for h in list {
        let pid = window_pid(h);
        if pid == own || pid == 0 {
            continue;
        }
        if is_app_window(h) {
            visible.insert(pid);
        } else {
            hidden.insert(pid, ());
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for pid in hidden.keys() {
        if visible.contains(pid) {
            continue;
        }
        let Some(path) = process_path(*pid) else { continue };
        let low = path.to_lowercase();
        let file = low.rsplit('\\').next().unwrap_or("").to_string();
        if low.contains("\\windows\\")
            || low.contains("\\windowsapps\\")
            || low.contains("\\common files\\")
            || BG_IGNORED.contains(&file.as_str())
            || file.contains("helper")
            || file.contains("crash")
            || file.contains("updater")
            || !seen.insert(low.clone())
        {
            continue;
        }
        // Une autre instance du même exe montre déjà une fenêtre (ex. sous-processus) : ignorée.
        out.push(BackgroundApp { name: display_name(&path), path });
    }
    // Un exe dont une autre instance est visible n'est pas « en arrière-plan ».
    let visible_paths: HashSet<String> = visible
        .iter()
        .filter_map(|p| process_path(*p).map(|s| s.to_lowercase()))
        .collect();
    out.retain(|a| !visible_paths.contains(&a.path.to_lowercase()));
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Quitte une app en arrière-plan : on demande d'abord poliment (WM_CLOSE à ses
/// fenêtres cachées), puis on termine le processus s'il est toujours là.
pub fn quit_background(path: &str) {
    use windows::Win32::System::Threading::{TerminateProcess, WaitForSingleObject, PROCESS_TERMINATE, PROCESS_SYNCHRONIZE};
    let target = path.to_lowercase();
    let mut list: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut list as *mut _ as isize));
    }
    let mut pids = std::collections::HashSet::new();
    for h in list {
        let pid = window_pid(h);
        if process_path(pid).map(|p| p.to_lowercase() == target).unwrap_or(false) {
            pids.insert(pid);
            unsafe {
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
    for pid in pids {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) {
                if WaitForSingleObject(h, 1500).0 != 0 {
                    let _ = TerminateProcess(h, 0);
                }
                let _ = CloseHandle(h);
            }
        }
    }
}
