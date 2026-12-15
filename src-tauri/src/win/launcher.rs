//! Liste de toutes les applications, comme le menu Démarrer (dossier shell:AppsFolder),
//! apps du Store comprises.

use super::to_wide;
use serde::Serialize;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2,
    SHGetKnownFolderItem, SHGetKnownFolderPath, KF_FLAG_DEFAULT, SIGDN_NORMALDISPLAY,
    SIGDN_PARENTRELATIVEPARSING,
};
use windows::core::Interface;

#[derive(Clone, Debug, Serialize)]
pub struct AppEntry {
    pub name: String,
    /// Ce qu'on passe à ShellExecute pour la lancer (shell:AppsFolder\…).
    pub id: String,
    /// Exécutable, quand on le connaît : sert à relier l'app à ses fenêtres.
    pub exe: Option<String>,
}

const SKIP_WORDS: [&str; 6] = [
    "uninstall",
    "désinstaller",
    "desinstaller",
    "readme",
    "lisez-moi",
    "release notes",
];

unsafe fn display(item: &IShellItem, kind: windows::Win32::UI::Shell::SIGDN) -> Option<String> {
    let p = item.GetDisplayName(kind).ok()?;
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as *const core::ffi::c_void));
    s
}

/// « {GUID}\dossier\app.exe » -> chemin réel, en remplaçant le dossier connu.
fn expand_known_folder(id: &str) -> Option<String> {
    let rest = id.strip_prefix('{')?;
    let (guid, tail) = rest.split_once('}')?;
    let guid = GUID::try_from(guid).ok()?;
    unsafe {
        let p = SHGetKnownFolderPath(&guid, KF_FLAG_DEFAULT, None).ok()?;
        let base = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const core::ffi::c_void));
        Some(format!("{}{}", base?, tail))
    }
}

fn exe_for(item: &IShellItem, parsing: &str) -> Option<String> {
    let lower = parsing.to_lowercase();
    if lower.ends_with(".exe") {
        if let Some(p) = expand_known_folder(parsing) {
            return Some(p.to_lowercase());
        }
        if parsing.contains(":\\") {
            return Some(lower);
        }
    }
    unsafe {
        let item2: IShellItem2 = item.cast().ok()?;
        let target = item2.GetString(&PKEY_Link_TargetParsingPath).ok()?;
        let s = target.to_string().ok();
        CoTaskMemFree(Some(target.0 as *const core::ffi::c_void));
        s.filter(|t| t.to_lowercase().ends_with(".exe"))
            .map(|t| t.to_lowercase())
    }
}

pub fn list_apps() -> windows::core::Result<Vec<AppEntry>> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut out = Vec::new();
        loop {
            let mut batch: [Option<IShellItem>; 1] = [None];
            let mut fetched = 0u32;
            if items.Next(&mut batch, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let Some(item) = batch[0].take() else { break };
            let (Some(name), Some(parsing)) = (
                display(&item, SIGDN_NORMALDISPLAY),
                display(&item, SIGDN_PARENTRELATIVEPARSING),
            ) else {
                continue;
            };
            let lname = name.to_lowercase();
            if name.is_empty() || SKIP_WORDS.iter().any(|w| lname.contains(w)) {
                continue;
            }
            let exe = exe_for(&item, &parsing);
            out.push(AppEntry {
                name,
                id: format!("shell:AppsFolder\\{parsing}"),
                exe,
            });
        }
        out.sort_by_key(|a| a.name.to_lowercase());
        out.dedup_by(|a, b| a.name == b.name && a.exe == b.exe);
        Ok(out)
    }
}

/// Lance en administrateur.
pub fn launch_as_admin(target: &str) -> Result<(), String> {
    let file = to_wide(target);
    let res = unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(
            None,
            windows::core::w!("runas"),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    };
    if res.0 as isize > 32 {
        Ok(())
    } else {
        Err("lancement annulé".into())
    }
}
