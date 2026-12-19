#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod win;

use config::Config;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, RunEvent, State, WebviewWindow,
};
use win::apps::{self, WindowInfo};

/// Hauteur de la bande transparente qui contient le dock (en pixels CSS).
/// Elle laisse de la place au-dessus du panneau pour la loupe et les menus.
const DOCK_STRIP_HEIGHT: f64 = 720.0;

const GLASS_WINDOWS: [&str; 3] = ["glass-dock", "glass-popup", "glass-live"];

#[derive(Clone, Copy, Debug, Default, Deserialize)]
struct CssRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Clone, Copy, Debug)]
struct ScreenRect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl ScreenRect {
    fn contains(&self, (px, py): (i32, i32)) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
}

struct AppState {
    config: Mutex<Config>,
    /// Zone du dock qui doit recevoir la souris ; ailleurs, les clics traversent.
    hit_rect: Mutex<Option<ScreenRect>>,
    /// Un menu est ouvert : on surveille les clics ailleurs plus souvent.
    popup_open: AtomicBool,
    /// Dock caché (une app est en plein écran).
    hidden: AtomicBool,
    /// Touche Windows pressée en plein écran : le dock reste affiché jusque-là
    /// (et tant qu'un menu est ouvert).
    shown_over_fullscreen_until: Mutex<Option<Instant>>,
    /// Capture d'écran de l'utilisateur en cours : le dock doit y apparaître.
    screenshot_until: Mutex<Option<Instant>>,
    icon_cache: Mutex<HashMap<String, String>>,
    /// Liste des apps du menu, gardée quelques secondes.
    app_list: Mutex<Option<(std::time::Instant, Vec<win::launcher::AppEntry>)>>,
}

fn to_screen(dock: &WebviewWindow, r: CssRect) -> Option<ScreenRect> {
    let pos = dock.outer_position().ok()?;
    let scale = dock.scale_factor().ok()?;
    Some(ScreenRect {
        x: pos.x + (r.x * scale).round() as i32,
        y: pos.y + (r.y * scale).round() as i32,
        w: (r.width * scale).round() as i32,
        h: (r.height * scale).round() as i32,
    })
}

// ---------- Commandes appelées par l'interface ----------

#[tauri::command]
fn get_config(state: State<AppState>) -> Config {
    state.config.lock().unwrap().clone()
}

#[tauri::command]
fn save_config(app: AppHandle, state: State<AppState>, config: Config) -> Result<(), String> {
    win::taskbar::set_visible(!config.hide_taskbar);
    if !config.hide_taskbar {
        win::taskbar::set_glass(config.taskbar_glass, config.theme != "light");
    }
    win::hotkey::set_enabled(config.win_key_launcher);
    if let Some(dock) = app.get_webview_window("dock") {
        let _ = place_dock(&dock, &config.monitor);
    }
    apply_theme(&app, &config.theme, config.bg_opacity);
    set_capture_exclusion(&app, config.liquid_glass);
    config::save(&app, &config)?;
    *state.config.lock().unwrap() = config;
    Ok(())
}

#[tauri::command]
async fn list_windows() -> Vec<WindowInfo> {
    tauri::async_runtime::spawn_blocking(apps::list_windows)
        .await
        .unwrap_or_default()
}

/// Fichier où l'icône d'un chemin est gardée entre deux lancements.
fn icon_cache_file(app: &AppHandle, path: &str) -> Option<std::path::PathBuf> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.to_lowercase().hash(&mut h);
    let dir = app.path().app_cache_dir().ok()?.join("icons");
    Some(dir.join(format!("{:016x}.txt", h.finish())))
}

#[tauri::command]
async fn get_icon(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<String, String> {
    if let Some(url) = state.icon_cache.lock().unwrap().get(&path) {
        return Ok(url.clone());
    }
    // Déjà extraite lors d'un lancement précédent : instantané.
    let file = icon_cache_file(&app, &path);
    if let Some(url) = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()) {
        state.icon_cache.lock().unwrap().insert(path, url.clone());
        return Ok(url);
    }
    let p = path.clone();
    let url = tauri::async_runtime::spawn_blocking(move || win::icons::icon_data_url(&p, 96))
        .await
        .map_err(|e| e.to_string())??;
    if let Some(f) = file {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(f, &url);
    }
    state.icon_cache.lock().unwrap().insert(path, url.clone());
    Ok(url)
}

#[tauri::command]
async fn app_name(path: String) -> String {
    tauri::async_runtime::spawn_blocking(move || apps::display_name(&path))
        .await
        .unwrap_or_default()
}

/// Mémoire de WebView2 : « basse » quand le dock est au repos (Windows libère les
/// caches du moteur web), « normale » dès qu'un menu s'ouvre.
#[tauri::command]
fn set_memory_low(app: AppHandle, low: bool) {
    let Some(dock) = app.get_webview_window("dock") else { return };
    let _ = dock.with_webview(move |w| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        };
        use windows_core_wv::Interface;
        unsafe {
            if let Ok(core) = w.controller().CoreWebView2() {
                if let Ok(v19) = core.cast::<ICoreWebView2_19>() {
                    let _ = v19.SetMemoryUsageTargetLevel(if low {
                        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                    } else {
                        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                    });
                }
            }
        }
    });
}

#[derive(Deserialize)]
struct ThumbSlot {
    hwnd: isize,
    rect: CssRect,
}

/// Aperçus en direct des fenêtres (choix de la fenêtre au clic). Vide = tout retirer.
#[tauri::command]
fn show_thumbs(app: AppHandle, slots: Vec<ThumbSlot>) {
    if slots.is_empty() {
        win::thumbs::hide();
        return;
    }
    let Some(dock) = app.get_webview_window("dock") else { return };
    let (Some(h), Ok(scale)) = (win::window_hwnd(&dock), dock.scale_factor()) else { return };
    let px: Vec<win::thumbs::Slot> = slots
        .iter()
        .map(|s| win::thumbs::Slot {
            hwnd: s.hwnd,
            x: (s.rect.x * scale).round() as i32,
            y: (s.rect.y * scale).round() as i32,
            w: (s.rect.width * scale).round() as i32,
            h: (s.rect.height * scale).round() as i32,
        })
        .collect();
    win::thumbs::show(h, &px);
}

#[derive(serde::Serialize)]
struct Battery {
    percent: u8,
    charging: bool,
}

/// Niveau de la batterie, ou rien sur un PC fixe.
#[tauri::command]
fn battery() -> Option<Battery> {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut st = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut st).ok()? };
    // 128 = pas de batterie, 255 = inconnu ; 255 en pourcentage = inconnu aussi.
    if st.BatteryFlag & 128 != 0 || st.BatteryFlag == 255 || st.BatteryLifePercent > 100 {
        return None;
    }
    Some(Battery { percent: st.BatteryLifePercent, charging: st.ACLineStatus == 1 })
}

#[tauri::command]
fn tray_icons() -> Vec<win::tray::TrayIcon> {
    win::tray::list()
}

/// Clic sur une icône de la zone de notification (coordonnées CSS du dock).
#[tauri::command]
fn tray_click(app: AppHandle, id: String, button: String, x: f64, y: f64) {
    let Some(dock) = app.get_webview_window("dock") else { return };
    let Some(p) = to_screen(&dock, CssRect { x, y, width: 0.0, height: 0.0 }) else { return };
    win::tray::click(&id, &button, p.x, p.y);
}

#[tauri::command]
async fn background_apps() -> Vec<apps::BackgroundApp> {
    tauri::async_runtime::spawn_blocking(apps::background_apps)
        .await
        .unwrap_or_default()
}

#[tauri::command]
async fn quit_background_app(path: String) {
    let _ = tauri::async_runtime::spawn_blocking(move || apps::quit_background(&path)).await;
}

#[tauri::command]
fn launch(path: String, args: Option<String>) -> Result<(), String> {
    apps::launch(&path, args.as_deref().unwrap_or(""))
}

/// Clic sur l'icône d'une app ouverte : la ramène devant, ou la réduit si elle y est déjà.
#[tauri::command]
fn activate_app(hwnds: Vec<isize>) {
    let fg = win::events::foreground();
    let in_front = hwnds.contains(&fg) && !apps::is_minimized(fg);
    if in_front {
        if hwnds.len() > 1 {
            // Plusieurs fenêtres : on passe à la suivante.
            let i = hwnds.iter().position(|&h| h == fg).unwrap_or(0);
            let next = hwnds[(i + 1) % hwnds.len()];
            if next != fg {
                apps::focus(next);
                win::events::set_foreground(next);
                return;
            }
        }
        for &h in &hwnds {
            apps::minimize(h);
        }
        win::events::set_foreground(0);
    } else if let Some(&first) = hwnds.first() {
        apps::focus(first);
        win::events::set_foreground(first);
    }
}

#[tauri::command]
fn get_foreground() -> isize {
    win::events::foreground()
}

#[tauri::command]
fn focus_window(hwnd: isize) {
    apps::focus(hwnd);
    win::events::set_foreground(hwnd);
}

#[tauri::command]
fn close_windows(hwnds: Vec<isize>) {
    for h in hwnds {
        apps::close(h);
    }
}

/// L'interface donne la place d'un panneau (dock ou menu) : on y colle un verre.
#[tauri::command]
fn set_glass(
    app: AppHandle,
    state: State<AppState>,
    label: String,
    rect: Option<CssRect>,
    radius: f64,
    shape: Option<Vec<[f64; 2]>>,
) -> Result<(), String> {
    if !GLASS_WINDOWS.contains(&label.as_str()) {
        return Err("verre inconnu".into());
    }
    if state.hidden.load(Ordering::Relaxed) {
        return Ok(());
    }
    let dock = app.get_webview_window("dock").ok_or("dock absent")?;
    let glass = app.get_window(&label).ok_or("verre absent")?;
    let (Some(gh), Some(dh)) = (win::plain_hwnd(&glass), win::window_hwnd(&dock)) else {
        return Err("fenêtre introuvable".into());
    };
    match rect {
        Some(rect) => {
            let r = to_screen(&dock, rect).ok_or("position inconnue")?;
            let scale = dock.scale_factor().map_err(|e| e.to_string())?;
            let pts: Option<Vec<(i32, i32)>> = shape.map(|v| {
                v.iter()
                    .map(|[x, y]| ((x * scale).round() as i32, (y * scale).round() as i32))
                    .collect()
            });
            win::glass::place(gh, dh, r.x, r.y, r.w, r.h, (radius * scale).round() as i32, pts.as_deref());
        }
        None => win::glass::hide(gh),
    }
    Ok(())
}

/// Teinte du verre : sombre ou clair. Le flou lui-même vient de Windows.
fn apply_theme(app: &AppHandle, theme: &str, opacity: u32) {
    let dark = theme != "light";
    // Le réglage « opacité du fond » : 0 = verre clair, 100 = voile d'origine.
    let f = opacity.min(100) as f64 / 100.0;
    let alpha = |base: f64| (base * f).round().clamp(0.0, 230.0) as u8;
    // Couleur ABGR : voile très léger pour que le verre reste bien transparent.
    let clear_tint: u32 = if dark {
        (alpha(110.0) as u32) << 24 | 0x1a_14_12
    } else {
        (alpha(64.0) as u32) << 24 | 0xf6_f4_f2
    };
    let tint = if dark { Some((24, 24, 28, alpha(40.0))) } else { Some((235, 235, 240, alpha(35.0))) };
    for label in GLASS_WINDOWS {
        if let Some(glass) = app.get_window(label) {
            let _ = glass.set_theme(Some(if dark { tauri::Theme::Dark } else { tauri::Theme::Light }));
            let clear = win::plain_hwnd(&glass)
                .map(|h| win::glass::set_clear_blur(h, clear_tint))
                .unwrap_or(false);
            if !clear && window_vibrancy::apply_acrylic(&glass, tint).is_err() {
                let _ = window_vibrancy::apply_blur(&glass, tint);
            }
        }
    }
}

// ---------- Mises à jour ----------

#[tauri::command]
fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Result<Option<String>, String> {
    let current = app.package_info().version.to_string();
    blocking(move || win::update::check(&current)).await?
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    blocking(win::update::download_and_run).await??;
    // L'installeur remplace l'app : on quitte (la barre des tâches est remise en place).
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn get_autostart() -> bool {
    win::autostart::is_enabled()
}

#[tauri::command]
fn set_autostart(on: bool) -> Result<(), String> {
    win::autostart::set_enabled(on)
}

// ---------- Verre liquide ----------

/// Exclut (ou non) le dock et ses verres des captures d'écran.
fn set_capture_exclusion(app: &AppHandle, exclude: bool) {
    if let Some(h) = app.get_webview_window("dock").as_ref().and_then(win::window_hwnd) {
        win::capture::exclude_from_capture(h, exclude);
    }
    for label in GLASS_WINDOWS {
        if let Some(h) = app.get_window(label).as_ref().and_then(win::plain_hwnd) {
            win::capture::exclude_from_capture(h, exclude);
        }
    }
}

/// L'utilisateur fait une capture d'écran : on montre le dock pendant 15 s.
fn begin_user_screenshot(app: &AppHandle) {
    let state = app.state::<AppState>();
    *state.screenshot_until.lock().unwrap() = Some(Instant::now() + Duration::from_secs(15));
    set_capture_exclusion(app, false);
}

#[tauri::command]
async fn capture_behind(app: AppHandle, state: State<'_, AppState>, rect: CssRect, coarse: Option<bool>) -> Result<Option<String>, String> {
    if state.hidden.load(Ordering::Relaxed)
        || !state.config.lock().unwrap().liquid_glass
        || state.screenshot_until.lock().unwrap().is_some()
    {
        return Ok(None);
    }
    let dock = app.get_webview_window("dock").ok_or("dock absent")?;
    let Some(r) = to_screen(&dock, rect) else { return Ok(None) };
    let mut scale = (dock.scale_factor().unwrap_or(1.0) * 2.0).round().max(2.0) as i32;
    // Grands menus : image plus petite, de toute façon très floutée.
    if coarse.unwrap_or(false) {
        scale *= 2;
    }
    blocking(move || win::capture::grab(r.x, r.y, r.w, r.h, scale)).await
}

// ---------- Menu des apps ----------

#[tauri::command]
async fn list_apps(state: State<'_, AppState>) -> Result<Vec<win::launcher::AppEntry>, String> {
    if let Some((at, list)) = state.app_list.lock().unwrap().as_ref() {
        if at.elapsed() < Duration::from_secs(30) {
            return Ok(list.clone());
        }
    }
    let list = blocking(|| win::launcher::list_apps().map_err(win_err)).await??;
    *state.app_list.lock().unwrap() = Some((std::time::Instant::now(), list.clone()));
    Ok(list)
}

#[tauri::command]
fn launch_admin(path: String) -> Result<(), String> {
    win::launcher::launch_as_admin(&path)
}

/// Menu des apps ouvert/fermé : ses frappes passent par notre crochet clavier.
#[tauri::command]
fn launcher_keys(on: bool) {
    win::hotkey::set_capture(on);
}

#[tauri::command]
fn winkey_remap_status() -> bool {
    win::remap::is_set()
}

#[tauri::command]
async fn winkey_remap_set(on: bool) -> Result<(), String> {
    blocking(move || win::remap::set_elevated(on)).await?
}

/// Donne le clavier au dock (pour taper dans la recherche).
#[tauri::command]
fn focus_dock(app: AppHandle) {
    if let Some(h) = app.get_webview_window("dock").as_ref().and_then(win::window_hwnd) {
        win::hotkey::force_foreground(h);
    }
}

/// Rend le clavier à l'app d'avant quand notre menu se ferme. Sinon notre dock,
/// devenu invisible aux clics, restait au premier plan, et d'après le journal
/// d'Evan c'est à ce moment-là que Windows ouvrait le menu Démarrer.
#[tauri::command]
fn restore_focus(app: AppHandle) {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, IsWindow, SetForegroundWindow};
    let Some(dock) = app.get_webview_window("dock").as_ref().and_then(win::window_hwnd) else {
        return;
    };
    unsafe {
        let fg = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if fg != dock && pid != std::process::id() {
            return; // une autre app a déjà repris la main
        }
        let prev = win::hwnd_from_raw(win::events::foreground());
        if !prev.is_invalid() && IsWindow(Some(prev)).as_bool() {
            let _ = SetForegroundWindow(prev);
            win::hotkey::write_log("notre menu se ferme : clavier rendu a l'app d'avant");
        }
    }
}

// ---------- Centre de contrôle ----------

#[derive(serde::Serialize)]
struct ControlState {
    wifi: Option<win::system::Wifi>,
    bluetooth: Option<bool>,
    audio: Option<win::audio::AudioState>,
    media: Option<win::media::Media>,
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())
}

fn win_err(e: windows::core::Error) -> String {
    e.message()
}

#[tauri::command]
async fn control_state() -> Result<ControlState, String> {
    blocking(|| ControlState {
        wifi: win::system::wifi(),
        bluetooth: win::system::bluetooth(),
        audio: win::audio::state().ok(),
        media: win::media::current(),
    })
    .await
}

#[tauri::command]
async fn media_state() -> Result<Option<win::media::Media>, String> {
    blocking(win::media::current).await
}

#[tauri::command]
async fn get_brightness() -> Result<Option<u32>, String> {
    blocking(win::system::brightness).await
}

#[tauri::command]
async fn set_brightness(value: u32) -> Result<(), String> {
    blocking(move || win::system::set_brightness(value)).await
}

#[tauri::command]
async fn set_volume(value: f32) -> Result<(), String> {
    blocking(move || win::audio::set_volume(value).map_err(win_err)).await?
}

#[tauri::command]
async fn set_muted(muted: bool) -> Result<(), String> {
    blocking(move || win::audio::set_muted(muted).map_err(win_err)).await?
}

#[tauri::command]
async fn set_output_device(id: String) -> Result<(), String> {
    blocking(move || win::audio::set_default_device(&id).map_err(win_err)).await?
}

#[tauri::command]
async fn app_volumes() -> Result<Vec<win::audio::AppVolume>, String> {
    blocking(|| win::audio::app_volumes().map_err(win_err)).await?
}

#[tauri::command]
async fn set_app_volume(path: String, volume: Option<f32>, muted: Option<bool>) -> Result<(), String> {
    blocking(move || win::audio::set_app_volume(&path, volume, muted).map_err(win_err)).await?
}

#[tauri::command]
async fn media_control(action: String) -> Result<(), String> {
    blocking(move || win::media::control(&action)).await?
}

#[tauri::command]
async fn media_seek(position_ms: i64) -> Result<(), String> {
    blocking(move || win::media::seek(position_ms)).await?
}

#[tauri::command]
async fn set_bluetooth(on: bool) -> Result<(), String> {
    blocking(move || win::system::set_bluetooth(on)).await?
}

#[tauri::command]
fn power(action: String) -> Result<(), String> {
    match action.as_str() {
        "lock" => win::system::lock(),
        "sleep" => win::system::sleep(),
        "restart" => {
            win::taskbar::set_visible(true);
            win::system::restart()
        }
        "shutdown" => {
            win::taskbar::set_visible(true);
            win::system::shutdown()
        }
        _ => return Err("action inconnue".into()),
    }
    Ok(())
}

/// Ouvre une page des Paramètres Windows ou un outil système (ms-settings:, ms-screenclip:…).
#[tauri::command]
fn open_uri(app: AppHandle, uri: String) -> Result<(), String> {
    if !uri.starts_with("ms-") {
        return Err("adresse refusée".into());
    }
    if uri.starts_with("ms-screenclip") {
        begin_user_screenshot(&app);
    }
    apps::launch(&uri, "")
}

#[tauri::command]
fn set_hit_rect(app: AppHandle, state: State<AppState>, rect: Option<CssRect>, popup: Option<bool>) {
    state.popup_open.store(popup.unwrap_or(false), Ordering::Relaxed);
    let dock = app.get_webview_window("dock");
    let r = match (dock, rect) {
        (Some(d), Some(r)) => to_screen(&d, r),
        _ => None,
    };
    *state.hit_rect.lock().unwrap() = r;
}

#[tauri::command]
fn quit(app: AppHandle) {
    win::tray::stop();
    win::taskbar::set_glass(false, true);
    win::taskbar::set_visible(true);
    app.exit(0);
}

// ---------- Démarrage ----------

/// L'écran choisi dans les réglages, sinon l'écran principal.
fn dock_monitor(dock: &WebviewWindow, wanted: &str) -> Option<tauri::Monitor> {
    if !wanted.is_empty() {
        if let Ok(list) = dock.available_monitors() {
            if let Some(m) = list.into_iter().find(|m| m.name().map(|n| n == wanted).unwrap_or(false)) {
                return Some(m);
            }
        }
    }
    dock.primary_monitor().ok().flatten().or(dock.current_monitor().ok().flatten())
}

/// Position et taille voulues de la bande du dock (pixels physiques).
fn dock_geometry(dock: &WebviewWindow, wanted: &str) -> Option<(i32, i32, u32, u32)> {
    let monitor = dock_monitor(dock, wanted)?;
    let scale = monitor.scale_factor();
    let size = monitor.size();
    let pos = monitor.position();
    let h = ((DOCK_STRIP_HEIGHT * scale).round() as u32).min(size.height);
    Some((pos.x, pos.y + size.height as i32 - h as i32, size.width, h))
}

/// Colle la bande du dock en bas de l'écran voulu, sur toute sa largeur.
/// D'abord la position (Windows peut redimensionner la fenêtre en changeant
/// d'écran si l'échelle diffère), puis la taille, puis la position à nouveau.
fn place_dock(dock: &WebviewWindow, wanted: &str) -> tauri::Result<()> {
    let Some((x, y, w, h)) = dock_geometry(dock, wanted) else {
        return Err(tauri::Error::WindowNotFound);
    };
    dock.set_position(PhysicalPosition::new(x, y))?;
    dock.set_size(PhysicalSize::new(w, h))?;
    dock.set_position(PhysicalPosition::new(x, y))?;
    Ok(())
}

/// Écrans branchés, pour le réglage « Écran du dock ».
#[derive(serde::Serialize)]
struct MonitorInfo {
    name: String,
    label: String,
    primary: bool,
}

#[tauri::command]
fn list_monitors(app: AppHandle) -> Vec<MonitorInfo> {
    let Some(dock) = app.get_webview_window("dock") else { return vec![] };
    let primary = dock.primary_monitor().ok().flatten().and_then(|m| m.name().cloned());
    dock.available_monitors()
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            let name = m.name().cloned().unwrap_or_default();
            let s = m.size();
            let is_primary = primary.as_deref() == Some(name.as_str());
            MonitorInfo {
                label: format!(
                    "Écran {} ({}×{}){}",
                    i + 1,
                    s.width,
                    s.height,
                    if is_primary { ", principal" } else { "" }
                ),
                name,
                primary: is_primary,
            }
        })
        .collect()
}

/// Fil de fond : laisse passer les clics hors du dock, prévient l'interface quand
/// les fenêtres changent, cache le dock en plein écran et recache la barre des tâches.
/// Il dort plus longtemps quand la souris est loin du dock, pour consommer le moins possible.
fn spawn_watcher(app: AppHandle) {
    std::thread::spawn(move || {
        let mut ignoring: Option<bool> = None;
        let mut was_down = false;
        let mut pending_windows = false;
        let mut last_emit = Instant::now();
        let mut last_taskbar = Instant::now();
        let mut last_fullscreen_check = Instant::now();
        let mut last_screen_check = Instant::now();
        loop {
            let Some(dock) = app.get_webview_window("dock") else {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            };
            let state = app.state::<AppState>();
            let hidden = state.hidden.load(Ordering::Relaxed);
            let cursor = apps::cursor_pos();
            let hit = *state.hit_rect.lock().unwrap();
            let popup = state.popup_open.load(Ordering::Relaxed);

            let inside = !hidden
                && match (cursor, hit) {
                    (Some(p), Some(r)) => r.contains(p),
                    _ => false,
                };
            if ignoring != Some(!inside) {
                let _ = dock.set_ignore_cursor_events(!inside);
                let _ = app.emit_to("dock", if inside { "pointer-entered" } else { "pointer-left" }, ());
                ignoring = Some(!inside);
            }

            // Un clic hors du dock (qui traverse vers une autre fenêtre) ferme les menus.
            if popup {
                let down = apps::mouse_button_down();
                if down && !was_down && !inside {
                    // Clic dans le menu d'une app (ouvert depuis la flèche) : on le signale.
                    let in_menu = win::tray::popup_menu_open();
                    let _ = app.emit_to("dock", "outside-click", in_menu);
                }
                was_down = down;
            } else {
                was_down = false;
            }

            // Fenêtres ouvertes/fermées : l'interface relit la liste, au plus ~8 fois par seconde.
            pending_windows |= win::events::take_windows_changed();
            if pending_windows && !hidden && last_emit.elapsed() >= Duration::from_millis(120) {
                let _ = app.emit_to("dock", "windows-changed", ());
                pending_windows = false;
                last_emit = Instant::now();
            }

            // Écran branché, débranché ou changé de résolution : on recolle le dock.
            if last_screen_check.elapsed() >= Duration::from_secs(2) {
                last_screen_check = Instant::now();
                let wanted = state.config.lock().unwrap().monitor.clone();
                if let (Some(g), Ok(p), Ok(sz)) =
                    (dock_geometry(&dock, &wanted), dock.outer_position(), dock.outer_size())
                {
                    if (p.x, p.y, sz.width, sz.height) != g {
                        let _ = place_dock(&dock, &wanted);
                    }
                }
            }

            // Jeu ou vidéo en plein écran : le dock s'efface.
            let fg_changed = win::events::take_foreground_changed();
            if fg_changed || last_fullscreen_check.elapsed() >= Duration::from_secs(1) {
                last_fullscreen_check = Instant::now();
                let mut fullscreen =
                    win::is_fullscreen(win::events::foreground(), win::window_hwnd(&dock));
                if fullscreen {
                    // Menu ouvert par la touche Windows par-dessus un jeu ou une vidéo.
                    let mut until = state.shown_over_fullscreen_until.lock().unwrap();
                    if popup || until.map(|t| Instant::now() < t).unwrap_or(false) {
                        fullscreen = false;
                    } else {
                        *until = None;
                    }
                }
                if fullscreen != hidden {
                    set_dock_hidden(&app, fullscreen);
                }
            }

            // Fin de la capture d'écran de l'utilisateur : le dock redevient invisible aux captures.
            let ended = {
                let mut until = state.screenshot_until.lock().unwrap();
                match *until {
                    Some(t) if Instant::now() >= t => {
                        *until = None;
                        true
                    }
                    _ => false,
                }
            };
            if ended && state.config.lock().unwrap().liquid_glass {
                set_capture_exclusion(&app, true);
            }

            // Barre des tâches : recachée si l'Explorateur la remet, ou gardée en verre
            // (Windows remet parfois sa couleur, d'où le rappel régulier).
            if last_taskbar.elapsed() >= Duration::from_millis(500) {
                last_taskbar = Instant::now();
                let (hide, glass, dark) = {
                    let c = state.config.lock().unwrap();
                    (c.hide_taskbar, c.taskbar_glass, c.theme != "light")
                };
                if hide {
                    win::taskbar::set_visible(false);
                } else if glass {
                    win::taskbar::set_glass(true, dark);
                }
            }

            let near = match (cursor, hit) {
                (Some((x, y)), Some(r)) => {
                    let m = 150;
                    x >= r.x - m && x < r.x + r.w + m && y >= r.y - m && y < r.y + r.h + m
                }
                _ => false,
            };
            let wait = if hidden {
                250
            } else if inside || near || popup {
                16
            } else {
                100
            };
            std::thread::sleep(Duration::from_millis(wait));
        }
    });
}

fn set_dock_hidden(app: &AppHandle, hide: bool) {
    let state = app.state::<AppState>();
    state.hidden.store(hide, Ordering::Relaxed);
    if let Some(dock) = app.get_webview_window("dock") {
        if hide {
            let _ = dock.hide();
        } else {
            let _ = dock.show();
        }
    }
    if hide {
        for label in GLASS_WINDOWS {
            if let Some(h) = app.get_window(label).as_ref().and_then(win::plain_hwnd) {
                win::glass::hide(h);
            }
        }
    } else {
        // L'interface replace son verre.
        let _ = app.emit_to("dock", "dock-shown", ());
    }
}

fn main() {
    // Lancé en administrateur juste pour écrire la redirection de la touche Windows.
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "--winkey-remap" {
        std::process::exit(win::remap::apply(args[2] == "on"));
    }

    // Quoi qu'il arrive, on rend la barre des tâches.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        win::taskbar::set_visible(true);
        default_hook(info);
    }));

    tauri::Builder::default()
        .setup(|app| {
            let config = config::load(app.handle());
            let config_win_key = config.win_key_launcher;
            let config_theme = config.theme.clone();
            let config_opacity = config.bg_opacity;
            let config_liquid = config.liquid_glass;
            std::thread::spawn(win::winglass::reset_old_glass);
            if config.hide_taskbar {
                win::taskbar::set_visible(false);
            }
            app.manage(AppState {
                config: Mutex::new(config),
                hit_rect: Mutex::new(None),
                popup_open: AtomicBool::new(false),
                shown_over_fullscreen_until: Mutex::new(None),
                hidden: AtomicBool::new(false),
                screenshot_until: Mutex::new(None),
                icon_cache: Mutex::new(HashMap::new()),
                app_list: Mutex::new(None),
            });

            let dock = app.get_webview_window("dock").expect("fenêtre dock");
            // Le verre n'a besoin que d'une fenêtre floutée : pas de vue web, donc peu de mémoire.
            for label in GLASS_WINDOWS {
                let glass = tauri::window::WindowBuilder::new(app, label)
                    .title("GlassEffect verre")
                    .transparent(true)
                    .decorations(false)
                    .shadow(false)
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .resizable(false)
                    .focused(false)
                    .visible(false)
                    .inner_size(10.0, 10.0)
                    .build()?;
                glass.set_ignore_cursor_events(true)?;
                if let Some(h) = win::plain_hwnd(&glass) {
                    win::glass::disable_system_corners(h);
                }
            }
            apply_theme(app.handle(), &config_theme, config_opacity);

            let handle = app.handle().clone();
            let handle2 = app.handle().clone();
            let handle3 = app.handle().clone();
            win::hotkey::set_key_handler(move |k| {
                let _ = handle3.emit_to("dock", "launcher-key", k);
            });
            win::hotkey::set_enabled(config_win_key);
            win::hotkey::install(
                move || {
                    // En plein écran le dock est caché : on le remontre pour le menu.
                    let state = handle.state::<AppState>();
                    if state.hidden.load(Ordering::Relaxed) {
                        *state.shown_over_fullscreen_until.lock().unwrap() =
                            Some(Instant::now() + Duration::from_secs(3));
                        set_dock_hidden(&handle, false);
                        let h = handle.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(120));
                            // Un jeu garde la souris cachée et bloquée tant qu'il est au
                            // premier plan : le dock passe devant et libère la souris.
                            if let Some(d) = h.get_webview_window("dock").as_ref().and_then(win::window_hwnd) {
                                win::hotkey::force_foreground(d);
                                unsafe {
                                    let _ = windows::Win32::UI::WindowsAndMessaging::ClipCursor(None);
                                }
                            }
                            let _ = h.emit_to("dock", "toggle-launcher", ());
                        });
                        return;
                    }
                    let _ = handle.emit_to("dock", "toggle-launcher", ());
                },
                move || begin_user_screenshot(&handle2),
            );
            set_capture_exclusion(app.handle(), config_liquid);

            win::events::set_foreground(apps::foreground_window());
            let wanted = app.state::<AppState>().config.lock().unwrap().monitor.clone();
            place_dock(&dock, &wanted)?;
            if let Some((x, y, w, h)) = dock_geometry(&dock, &wanted) {
                // Rectangle donné aux apps qui cherchent la barre des tâches : le bas du dock.
                let bar = (60.0 * dock.scale_factor().unwrap_or(1.0)) as i32;
                win::tray::start((x, y + h as i32 - bar, w as i32, bar));
            }
            dock.show()?;
            spawn_watcher(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            app_version,
            restore_focus,
            launcher_keys,
            winkey_remap_status,
            winkey_remap_set,
            check_update,
            install_update,
            list_windows,
            get_icon,
            app_name,
            launch,
            activate_app,
            get_foreground,
            focus_window,
            close_windows,
            set_glass,
            control_state,
            media_state,
            get_brightness,
            set_brightness,
            set_volume,
            set_muted,
            set_output_device,
            app_volumes,
            set_app_volume,
            media_control,
            media_seek,
            set_bluetooth,
            power,
            open_uri,
            list_apps,
            launch_admin,
            focus_dock,
            capture_behind,
            get_autostart,
            set_autostart,
            set_hit_rect,
            background_apps,
            set_memory_low,
            list_monitors,
            tray_icons,
            battery,
            show_thumbs,
            tray_click,
            quit_background_app,
            quit,
        ])
        .build(tauri::generate_context!())
        .expect("impossible de démarrer GlassEffect")
        .run(|_app, event| {
            if let RunEvent::Exit = event {
                            win::taskbar::set_glass(false, true);
                win::taskbar::set_visible(true);
            }
        });
}
