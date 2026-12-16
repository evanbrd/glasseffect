//! Touche Windows : appuyée et relâchée seule, elle ouvre le menu des apps du dock
//! au lieu du menu Démarrer. Les raccourcis Win+E, Win+D, etc. marchent toujours.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, VIRTUAL_KEY, VK_LWIN, VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN,
    WM_SYSKEYUP,
};

/// Touche virtuelle non attribuée : l'envoyer « annule » l'ouverture du menu Démarrer.

static ENABLED: AtomicBool = AtomicBool::new(true);
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static OTHER_KEY: AtomicBool = AtomicBool::new(false);
static CALLBACK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static ON_SCREENSHOT: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

static HOOK_THREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static WIN_VK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const WM_WIN_ALONE: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;
const WM_REPLAY_COMBO: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 2;

fn post(msg: u32, w: WPARAM, l: LPARAM) {
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
            HOOK_THREAD.load(Ordering::Relaxed),
            msg,
            w,
            l,
        );
    }
}

fn key_input(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

/// Rejoue « Windows enfoncée » puis la touche du raccourci (hors du crochet).
fn replay_combo(w: WPARAM, l: LPARAM) {
    let vk = (w.0 & 0xffff) as u16;
    let scan = ((w.0 >> 16) & 0xffff) as u16;
    let win_vk = (l.0 & 0xffff) as u16;
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if l.0 & (1 << 16) != 0 {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let inputs = [
        key_input(win_vk, 0, KEYEVENTF_EXTENDEDKEY),
        key_input(vk, scan, flags),
    ];
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Impr. écran ou Win+Maj+S : l'utilisateur fait une capture d'écran.
    if code >= 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let msg = wparam.0 as u32;
        if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT, VK_SNAPSHOT};
            let shift = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
            let snip = kb.vkCode == b'S' as u32 && shift && WIN_DOWN.load(Ordering::Relaxed);
            if kb.vkCode == VK_SNAPSHOT.0 as u32 || snip {
                if let Some(cb) = ON_SCREENSHOT.get() {
                    cb();
                }
            }
        }
    }
    if code >= 0 && ENABLED.load(Ordering::Relaxed) {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let injected = kb.flags.0 & LLKHF_INJECTED.0 != 0;
        let is_win = kb.vkCode == VK_LWIN.0 as u32 || kb.vkCode == VK_RWIN.0 as u32;
        let msg = wparam.0 as u32;
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

        if !injected && is_win && down {
            // Windows ne voit pas l'appui sur la touche Windows tant qu'on ne sait pas
            // si c'est un raccourci (Win+E…) ou un appui seul (menu du dock).
            if !WIN_DOWN.swap(true, Ordering::Relaxed) {
                OTHER_KEY.store(false, Ordering::Relaxed);
                WIN_VK.store(kb.vkCode, Ordering::Relaxed);
            }
            return LRESULT(1);
        }
        if !injected && is_win && up && WIN_DOWN.swap(false, Ordering::Relaxed) {
            if OTHER_KEY.load(Ordering::Relaxed) {
                // C'était un raccourci : Windows a reçu notre appui rejoué, il reçoit ce relâchement.
                return CallNextHookEx(None, code, wparam, lparam);
            }
            // Appui seul : Windows n'a rien vu, donc pas de menu Démarrer. On ouvre le nôtre.
            post(WM_WIN_ALONE, WPARAM(0), LPARAM(0));
            return LRESULT(1);
        }
        if !injected && down && WIN_DOWN.load(Ordering::Relaxed) && !OTHER_KEY.swap(true, Ordering::Relaxed) {
            // Première touche après Windows : on rejoue « Windows enfoncée » puis cette touche,
            // dans le bon ordre, pour que le raccourci fonctionne normalement.
            let packed = (kb.vkCode as usize) | ((kb.scanCode as usize) << 16);
            let extended = kb.flags.0 & LLKHF_EXTENDED.0 != 0;
            let extra = (WIN_VK.load(Ordering::Relaxed) as isize) | if extended { 1 << 16 } else { 0 };
            post(WM_REPLAY_COMBO, WPARAM(packed), LPARAM(extra));
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// Installe le crochet clavier et les événements de fenêtres sur un fil à part
/// (il leur faut une boucle de messages).
pub fn install(
    on_win_key: impl Fn() + Send + Sync + 'static,
    on_screenshot: impl Fn() + Send + Sync + 'static,
) {
    let _ = CALLBACK.set(Box::new(on_win_key));
    let _ = ON_SCREENSHOT.set(Box::new(on_screenshot));
    std::thread::spawn(|| unsafe {
        HOOK_THREAD.store(
            windows::Win32::System::Threading::GetCurrentThreadId(),
            Ordering::Relaxed,
        );
        let _hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0);
        super::events::install();
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.hwnd.is_invalid() && msg.message == WM_WIN_ALONE {
                if let Some(cb) = CALLBACK.get() {
                    cb();
                }
                continue;
            }
            if msg.hwnd.is_invalid() && msg.message == WM_REPLAY_COMBO {
                replay_combo(msg.wParam, msg.lParam);
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

/// Passe une fenêtre au premier plan même si Windows bloque normalement ce changement.
pub fn force_foreground(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
    };
    unsafe {
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let me = GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != me && AttachThreadInput(me, fg_thread, true).as_bool();
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(me, fg_thread, false);
        }
    }
}
