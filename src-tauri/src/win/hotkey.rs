//! Touche Windows : appuyée et relâchée seule, elle ouvre le menu des apps du dock
//! au lieu du menu Démarrer. Les raccourcis Win+E, Win+D, etc. marchent toujours.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_LWIN,
    VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN,
    WM_SYSKEYUP,
};

/// Touche virtuelle non attribuée : l'envoyer « annule » l'ouverture du menu Démarrer.
const VK_MASK: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

static ENABLED: AtomicBool = AtomicBool::new(true);
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static OTHER_KEY: AtomicBool = AtomicBool::new(false);
static CALLBACK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static ON_SCREENSHOT: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

static HOOK_THREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const WM_WIN_ALONE: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;

/// Rejoue la fin de l'appui sur la touche Windows, précédée d'une touche « masque » :
/// Windows croit alors à un raccourci et n'ouvre pas le menu Démarrer.
fn replay_win_up(win_vk: u16) {
    let key = |vk: VIRTUAL_KEY, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let inputs = [
        key(VK_MASK, Default::default()),
        key(VK_MASK, KEYEVENTF_KEYUP),
        key(VIRTUAL_KEY(win_vk), KEYEVENTF_KEYUP),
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

        if is_win && down && !injected {
            if !WIN_DOWN.swap(true, Ordering::Relaxed) {
                OTHER_KEY.store(false, Ordering::Relaxed);
            }
        } else if is_win && up && !injected {
            let alone = WIN_DOWN.swap(false, Ordering::Relaxed) && !OTHER_KEY.load(Ordering::Relaxed);
            if alone {
                // On garde pour nous ce relâchement : il sera rejoué (avec le masque)
                // juste après, hors du crochet, par le fil du clavier.
                let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                    HOOK_THREAD.load(Ordering::Relaxed),
                    WM_WIN_ALONE,
                    WPARAM(kb.vkCode as usize),
                    LPARAM(0),
                );
                return LRESULT(1);
            }
        } else if down && WIN_DOWN.load(Ordering::Relaxed) && kb.vkCode != VK_MASK.0 as u32 {
            OTHER_KEY.store(true, Ordering::Relaxed);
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
                replay_win_up(msg.wParam.0 as u16);
                if let Some(cb) = CALLBACK.get() {
                    cb();
                }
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
