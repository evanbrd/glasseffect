#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod win;

use config::Config;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, RunEvent, State, WebviewWindow,
};
use win::apps::{self, WindowInfo};

/// Hauteur de la bande transparente qui contient le dock (en pixels CSS).
/// Elle laisse de la place au-dessus du panneau pour la loupe et les menus.
const DOCK_STRIP_HEIGHT: f64 = 260.0;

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
    /// Dernière fenêtre au premier plan qui n'est pas le dock.
    last_foreground: AtomicIsize,
    icon_cache: Mutex<HashMap<String, String>>,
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

#[tauri::command]
async fn get_icon(state: State<'_, AppState>, path: String) -> Result<String, String> {
    if let Some(url) = state.icon_cache.lock().unwrap().get(&path) {
        return Ok(url.clone());
    }
    let p = path.clone();
    let url = tauri::async_runtime::spawn_blocking(move || win::icons::icon_data_url(&p, 128))
        .await
        .map_err(|e| e.to_string())??;
    state.icon_cache.lock().unwrap().insert(path, url.clone());
    Ok(url)
}

#[tauri::command]
async fn app_name(path: String) -> String {
    tauri::async_runtime::spawn_blocking(move || apps::display_name(&path))
        .await
        .unwrap_or_default()
}

#[tauri::command]
fn launch(path: String, args: Option<String>) -> Result<(), String> {
    apps::launch(&path, args.as_deref().unwrap_or(""))
}

/// Clic sur l'icône d'une app ouverte : la ramène devant, ou la réduit si elle y est déjà.
#[tauri::command]
fn activate_app(state: State<AppState>, hwnds: Vec<isize>) {
    let fg = state.last_foreground.load(Ordering::Relaxed);
    let in_front = hwnds.contains(&fg) && !apps::is_minimized(fg);
    if in_front {
        if hwnds.len() > 1 {
            // Plusieurs fenêtres : on passe à la suivante.
            let i = hwnds.iter().position(|&h| h == fg).unwrap_or(0);
            let next = hwnds[(i + 1) % hwnds.len()];
            if next != fg {
                apps::focus(next);
                state.last_foreground.store(next, Ordering::Relaxed);
                return;
            }
        }
        for &h in &hwnds {
            apps::minimize(h);
        }
        state.last_foreground.store(0, Ordering::Relaxed);
    } else if let Some(&first) = hwnds.first() {
        apps::focus(first);
        state.last_foreground.store(first, Ordering::Relaxed);
    }
}

#[tauri::command]
fn get_foreground(state: State<AppState>) -> isize {
    state.last_foreground.load(Ordering::Relaxed)
}

#[tauri::command]
fn focus_window(state: State<AppState>, hwnd: isize) {
    apps::focus(hwnd);
    state.last_foreground.store(hwnd, Ordering::Relaxed);
}

#[tauri::command]
fn close_windows(hwnds: Vec<isize>) {
    for h in hwnds {
        apps::close(h);
    }
}

/// L'interface donne la place du panneau : on y colle le verre.
#[tauri::command]
fn set_panel_rect(app: AppHandle, rect: CssRect, radius: f64) -> Result<(), String> {
    let dock = app.get_webview_window("dock").ok_or("dock absent")?;
    let glass = app.get_webview_window("glass").ok_or("verre absent")?;
    let r = to_screen(&dock, rect).ok_or("position inconnue")?;
    let scale = dock.scale_factor().map_err(|e| e.to_string())?;
    let (Some(gh), Some(dh)) = (win::window_hwnd(&glass), win::window_hwnd(&dock)) else {
        return Err("fenêtre introuvable".into());
    };
    win::glass::place(gh, dh, r.x, r.y, r.w, r.h, (radius * scale).round() as i32);
    Ok(())
}

#[tauri::command]
fn set_hit_rect(app: AppHandle, state: State<AppState>, rect: Option<CssRect>) {
    let dock = app.get_webview_window("dock");
    let r = match (dock, rect) {
        (Some(d), Some(r)) => to_screen(&d, r),
        _ => None,
    };
    *state.hit_rect.lock().unwrap() = r;
}

#[tauri::command]
fn quit(app: AppHandle) {
    win::taskbar::set_visible(true);
    app.exit(0);
}

// ---------- Démarrage ----------

/// Colle la bande du dock en bas de l'écran principal, sur toute sa largeur.
fn place_dock(dock: &WebviewWindow) -> tauri::Result<()> {
    let monitor = dock
        .primary_monitor()?
        .or(dock.current_monitor()?)
        .ok_or(tauri::Error::WindowNotFound)?;
    let scale = monitor.scale_factor();
    let size = monitor.size();
    let pos = monitor.position();
    let h = (DOCK_STRIP_HEIGHT * scale).round() as u32;
    dock.set_size(PhysicalSize::new(size.width, h))?;
    dock.set_position(PhysicalPosition::new(
        pos.x,
        pos.y + size.height as i32 - h as i32,
    ))?;
    Ok(())
}

/// Fil de fond : laisse passer les clics hors du dock, retient la fenêtre active
/// et recache la barre des tâches si l'Explorateur la fait revenir.
fn spawn_watcher(app: AppHandle) {
    std::thread::spawn(move || {
        let own_pid = std::process::id();
        let mut ignoring: Option<bool> = None;
        let mut tick: u32 = 0;
        loop {
            std::thread::sleep(Duration::from_millis(16));
            let Some(dock) = app.get_webview_window("dock") else {
                continue;
            };
            let state = app.state::<AppState>();

            let inside = match (apps::cursor_pos(), *state.hit_rect.lock().unwrap()) {
                (Some(p), Some(r)) => r.contains(p),
                _ => false,
            };
            if ignoring != Some(!inside) {
                let _ = dock.set_ignore_cursor_events(!inside);
                if !inside {
                    let _ = app.emit_to("dock", "pointer-left", ());
                }
                ignoring = Some(!inside);
            }

            let fg = apps::foreground_window();
            if fg != 0 && apps::pid_of_window(fg) != own_pid {
                state.last_foreground.store(fg, Ordering::Relaxed);
            }

            tick = tick.wrapping_add(1);
            if tick % 120 == 0 && state.config.lock().unwrap().hide_taskbar {
                win::taskbar::set_visible(false);
            }
        }
    });
}

fn main() {
    // Quoi qu'il arrive, on rend la barre des tâches.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        win::taskbar::set_visible(true);
        default_hook(info);
    }));

    tauri::Builder::default()
        .setup(|app| {
            let config = config::load(app.handle());
            if config.hide_taskbar {
                win::taskbar::set_visible(false);
            }
            app.manage(AppState {
                config: Mutex::new(config),
                hit_rect: Mutex::new(None),
                last_foreground: AtomicIsize::new(0),
                icon_cache: Mutex::new(HashMap::new()),
            });

            let glass = app.get_webview_window("glass").expect("fenêtre verre");
            let dock = app.get_webview_window("dock").expect("fenêtre dock");

            glass.set_ignore_cursor_events(true)?;
            if let Some(h) = win::window_hwnd(&glass) {
                win::glass::disable_system_corners(h);
            }
            let tint = Some((24, 24, 28, 70));
            if window_vibrancy::apply_acrylic(&glass, tint).is_err() {
                let _ = window_vibrancy::apply_blur(&glass, tint);
            }

            place_dock(&dock)?;
            dock.show()?;
            spawn_watcher(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            list_windows,
            get_icon,
            app_name,
            launch,
            activate_app,
            get_foreground,
            focus_window,
            close_windows,
            set_panel_rect,
            set_hit_rect,
            quit,
        ])
        .build(tauri::generate_context!())
        .expect("impossible de démarrer GlassEffect")
        .run(|_app, event| {
            if let RunEvent::Exit = event {
                win::taskbar::set_visible(true);
            }
        });
}
