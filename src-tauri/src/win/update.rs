//! Mises à jour : l'app regarde la dernière version publiée sur GitHub,
//! télécharge l'installeur et le lance en mode « passif » (barre de progression,
//! sans questions), qui relance GlassEffect une fois installé.
//! Aucun module en plus : on se sert de curl.exe, fourni avec Windows 10 et 11.

use std::os::windows::process::CommandExt;
use std::process::Command;

const BASE: &str = "https://github.com/evanbrd/glasseffect/releases/download/dernier-build";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("curl.exe")
        .args(["-fsSL", "--max-time", "120"])
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("curl introuvable : {e}"))?;
    if !out.status.success() {
        return Err("serveur injoignable".into());
    }
    Ok(out.stdout)
}

fn parse(v: &str) -> Vec<u64> {
    v.trim().split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// Numéro de la dernière version publiée, s'il est plus récent que `current`.
pub fn check(current: &str) -> Result<Option<String>, String> {
    let body = curl(&[&format!("{BASE}/version.txt")])?;
    let latest = String::from_utf8_lossy(&body).trim().to_string();
    if latest.is_empty() || !latest.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return Err("réponse inattendue".into());
    }
    Ok((parse(&latest) > parse(current)).then_some(latest))
}

/// Télécharge l'installeur puis le lance. L'app doit quitter juste après.
pub fn download_and_run() -> Result<(), String> {
    let dir = std::env::temp_dir().join("GlassEffect-maj");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("GlassEffect-Setup.exe");
    let path = file.to_string_lossy().to_string();
    curl(&["-o", &path, &format!("{BASE}/GlassEffect-Setup.exe")])?;
    let size = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
    if size < 100_000 {
        return Err("téléchargement incomplet".into());
    }
    Command::new(&file)
        .args(["/P", "/R", "/UPDATE"])
        .spawn()
        .map_err(|e| format!("impossible de lancer l'installeur : {e}"))?;
    Ok(())
}
