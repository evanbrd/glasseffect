//! Fenêtres d'autres apps en verre (Explorateur, Spotify…) : la fenêtre devient
//! un peu transparente et Windows floute ce qu'il y a derrière.
//! Rien n'est injecté dans les apps : on change seulement le style de leur fenêtre,
//! et on le remet comme avant quand l'app est retirée de la liste.

use super::apps::{class_name, is_app_window, process_path, window_pid};
use super::taskbar::{swca, AccentPolicy, CompositionData, WCA_ACCENT_POLICY};
use std::collections::HashMap;
use std::sync::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowLongPtrW, IsWindow, SetLayeredWindowAttributes, SetWindowLongPtrW,
    GWL_EXSTYLE, LWA_ALPHA, WS_EX_LAYERED,
};

struct Wanted {
    /// Noms d'exe en minuscules (« spotify.exe »).
    apps: Vec<String>,
    /// Opacité des fenêtres, 30 à 100 %.
    opacity: u32,
    dark: bool,
}

static WANTED: Mutex<Option<Wanted>> = Mutex::new(None);
/// Fenêtres déjà en verre : hwnd -> (opacité posée, on avait ajouté WS_EX_LAYERED).
static APPLIED: Mutex<Option<HashMap<isize, (u32, bool)>>> = Mutex::new(None);
/// Exe de chaque fenêtre vue, pour ne pas le redemander à chaque passage.
static EXES: Mutex<Option<HashMap<isize, String>>> = Mutex::new(None);

pub fn set(apps: &[String], opacity: u32, dark: bool) {
    *WANTED.lock().unwrap() = Some(Wanted {
        apps: apps.iter().map(|a| a.to_lowercase()).collect(),
        opacity: opacity.clamp(30, 100),
        dark,
    });
    refresh();
}

/// Lance la surveillance : les nouvelles fenêtres des apps choisies passent en verre.
pub fn start() {
    std::thread::spawn(|| loop {
        refresh();
        std::thread::sleep(std::time::Duration::from_millis(1200));
    });
}

/// Retire le verre de toutes les fenêtres (à la fermeture de GlassEffect).
pub fn clear_all() {
    let mut applied = APPLIED.lock().unwrap();
    for (h, (_, added)) in applied.take().unwrap_or_default() {
        restore(HWND(h as *mut _), added);
    }
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
    let list = &mut *(lparam.0 as *mut Vec<HWND>);
    list.push(hwnd);
    true.into()
}

fn exe_name(hwnd: HWND) -> String {
    let mut exes = EXES.lock().unwrap();
    let map = exes.get_or_insert_with(HashMap::new);
    map.entry(hwnd.0 as isize)
        .or_insert_with(|| {
            process_path(window_pid(hwnd))
                .and_then(|p| p.rsplit(['\\', '/']).next().map(|s| s.to_lowercase()))
                .unwrap_or_default()
        })
        .clone()
}

fn wants(exe: &str, hwnd: HWND, apps: &[String]) -> bool {
    if !apps.iter().any(|a| a == exe) {
        return false;
    }
    // explorer.exe fait aussi le bureau et la barre des tâches : seulement ses dossiers.
    exe != "explorer.exe" || class_name(hwnd) == "CabinetWClass"
}

fn refresh() {
    let (apps, opacity, dark) = match &*WANTED.lock().unwrap() {
        Some(w) => (w.apps.clone(), w.opacity, w.dark),
        None => return,
    };
    let mut list: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut list as *mut _ as isize));
    }
    let own = std::process::id();
    let mut applied = APPLIED.lock().unwrap();
    let applied = applied.get_or_insert_with(HashMap::new);

    // Oublie les fenêtres fermées.
    applied.retain(|h, _| unsafe { IsWindow(Some(HWND(*h as *mut _))).as_bool() });
    if let Some(exes) = EXES.lock().unwrap().as_mut() {
        exes.retain(|h, _| unsafe { IsWindow(Some(HWND(*h as *mut _))).as_bool() });
    }

    for hwnd in list {
        let key = hwnd.0 as isize;
        let already = applied.get(&key).copied();
        if already.is_none() && (!is_app_window(hwnd) || window_pid(hwnd) == own) {
            continue;
        }
        let exe = exe_name(hwnd);
        let want = wants(&exe, hwnd, &apps);
        match (want, already) {
            (true, Some((o, _))) if o == opacity => {}
            (true, prev) => {
                let added = apply(hwnd, opacity, dark, prev.map(|p| p.1));
                applied.insert(key, (opacity, added));
            }
            (false, Some((_, added))) => {
                restore(hwnd, added);
                applied.remove(&key);
            }
            (false, None) => {}
        }
    }
}

fn accent(hwnd: HWND, on: bool, dark: bool) {
    let Some(f) = swca() else { return };
    // ACCENT_ENABLE_BLURBEHIND, voile ABGR très léger.
    let mut accent = AccentPolicy {
        state: if on { 3 } else { 0 },
        flags: 2,
        gradient_color: if dark { 0x30_14_12_12 } else { 0x20_f4_f2_f2 },
        animation_id: 0,
    };
    let mut data = CompositionData {
        attribute: WCA_ACCENT_POLICY,
        data: &mut accent as *mut _ as *mut core::ffi::c_void,
        size: std::mem::size_of::<AccentPolicy>(),
    };
    unsafe {
        f(hwnd, &mut data);
    }
}

/// Renvoie vrai si c'est nous qui avons ajouté WS_EX_LAYERED (à retirer ensuite).
fn apply(hwnd: HWND, opacity: u32, dark: bool, added_before: Option<bool>) -> bool {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let had = ex as u32 & WS_EX_LAYERED.0 != 0;
        let added = added_before.unwrap_or(!had);
        if !had {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
        }
        let alpha = (opacity as f64 / 100.0 * 255.0).round() as u8;
        let _ = SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), alpha, LWA_ALPHA);
        accent(hwnd, true, dark);
        added
    }
}

fn restore(hwnd: HWND, added: bool) {
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return;
        }
        accent(hwnd, false, true);
        let _ = SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 255, LWA_ALPHA);
        if added {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
        }
    }
}
