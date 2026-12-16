//! Mises à jour : l'app regarde la dernière version publiée sur GitHub,
//! télécharge l'installeur et le lance en mode « passif » (barre de progression,
//! sans questions), qui relance GlassEffect une fois installé.
//! Aucun module en plus : curl.exe (fourni avec Windows 10 et 11), PowerShell en secours.

use std::os::windows::process::CommandExt;
use std::process::Command;

const BASE: &str = "https://github.com/evanbrd/glasseffect/releases/download/dernier-build";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn system32(exe: &str) -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    format!("{root}\\System32\\{exe}")
}

/// Télécharge `url` (dans `out` si donné, sinon renvoie le contenu).
/// curl.exe d'abord (sans contrôle de révocation, qui échoue sur certains réseaux),
/// puis PowerShell en secours.
fn fetch(url: &str, out: Option<&str>) -> Result<Vec<u8>, String> {
    let mut args = vec!["-fsSL", "--ssl-no-revoke", "--retry", "2", "--max-time", "180"];
    if let Some(o) = out {
        args.extend(["-o", o]);
    }
    args.push(url);
    let why = match Command::new(system32("curl.exe"))
        .args(&args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        Ok(r) if r.status.success() => return Ok(r.stdout),
        Ok(r) => String::from_utf8_lossy(&r.stderr).trim().to_string(),
        Err(e) => e.to_string(),
    };
    // Secours : PowerShell.
    let script = match out {
        Some(o) => format!(
            "$ProgressPreference='SilentlyContinue';[Net.ServicePointManager]::SecurityProtocol='Tls12';Invoke-WebRequest -UseBasicParsing -Uri '{url}' -OutFile '{o}'"
        ),
        None => format!(
            "$ProgressPreference='SilentlyContinue';[Net.ServicePointManager]::SecurityProtocol='Tls12';(Invoke-WebRequest -UseBasicParsing -Uri '{url}').Content"
        ),
    };
    match Command::new(system32("WindowsPowerShell\\v1.0\\powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        Ok(r) if r.status.success() => Ok(r.stdout),
        Ok(r) => {
            let e = String::from_utf8_lossy(&r.stderr).trim().to_string();
            Err(format!("téléchargement impossible : {why} / {}", e.lines().next().unwrap_or("")))
        }
        Err(e) => Err(format!("téléchargement impossible : {why} / {e}")),
    }
}

fn parse(v: &str) -> Vec<u64> {
    v.trim().split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// Numéro de la dernière version publiée, s'il est plus récent que `current`.
pub fn check(current: &str) -> Result<Option<String>, String> {
    let body = fetch(&format!("{BASE}/version.txt"), None)?;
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
    fetch(&format!("{BASE}/GlassEffect-Setup.exe"), Some(&path))?;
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
