//! Zone de notification : GlassEffect reçoit aussi les icônes des apps en arrière-plan
//! (Discord, Steam…), comme la flèche de la barre des tâches de Windows.
//!
//! Les apps envoient leurs icônes à la fenêtre de classe « Shell_TrayWnd ». On crée
//! la nôtre, placée devant celle de Windows : chaque message est lu (icône, info-bulle,
//! fenêtre à prévenir) puis transmis tel quel à la barre de Windows, qui continue de
//! tout recevoir. Un clic sur une icône dans le dock est renvoyé à l'app exactement
//! comme Windows le fait : clic droit = le menu de l'app.

use super::apps::{process_path, window_pid};
use super::to_wide;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Mutex;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const SIGNATURE: u32 = 0x3475_3423;
const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 0x1;
const NIF_ICON: u32 = 0x2;
const NIF_TIP: u32 = 0x4;
const NIF_STATE: u32 = 0x8;
const NIF_GUID: u32 = 0x20;
const NIS_HIDDEN: u32 = 0x1;
const NIN_SELECT: u32 = WM_USER;

/// NOTIFYICONDATA tel qu'il voyage entre processus (poignées sur 32 bits).
#[repr(C)]
#[derive(Clone, Copy)]
struct Nid32 {
    cb_size: u32,
    hwnd: u32,
    uid: u32,
    flags: u32,
    callback: u32,
    hicon: u32,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    version: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid: [u8; 16],
    balloon_icon: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TrayData {
    signature: u32,
    message: u32,
    nid: Nid32,
}

struct Icon {
    hwnd: isize,
    uid: u32,
    callback: u32,
    version: u32,
    tip: String,
    hidden: bool,
    image: Option<String>,
    path: String,
    order: u64,
}

#[derive(Serialize, Clone)]
pub struct TrayIcon {
    pub id: String,
    pub tip: String,
    pub image: Option<String>,
    pub path: String,
}

static ICONS: Mutex<Option<HashMap<String, Icon>>> = Mutex::new(None);
static OURS: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static ORDER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn our_window() -> isize {
    OURS.load(std::sync::atomic::Ordering::Relaxed)
}

fn key(nid: &Nid32) -> String {
    if nid.flags & NIF_GUID != 0 && nid.guid.iter().any(|b| *b != 0) {
        nid.guid.iter().map(|b| format!("{b:02x}")).collect()
    } else {
        format!("{}:{}", nid.hwnd, nid.uid)
    }
}

fn text(buf: &[u16]) -> String {
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn handle_tray(data: &TrayData) {
    let nid = &data.nid;
    let k = key(nid);
    let mut guard = ICONS.lock().unwrap();
    let icons = guard.get_or_insert_with(HashMap::new);
    match data.message {
        NIM_DELETE => {
            icons.remove(&k);
            return;
        }
        NIM_ADD | NIM_MODIFY | NIM_SETVERSION => {}
        _ => return,
    }
    if data.message == NIM_MODIFY && !icons.contains_key(&k) && nid.hwnd == 0 {
        return;
    }
    let hwnd = nid.hwnd as i32 as isize;
    let entry = icons.entry(k).or_insert_with(|| Icon {
        hwnd,
        uid: nid.uid,
        callback: 0,
        version: 0,
        tip: String::new(),
        hidden: false,
        image: None,
        path: process_path(window_pid(HWND(hwnd as *mut _))).unwrap_or_default(),
        order: ORDER.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
    });
    if hwnd != 0 {
        entry.hwnd = hwnd;
        entry.uid = nid.uid;
    }
    if data.message == NIM_SETVERSION {
        entry.version = nid.version;
        return;
    }
    if nid.flags & NIF_MESSAGE != 0 {
        entry.callback = nid.callback;
    }
    if nid.flags & NIF_TIP != 0 {
        entry.tip = text(&nid.tip);
    }
    if nid.flags & NIF_STATE != 0 && nid.state_mask & NIS_HIDDEN != 0 {
        entry.hidden = nid.state & NIS_HIDDEN != 0;
    }
    if nid.flags & NIF_ICON != 0 && nid.hicon != 0 {
        let h = HICON(nid.hicon as i32 as isize as *mut _);
        entry.image = super::icons::hicon_png(h);
    }
}

/// La vraie barre de Windows (pas la nôtre).
fn explorer_tray() -> Option<HWND> {
    let class = to_wide("Shell_TrayWnd");
    let ours = our_window();
    let mut after: Option<HWND> = None;
    unsafe {
        loop {
            let h = FindWindowExW(None, after, PCWSTR(class.as_ptr()), PCWSTR::null()).ok()?;
            if h.0 as isize != ours {
                return Some(h);
            }
            after = Some(h);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA {
        let cds = &*(lparam.0 as *const COPYDATASTRUCT);
        if cds.dwData == 1 && !cds.lpData.is_null() && cds.cbData as usize >= 8 {
            let mut data: TrayData = std::mem::zeroed();
            let n = (cds.cbData as usize).min(std::mem::size_of::<TrayData>());
            std::ptr::copy_nonoverlapping(cds.lpData as *const u8, &mut data as *mut _ as *mut u8, n);
            if data.signature == SIGNATURE {
                handle_tray(&data);
            }
        }
        // Tout est transmis à la barre de Windows, qui répond comme d'habitude.
        if let Some(tray) = explorer_tray() {
            let mut result = 0usize;
            let ok = SendMessageTimeoutW(
                tray,
                WM_COPYDATA,
                wparam,
                lparam,
                SMTO_ABORTIFHUNG | SMTO_NORMAL,
                2000,
                Some(&mut result),
            );
            if ok.0 != 0 {
                return LRESULT(if cds.dwData == 1 { 1 } else { result as isize });
            }
        }
        return LRESULT(if cds.dwData == 1 { 1 } else { 0 });
    }
    if msg == WM_TIMER {
        // Rester devant la barre de Windows : c'est la première trouvée qui reçoit les icônes.
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Crée notre « Shell_TrayWnd » et demande aux apps de renvoyer leurs icônes.
/// `bottom` : rectangle (pixels écran) donné aux apps qui cherchent la barre des tâches.
pub fn start(bottom: (i32, i32, i32, i32)) {
    std::thread::spawn(move || unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = to_wide("Shell_TrayWnd");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: module.into(),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let (x, y, w, h) = bottom;
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            PCWSTR(class.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(module.into()),
            None,
        ) else {
            return;
        };
        OURS.store(hwnd.0 as isize, std::sync::atomic::Ordering::Relaxed);
        // Les apps lancées en administrateur peuvent aussi nous envoyer leurs icônes.
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        SetTimer(Some(hwnd), 1, 2000, None);
        // « La barre des tâches vient d'être créée » : chaque app renvoie ses icônes.
        let created = RegisterWindowMessageW(windows::core::w!("TaskbarCreated"));
        let _ = PostMessageW(Some(HWND_BROADCAST), created, WPARAM(0), LPARAM(0));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

/// À la fermeture : on retire notre fenêtre (la barre de Windows a déjà toutes les icônes).
pub fn stop() {
    let h = our_window();
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn list() -> Vec<TrayIcon> {
    let mut guard = ICONS.lock().unwrap();
    let Some(icons) = guard.as_mut() else { return vec![] };
    icons.retain(|_, i| unsafe { IsWindow(Some(HWND(i.hwnd as *mut _))).as_bool() });
    let mut v: Vec<(&String, &Icon)> = icons
        .iter()
        // Les icônes du système (batterie, réseau, son…) appartiennent à explorer.exe :
        // le dock les affiche déjà lui-même, et on ne peut pas les piloter.
        .filter(|(_, i)| !i.hidden && i.callback != 0 && !i.path.to_lowercase().ends_with("\\explorer.exe"))
        .collect();
    v.sort_by_key(|(_, i)| i.order);
    v.into_iter()
        .map(|(k, i)| TrayIcon { id: k.clone(), tip: i.tip.clone(), image: i.image.clone(), path: i.path.clone() })
        .collect()
}

/// Clic sur une icône : `button` = "left", "right" ou "double". (x, y) = écran.
pub fn click(id: &str, button: &str, x: i32, y: i32) {
    let (hwnd, uid, cb, version) = {
        let guard = ICONS.lock().unwrap();
        let Some(i) = guard.as_ref().and_then(|m| m.get(id)) else { return };
        (i.hwnd, i.uid, i.callback, i.version)
    };
    let target = HWND(hwnd as *mut _);
    unsafe {
        // L'app doit pouvoir passer devant pour ouvrir son menu ou sa fenêtre.
        let _ = AllowSetForegroundWindow(window_pid(target));
        let send = |m: u32| {
            let (w, l) = if version >= 4 {
                (
                    ((x as u16 as u32) | ((y as u16 as u32) << 16)) as usize,
                    ((m & 0xffff) | (uid << 16)) as isize,
                )
            } else {
                (uid as usize, m as isize)
            };
            let _ = PostMessageW(Some(target), cb, WPARAM(w), LPARAM(l));
        };
        match button {
            "right" => {
                send(WM_RBUTTONDOWN);
                send(WM_RBUTTONUP);
                if version >= 3 {
                    send(WM_CONTEXTMENU);
                }
            }
            "double" => {
                send(WM_LBUTTONDBLCLK);
                send(WM_LBUTTONUP);
            }
            _ => {
                send(WM_LBUTTONDOWN);
                send(WM_LBUTTONUP);
                if version >= 4 {
                    send(NIN_SELECT);
                }
            }
        }
    }
}

/// Un menu contextuel (classe « #32768 ») est-il affiché ?
pub fn popup_menu_open() -> bool {
    let class = to_wide("#32768");
    unsafe {
        FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null())
            .map(|h| IsWindowVisible(h).as_bool())
            .unwrap_or(false)
    }
}
