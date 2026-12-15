//! Musique en cours (Spotify, navigateur…) via les contrôles média de Windows.

use base64::Engine;
use serde::Serialize;
use std::sync::Mutex;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

#[derive(Clone, Debug, Serialize)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Pochette en data URL, si elle existe.
    pub cover: Option<String>,
    pub album: String,
    /// Nom lisible de l'app qui joue (Spotify, Chrome…).
    pub source: String,
    /// Nom de l'exécutable sans « .exe », en minuscules, pour retrouver son volume.
    pub source_key: String,
    /// Position et durée en millisecondes, et moment (Unix, ms) où la position a été relevée.
    pub position_ms: i64,
    pub duration_ms: i64,
    pub updated_ms: i64,
}

/// « Spotify.exe » ou « SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify » -> (« Spotify », « spotify »).
fn source_names(id: &str) -> (String, String) {
    let base = id.rsplit('!').next().unwrap_or(id);
    let base = base.rsplit('\\').next().unwrap_or(base);
    let stem = base.strip_suffix(".exe").or_else(|| base.strip_suffix(".EXE")).unwrap_or(base);
    let key = stem.to_lowercase();
    let pretty = match key.as_str() {
        "msedge" => "Microsoft Edge".to_string(),
        "chrome" => "Google Chrome".to_string(),
        "firefox" => "Firefox".to_string(),
        "opera" => "Opera".to_string(),
        _ => {
            let mut c = stem.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        }
    };
    (pretty, key)
}

/// 100 ns depuis 1601 -> millisecondes Unix.
fn filetime_to_unix_ms(t: i64) -> i64 {
    (t - 116_444_736_000_000_000) / 10_000
}

/// La pochette ne change qu'avec le morceau : on la garde en mémoire.
static COVER: Mutex<Option<(String, Option<String>)>> = Mutex::new(None);

/// Le gestionnaire média de Windows, créé une seule fois.
static MANAGER: Mutex<Option<Manager>> = Mutex::new(None);

fn session() -> windows::core::Result<Session> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut m = MANAGER.lock().unwrap();
    if m.is_none() {
        *m = Some(Manager::RequestAsync()?.get()?);
    }
    m.as_ref().unwrap().GetCurrentSession()
}

fn read_cover(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> windows::core::Result<String> {
    let stream = props.Thumbnail()?.OpenReadAsync()?.get()?;
    let size = stream.Size()? as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.get()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf)?;
    let mime = stream.ContentType().map(|s| s.to_string()).unwrap_or_default();
    let mime = if mime.is_empty() { "image/png".into() } else { mime };
    Ok(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(buf)
    ))
}

pub fn current() -> Option<Media> {
    let s = session().ok()?;
    let props = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = props.Title().ok()?.to_string();
    if title.is_empty() {
        return None;
    }
    let artist = props.Artist().map(|a| a.to_string()).unwrap_or_default();
    let playing = s
        .GetPlaybackInfo()
        .and_then(|i| i.PlaybackStatus())
        .map(|st| st == Status::Playing)
        .unwrap_or(false);

    let key = format!("{title}\u{1}{artist}");
    let mut cache = COVER.lock().unwrap();
    let cover = match cache.as_ref() {
        Some((k, c)) if *k == key => c.clone(),
        _ => {
            let c = read_cover(&props).ok();
            *cache = Some((key, c.clone()));
            c
        }
    };
    let album = props.AlbumTitle().map(|a| a.to_string()).unwrap_or_default();
    let (source, source_key) = s
        .SourceAppUserModelId()
        .map(|id| source_names(&id.to_string()))
        .unwrap_or_default();
    let (position_ms, duration_ms, updated_ms) = s
        .GetTimelineProperties()
        .and_then(|t| {
            let start = t.StartTime()?.Duration;
            let end = t.EndTime()?.Duration;
            let pos = t.Position()?.Duration;
            let upd = t.LastUpdatedTime()?.UniversalTime;
            Ok(((pos - start) / 10_000, (end - start) / 10_000, filetime_to_unix_ms(upd)))
        })
        .unwrap_or((0, 0, 0));
    Some(Media {
        title,
        artist,
        playing,
        cover,
        album,
        source,
        source_key,
        position_ms,
        duration_ms,
        updated_ms,
    })
}

/// Avance ou recule le morceau à cette position (en ms).
pub fn seek(position_ms: i64) -> Result<(), String> {
    let s = session().map_err(|e| e.message())?;
    let start = s
        .GetTimelineProperties()
        .and_then(|t| t.StartTime())
        .map(|t| t.Duration)
        .unwrap_or(0);
    s.TryChangePlaybackPositionAsync(start + position_ms * 10_000)
        .and_then(|o| o.get())
        .map(|_| ())
        .map_err(|e| e.message())
}

pub fn control(action: &str) -> Result<(), String> {
    let s = session().map_err(|e| e.message())?;
    let op = match action {
        "toggle" => s.TryTogglePlayPauseAsync(),
        "next" => s.TrySkipNextAsync(),
        "previous" => s.TrySkipPreviousAsync(),
        _ => return Err("action inconnue".into()),
    };
    op.and_then(|o| o.get()).map(|_| ()).map_err(|e| e.message())
}
