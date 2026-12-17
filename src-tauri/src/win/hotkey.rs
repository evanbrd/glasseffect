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

static ENABLED: AtomicBool = AtomicBool::new(true);
/// Notre menu des apps est ouvert : on lui envoie les frappes nous-mêmes, sans
/// jamais faire passer le dock au premier plan (c'est ce qui réveillait le menu Démarrer).
static CAPTURE: AtomicBool = AtomicBool::new(false);
static ON_KEY: OnceLock<Box<dyn Fn(String) + Send + Sync>> = OnceLock::new();
const WM_TYPED: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 7;
const WM_WIN_UP: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 8;

pub fn set_capture(on: bool) {
    CAPTURE.store(on, Ordering::Relaxed);
}

pub fn set_key_handler(f: impl Fn(String) + Send + Sync + 'static) {
    let _ = ON_KEY.set(Box::new(f));
}

/// Nom de touche (comme en JavaScript) ou caractère tapé.
fn key_text(vk: u32, scan: u32, shift: bool, caps: bool, altgr: bool) -> Option<String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, ToUnicodeEx};
    let named = match vk {
        0x08 => "Backspace",
        0x0D => "Enter",
        0x1B => "Escape",
        0x25 => "ArrowLeft",
        0x26 => "ArrowUp",
        0x27 => "ArrowRight",
        0x28 => "ArrowDown",
        0x2E => "Delete",
        0x09 => "Tab",
        _ => "",
    };
    if !named.is_empty() {
        return Some(format!("{}{named}", if shift { "+" } else { "" }));
    }
    let mut state = [0u8; 256];
    if shift {
        state[0x10] = 0x80;
    }
    if caps {
        state[0x14] = 0x01;
    }
    if altgr {
        state[0x11] = 0x80;
        state[0x12] = 0x80;
    }
    let mut buf = [0u16; 8];
    unsafe {
        let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
        let thread = windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(fg, None);
        let layout = GetKeyboardLayout(thread);
        let n = ToUnicodeEx(vk, scan, &state, &mut buf, 0, Some(layout));
        if n > 0 {
            let s = String::from_utf16_lossy(&buf[..n as usize]);
            if s.chars().all(|c| !c.is_control()) {
                return Some(format!("={s}"));
            }
        }
    }
    None
}
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static OTHER_KEY: AtomicBool = AtomicBool::new(false);
/// Un « Windows enfoncée » simulé a vraiment été envoyé (raccourci rejoué) : il faudra
/// envoyer son relâchement. Sans lui, un relâchement seul ouvrirait le menu Démarrer.
static REPLAYED_DOWN: AtomicBool = AtomicBool::new(false);
static CALLBACK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static ON_SCREENSHOT: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Fil « travail » : il reçoit les messages du crochet et fait tout le travail,
/// pour que le crochet clavier réponde toujours tout de suite (sinon Windows
/// l'ignore pour cette touche et le menu Démarrer s'ouvre).
static HOOK_THREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Moment (GetTickCount64) du dernier appui sur Windows qu'on a gardé pour nous.
static LAST_WIN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
const WM_SCREENSHOT: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 3;
const WM_REHOOK: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 4;
const WM_LOG: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 5;
const WM_MASK: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 6;
/// Touche virtuelle non attribuée, sans effet dans les applications.
const VK_MASK: u16 = 0xE8;

fn send_mask() {
    use windows::Win32::UI::Input::KeyboardAndMouse::KEYEVENTF_KEYUP;
    let inputs = [
        key_input(VK_MASK, 0, KEYBD_EVENT_FLAGS(0)),
        key_input(VK_MASK, 0, KEYEVENTF_KEYUP),
    ];
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
    REPLAYED_DOWN.store(true, Ordering::Relaxed);
}

/// Journal de la touche Windows (pour comprendre un menu Démarrer qui s'ouvre
/// quand même) : %LOCALAPPDATA%\GlassEffect\touche-windows.log, 64 Ko au plus.
/// Vrai pendant 3 s après un appui sur Windows (pour noter ce qui se passe ensuite).
pub fn win_recent() -> bool {
    let last = LAST_WIN.load(Ordering::Relaxed);
    last != 0 && now_ms().saturating_sub(last) < 3000
}

// ---------- Dernières touches (pour le journal) ----------
// On garde les 12 dernières frappes, sans les lettres ni les chiffres (« lettre »),
// pour voir quelle touche précède l'ouverture du menu Démarrer.

const RING: usize = 12;
static RING_KEYS: [std::sync::atomic::AtomicU64; RING] = [const { std::sync::atomic::AtomicU64::new(0) }; RING];
static RING_POS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn remember_key(kb: &KBDLLHOOKSTRUCT, msg: u32) {
    let mut vk = kb.vkCode as u64 & 0xff;
    if (0x30..=0x5a).contains(&vk) || (0x60..=0x69).contains(&vk) || vk >= 0xba {
        vk = 0x100; // lettre, chiffre ou signe : on ne note pas laquelle
    }
    let up = (msg == WM_KEYUP || msg == WM_SYSKEYUP) as u64;
    let injected = (kb.flags.0 & LLKHF_INJECTED.0 != 0) as u64;
    let packed = (now_ms() << 20) | (injected << 13) | (up << 12) | vk;
    let i = RING_POS.fetch_add(1, Ordering::Relaxed) % RING;
    RING_KEYS[i].store(packed, Ordering::Relaxed);
}

fn recent_keys() -> String {
    let now = now_ms();
    let mut list: Vec<u64> = RING_KEYS.iter().map(|k| k.load(Ordering::Relaxed)).filter(|&k| k != 0).collect();
    list.sort();
    list.iter()
        .filter(|&&k| now.saturating_sub(k >> 20) < 3000)
        .map(|&k| {
            let vk = k & 0x1ff;
            let name = if vk == 0x100 { "lettre".to_string() } else { format!("{vk:#x}") };
            format!(
                "{}{}{} -{}ms",
                name,
                if k >> 12 & 1 == 1 { "^" } else { "v" },
                if k >> 13 & 1 == 1 { "(simulee)" } else { "" },
                now.saturating_sub(k >> 20)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn write_log(line: &str) {
    use std::io::Write;
    let Ok(base) = std::env::var("LOCALAPPDATA") else { return };
    let dir = std::path::Path::new(&base).join("GlassEffect");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("touche-windows.log");
    if std::fs::metadata(&file).map(|m| m.len() > 64 * 1024).unwrap_or(false) {
        let _ = std::fs::rename(&file, dir.join("touche-windows.old.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
        let _ = writeln!(f, "{} {}", now_ms(), line);
    }
}

/// Note un évènement du crochet sans écrire depuis le crochet lui-même.
fn log_key(what: u32, kb: &KBDLLHOOKSTRUCT, msg: u32) {
    let w = (what as usize) | ((kb.vkCode as usize & 0xff) << 8) | ((kb.flags.0 as usize & 0xff) << 16);
    let l = (msg as isize) | ((kb.dwExtraInfo as isize & 0xffff) << 16);
    post(WM_LOG, WPARAM(w), LPARAM(l));
}

fn describe_log(w: WPARAM, l: LPARAM) -> String {
    let what = match w.0 & 0xff {
        1 => "gardee (appui Win)",
        2 => "gardee (Win seul relache -> notre menu)",
        3 => "laissee (fin de raccourci)",
        4 => "gardee (Win relache sans appui vu)",
        5 => "laissee (Win simulee par nous)",
        6 => "LAISSEE PASSER (option desactivee)",
        _ => "?",
    };
    let vk = (w.0 >> 8) & 0xff;
    let flags = (w.0 >> 16) & 0xff;
    let msg = l.0 & 0xffff;
    let extra = (l.0 >> 16) & 0xffff;
    let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    let mut pid = 0u32;
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(fg, Some(&mut pid)) };
    let exe = super::apps::process_path(pid).unwrap_or_else(|| "?".into());
    let exe = exe.rsplit('\\').next().unwrap_or("").to_string();
    format!("touche vk={vk:#x} msg={msg:#x} flags={flags:#x} extra={extra:#x} : {what} (devant : {exe} [{}])", super::apps::class_name(fg))
}
/// Dernière réinstallation du crochet (pour le journal).
static LAST_REHOOK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Remet notre crochet en tête de la chaîne : un autre programme (l'explorateur
/// Windows par exemple) peut installer le sien après nous et voir la touche avant.
pub fn rehook() {
    post_hook(WM_REHOOK);
}

/// Fil du crochet clavier.
static KBD_THREAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn post_hook(msg: u32) {
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
            KBD_THREAD.load(Ordering::Relaxed),
            msg,
            WPARAM(0),
            LPARAM(0),
        );
    }
}

/// Marque nos propres frappes simulées, pour les reconnaître dans le crochet.
/// Les frappes simulées par d'autres logiciels sont traitées comme de vraies frappes
/// (sinon un autre programme qui rejoue la touche Windows ouvrait le menu Démarrer).
const OUR_INPUT: usize = 0x4745_4646; // « GEFF »

fn now_ms() -> u64 {
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }
}

/// Le menu Démarrer (ou la recherche) vient de passer devant alors que la touche
/// Windows doit ouvrir notre menu : on le referme aussitôt.
pub fn start_menu_appeared(before: &str) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let last = LAST_WIN.load(Ordering::Relaxed);
    write_log(&format!(
        "MENU DEMARRER apparu (dernier appui vu il y a {} ms, crochet remis en tete il y a {} ms) (on le laisse)\n    avant lui : {before}\n    dernieres touches vues : [{}]",
        now_ms().saturating_sub(last),
        now_ms().saturating_sub(LAST_REHOOK.load(Ordering::Relaxed)),
        recent_keys()
    ));
    // On ne le referme plus avec Échap : le journal montre que ça le faisait revenir en boucle.
    post_hook(WM_REHOOK);
}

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
                dwExtraInfo: OUR_INPUT,
                ..Default::default()
            },
        },
    }
}

/// Rejoue « Windows enfoncée » puis la touche du raccourci (hors du crochet).
fn replay_combo(w: WPARAM, l: LPARAM) {
    let vk = (w.0 & 0xffff) as u16;
    let scan = ((w.0 >> 16) & 0xffff) as u16;
    let mut win_vk = (l.0 & 0xffff) as u16;
    if win_vk as u32 == super::remap::VK_F24 {
        win_vk = VK_LWIN.0;
    }
    if vk == b'L' as u16 {
        // Win+L simulé ne verrouille pas : on verrouille directement.
        unsafe {
            let _ = windows::Win32::System::Shutdown::LockWorkStation();
        }
        return;
    }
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
        remember_key(kb, msg);
        if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT, VK_SNAPSHOT};
            let shift = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
            let snip = kb.vkCode == b'S' as u32 && shift && WIN_DOWN.load(Ordering::Relaxed);
            if kb.vkCode == VK_SNAPSHOT.0 as u32 || snip {
                post(WM_SCREENSHOT, WPARAM(0), LPARAM(0));
            }
        }
    }
    if code >= 0 && !ENABLED.load(Ordering::Relaxed) {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if kb.vkCode == VK_LWIN.0 as u32 || kb.vkCode == VK_RWIN.0 as u32 {
            log_key(6, kb, wparam.0 as u32);
        }
    }
    if code >= 0 && ENABLED.load(Ordering::Relaxed) {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let injected = kb.flags.0 & LLKHF_INJECTED.0 != 0 && kb.dwExtraInfo == OUR_INPUT;
        // F24 = touche Windows redirigée au niveau du clavier (voir remap.rs).
        let is_win = kb.vkCode == VK_LWIN.0 as u32
            || kb.vkCode == VK_RWIN.0 as u32
            || kb.vkCode == super::remap::VK_F24;
        let msg = wparam.0 as u32;
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

        // Menu des apps ouvert : les frappes (sans Ctrl, Alt ni Windows) vont à notre recherche.
        if CAPTURE.load(Ordering::Relaxed) && !injected && !is_win && !WIN_DOWN.load(Ordering::Relaxed) {
            use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState, VK_CAPITAL, VK_LCONTROL, VK_LMENU, VK_RMENU, VK_SHIFT};
            let held = |k: i32| (GetAsyncKeyState(k) as u16 & 0x8000) != 0;
            let altgr = held(VK_RMENU.0 as i32);
            let ctrl = held(VK_LCONTROL.0 as i32) && !altgr;
            let alt = held(VK_LMENU.0 as i32);
            let vk = kb.vkCode;
            let modifier = matches!(vk, 0x10 | 0x11 | 0x12 | 0x14 | 0xA0..=0xA5);
            if !ctrl && !alt && !modifier {
                if down {
                    let shift = held(VK_SHIFT.0 as i32);
                    let caps = (GetKeyState(VK_CAPITAL.0 as i32) & 1) != 0;
                    let packed = (vk as usize & 0xff)
                        | ((kb.scanCode as usize & 0xffff) << 8)
                        | ((shift as usize) << 24)
                        | ((caps as usize) << 25)
                        | ((altgr as usize) << 26);
                    post(WM_TYPED, WPARAM(packed), LPARAM(0));
                }
                return LRESULT(1);
            }
        }
        if !injected && is_win && down {
            // Windows ne voit pas l'appui sur la touche Windows tant qu'on ne sait pas
            // si c'est un raccourci (Win+E…) ou un appui seul (menu du dock).
            // Un relâchement perdu (dock resté longtemps inactif, crochet réinstallé…)
            // laissait la touche « enfoncée » pour toujours : au-delà de 1,5 s sans
            // nouvelle de la touche, c'est un nouvel appui.
            let stale = now_ms().saturating_sub(LAST_WIN.load(Ordering::Relaxed)) > 1500;
            if stale {
                WIN_DOWN.store(false, Ordering::Relaxed);
            }
            if !WIN_DOWN.swap(true, Ordering::Relaxed) {
                OTHER_KEY.store(false, Ordering::Relaxed);
                WIN_VK.store(kb.vkCode, Ordering::Relaxed);
                // Le menu Démarrer arrive parfois à voir la touche malgré tout. On glisse
                // une touche « muette » juste après l'appui : pour lui ce n'est plus un
                // appui seul sur Windows, donc il ne s'ouvre pas.
                post(WM_MASK, WPARAM(0), LPARAM(0));
            }
            LAST_WIN.store(now_ms(), Ordering::Relaxed);
            log_key(1, kb, msg);
            return LRESULT(1);
        }
        if injected && is_win {
            log_key(5, kb, msg);
        }
        if !injected && is_win && up && !WIN_DOWN.load(Ordering::Relaxed) {
            // Relâchement sans appui vu : on le garde aussi, un Win relâché seul
            // peut suffire à ouvrir le menu Démarrer.
            log_key(4, kb, msg);
            return LRESULT(1);
        }
        if !injected && is_win && up && WIN_DOWN.swap(false, Ordering::Relaxed) {
            if OTHER_KEY.load(Ordering::Relaxed) {
                log_key(3, kb, msg);
                if kb.vkCode == super::remap::VK_F24 {
                    // Touche redirigée : Windows a reçu notre « Windows enfoncée » simulée,
                    // on lui envoie le relâchement correspondant.
                    post(WM_WIN_UP, WPARAM(0), LPARAM(0));
                    return LRESULT(1);
                }
                // C'était un raccourci : Windows a reçu notre appui rejoué, il reçoit ce relâchement.
                return CallNextHookEx(None, code, wparam, lparam);
            }
            // Appui seul : Windows n'a rien vu, donc pas de menu Démarrer. On ouvre le nôtre.
            LAST_WIN.store(now_ms(), Ordering::Relaxed);
            log_key(2, kb, msg);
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
    // Fil « travail » : événements de fenêtres + actions demandées par le crochet.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        HOOK_THREAD.store(
            windows::Win32::System::Threading::GetCurrentThreadId(),
            Ordering::Relaxed,
        );
        super::events::install();
        let mut msg = MSG::default();
        // Crée la file de messages avant que le crochet ne poste dedans.
        let _ = windows::Win32::UI::WindowsAndMessaging::PeekMessageW(
            &mut msg,
            None,
            0,
            0,
            windows::Win32::UI::WindowsAndMessaging::PM_NOREMOVE,
        );
        let _ = tx.send(());
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.hwnd.is_invalid() {
                match msg.message {
                    WM_WIN_ALONE => {
                        if let Some(cb) = CALLBACK.get() {
                            cb();
                        }
                        continue;
                    }
                    WM_REPLAY_COMBO => {
                        replay_combo(msg.wParam, msg.lParam);
                        continue;
                    }
                    WM_WIN_UP => {
                        use windows::Win32::UI::Input::KeyboardAndMouse::KEYEVENTF_KEYUP;
                        // Jamais de relâchement seul : Windows y répond en ouvrant Démarrer.
                        if !REPLAYED_DOWN.swap(false, Ordering::Relaxed) {
                            continue;
                        }
                        let up = [key_input(VK_LWIN.0, 0, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP)];
                        SendInput(&up, std::mem::size_of::<INPUT>() as i32);
                        continue;
                    }
                    WM_TYPED => {
                        let w = msg.wParam.0;
                        let text = key_text(
                            (w & 0xff) as u32,
                            ((w >> 8) & 0xffff) as u32,
                            (w >> 24) & 1 == 1,
                            (w >> 25) & 1 == 1,
                            (w >> 26) & 1 == 1,
                        );
                        if let (Some(t), Some(cb)) = (text, ON_KEY.get()) {
                            cb(t);
                        }
                        continue;
                    }
                    WM_MASK => {
                        send_mask();
                        continue;
                    }
                    WM_LOG => {
                        write_log(&describe_log(msg.wParam, msg.lParam));
                        continue;
                    }
                    WM_SCREENSHOT => {
                        if let Some(cb) = ON_SCREENSHOT.get() {
                            cb();
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
    let _ = rx.recv();

    // Fil du crochet clavier : il ne fait rien d'autre, en priorité haute,
    // pour répondre à Windows sans jamais le faire attendre.
    std::thread::spawn(|| unsafe {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
        };
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        use windows::Win32::UI::WindowsAndMessaging::{SetTimer, UnhookWindowsHookEx, WM_TIMER};
        KBD_THREAD.store(
            windows::Win32::System::Threading::GetCurrentThreadId(),
            Ordering::Relaxed,
        );
        let mut current = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0).ok();
        write_log(if current.is_some() { "crochet installe" } else { "ECHEC installation du crochet" });
        // Chaque seconde (et à chaque changement de fenêtre active), on réinstalle le crochet : il repasse en tête (avant ceux
        // d'autres logiciels) et revient si Windows l'avait retiré sans prévenir.
        let _ = SetTimer(None, 0, 1000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.hwnd.is_invalid() && (msg.message == WM_TIMER || msg.message == WM_REHOOK) {
                // Pas pendant un appui sur Windows, pour ne pas perdre son relâchement.
                if !WIN_DOWN.load(Ordering::Relaxed) {
                    if let Ok(new) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0) {
                        if let Some(old) = current.replace(new) {
                            let _ = UnhookWindowsHookEx(old);
                        }
                        LAST_REHOOK.store(now_ms(), Ordering::Relaxed);
                    }
                }
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

/// Passe une fenêtre au premier plan même si Windows bloque normalement ce changement.
/// On n'attache plus notre fil au clavier de l'app au premier plan (AttachThreadInput) :
/// d'après le journal d'Evan, le menu Démarrer s'ouvrait juste après. À la place, on
/// envoie un mouvement de souris nul (notre app devient « la dernière à avoir reçu une
/// action », ce qui l'autorise à passer devant), comme le fait PowerToys.
pub fn force_foreground(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT_MOUSE, MOUSEINPUT, MOUSEEVENTF_MOVE};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};
    unsafe {
        if GetForegroundWindow() == hwnd {
            return;
        }
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: MOUSEEVENTF_MOVE,
                    dwExtraInfo: OUR_INPUT,
                    ..Default::default()
                },
            },
        };
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
        let ok = SetForegroundWindow(hwnd).as_bool();
        write_log(&format!("notre menu passe devant : {}", if ok { "oui" } else { "REFUSE par Windows" }));
    }
}
