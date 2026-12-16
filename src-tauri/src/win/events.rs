//! Événements de Windows (fenêtre ouverte, fermée, renommée, passée devant…),
//! pour ne rien vérifier en boucle : le dock ne travaille que quand quelque chose change.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetWindowThreadProcessId, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY,
    EVENT_OBJECT_HIDE, EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND,
    GA_ROOT, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};

static WINDOWS_CHANGED: AtomicBool = AtomicBool::new(true);
static FOREGROUND_CHANGED: AtomicBool = AtomicBool::new(true);
static FOREGROUND: AtomicIsize = AtomicIsize::new(0);

/// Dernière fenêtre passée au premier plan (hors dock).
pub fn foreground() -> isize {
    FOREGROUND.load(Ordering::Relaxed)
}

pub fn set_foreground(hwnd: isize) {
    FOREGROUND.store(hwnd, Ordering::Relaxed);
}

/// Vrai une seule fois après un changement dans la liste des fenêtres.
pub fn take_windows_changed() -> bool {
    WINDOWS_CHANGED.swap(false, Ordering::Relaxed)
}

pub fn take_foreground_changed() -> bool {
    FOREGROUND_CHANGED.swap(false, Ordering::Relaxed)
}

unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.is_invalid() || id_object != OBJID_WINDOW.0 || id_child != 0 {
        return;
    }
    if event == EVENT_SYSTEM_FOREGROUND {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if super::hotkey::win_recent() || is_start_menu(pid) {
            let exe = super::apps::process_path(pid).unwrap_or_else(|| "?(acces refuse)".into());
            let exe = exe.rsplit('\\').next().unwrap_or("").to_string();
            super::hotkey::write_log(&format!(
                "premier plan -> {exe} [{}] \"{}\"",
                super::apps::class_name(hwnd),
                super::apps::window_title(hwnd)
            ));
        }
        // Le menu Démarrer ne doit jamais rester ouvert quand la touche Windows
        // ouvre notre menu : on le referme aussitôt.
        if is_start_menu(pid) {
            super::hotkey::start_menu_appeared();
            return;
        }
        super::hotkey::rehook();
        if pid != std::process::id() {
            FOREGROUND.store(hwnd.0 as isize, Ordering::Relaxed);
            FOREGROUND_CHANGED.store(true, Ordering::Relaxed);
            WINDOWS_CHANGED.store(true, Ordering::Relaxed);
        }
        return;
    }
    // Seules les fenêtres principales comptent (pas les boutons, menus…).
    if GetAncestor(hwnd, GA_ROOT) == hwnd {
        WINDOWS_CHANGED.store(true, Ordering::Relaxed);
    }
}

fn is_start_menu(pid: u32) -> bool {
    let Some(path) = super::apps::process_path(pid) else {
        return false;
    };
    let exe = path.rsplit('\\').next().unwrap_or("").to_ascii_lowercase();
    exe == "startmenuexperiencehost.exe" || exe == "searchhost.exe" || exe == "searchapp.exe"
}

/// À appeler sur un fil qui a une boucle de messages.
pub fn install() {
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let ranges = [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        // DESTROY (0x8001), SHOW (0x8002), HIDE (0x8003) ; pas LOCATIONCHANGE qui arrive sans arrêt.
        (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
        (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
        (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
    ];
    for (min, max) in ranges {
        unsafe {
            SetWinEventHook(min, max, None, Some(on_event), 0, 0, flags);
        }
    }
}
