//! Réglages du dock, enregistrés dans %APPDATA%\com.evanbrd.glasseffect\config.json.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PinnedApp {
    /// Nom affiché dans l'infobulle.
    pub name: String,
    /// Chemin de l'exécutable (ou d'un raccourci .lnk).
    pub path: String,
    /// Arguments passés au lancement.
    #[serde(default)]
    pub args: String,
    /// Ce qu'on lance au clic (raccourci du menu Démarrer, shell:AppsFolder\…).
    /// Vide : on lance `path`. Certaines apps (Discord…) ne démarrent pas
    /// correctement si on lance leur exécutable directement.
    #[serde(default)]
    pub launch: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub pinned: Vec<PinnedApp>,
    /// Taille des icônes au repos, en pixels CSS.
    pub icon_size: u32,
    /// Grossissement maximal de l'effet loupe (1.0 = pas de loupe).
    pub magnification: f64,
    /// Cacher la barre des tâches de Windows pendant que le dock tourne.
    pub hide_taskbar: bool,
    /// La touche Windows seule ouvre le menu des apps du dock.
    pub win_key_launcher: bool,
    /// Afficher la musique en cours à gauche du dock.
    pub show_live: bool,
    /// Verre "dark" ou "light".
    pub theme: String,
    /// Le dock se cache en bas de l'écran quand la souris s'en éloigne.
    pub auto_hide: bool,
    /// Verre liquide : le dock déforme ce qu'il y a derrière lui (capture d'écran en continu).
    pub liquid_glass: bool,
    /// Barre des tâches Windows en verre, quand elle est affichée.
    pub taskbar_glass: bool,
    /// Opacité du fond des panneaux, de 0 (verre clair) à 100 (fond presque plein).
    pub bg_opacity: u32,
    /// Apps dont les fenêtres passent en verre (noms d'exe, ex. « spotify.exe »).
    pub window_glass: Vec<String>,
    /// Opacité de ces fenêtres, de 30 à 100 %.
    pub window_opacity: u32,
    /// Spotify retiré une fois des fenêtres en verre (il était coché par défaut en 0.1.37).
    /// (Absent d'une ancienne config = faux, pour que le retrait se fasse.)
    #[serde(default)]
    pub spotify_glass_fixed: bool,
    /// Écran du dock (nom Windows de l'écran) ; vide = écran principal.
    pub monitor: String,
    /// Clic sur une app à plusieurs fenêtres : aperçus des fenêtres (sinon une liste).
    pub window_previews: bool,
    /// Apps favorites du menu des apps (identifiants de lancement).
    pub favorites: Vec<String>,
    /// Le premier lancement (accueil) est passé.
    pub welcomed: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            pinned: default_pinned(),
            icon_size: 48,
            magnification: 1.6,
            hide_taskbar: true,
            win_key_launcher: true,
            show_live: true,
            theme: "dark".into(),
            auto_hide: false,
            taskbar_glass: true,
            liquid_glass: true,
            bg_opacity: 50,
            window_glass: vec!["explorer.exe".into()],
            window_opacity: 85,
            spotify_glass_fixed: true,
            favorites: Vec::new(),
            monitor: String::new(),
            window_previews: true,
            welcomed: false,
        }
    }
}

fn default_pinned() -> Vec<PinnedApp> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let candidates = [
        ("Explorateur de fichiers", format!(r"{windir}\explorer.exe")),
        (
            "Microsoft Edge",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".into(),
        ),
        ("Bloc-notes", format!(r"{windir}\System32\notepad.exe")),
    ];
    candidates
        .into_iter()
        .filter(|(_, p)| std::path::Path::new(p).exists())
        .map(|(n, p)| PinnedApp {
            name: n.into(),
            path: p,
            args: String::new(),
            launch: String::new(),
        })
        .collect()
}

fn config_path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("config.json"))
}

pub fn load(app: &AppHandle) -> Config {
    let mut config: Config = config_path(app)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if !config.spotify_glass_fixed {
        config.window_glass.retain(|e| e != "spotify.exe");
        config.spotify_glass_fixed = true;
        let _ = save(app, &config);
    }
    config
}

pub fn save(app: &AppHandle, config: &Config) -> Result<(), String> {
    let path = config_path(app).ok_or("dossier de réglages introuvable")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}
