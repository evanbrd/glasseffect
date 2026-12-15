//! Son : volume général, muet, périphérique de sortie, volume par application.

use super::apps;
use serde::Serialize;
use std::collections::BTreeMap;
use std::ffi::c_void;
use windows::core::{Interface, GUID, HRESULT, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eConsole, eRender, AudioSessionStateExpired,
    IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
};

type R<T> = windows::core::Result<T>;

#[derive(Clone, Debug, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub default: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct AudioState {
    pub volume: f32,
    pub muted: bool,
    pub devices: Vec<Device>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AppVolume {
    /// Chemin de l'exécutable (sert d'identifiant et pour l'icône) ; vide pour les sons système.
    pub path: String,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
}

fn init() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

fn enumerator() -> R<IMMDeviceEnumerator> {
    init();
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn default_device(en: &IMMDeviceEnumerator) -> R<IMMDevice> {
    unsafe { en.GetDefaultAudioEndpoint(eRender, eConsole) }
}

fn endpoint_volume() -> R<IAudioEndpointVolume> {
    let dev = default_device(&enumerator()?)?;
    unsafe { dev.Activate(CLSCTX_ALL, None) }
}

fn device_id(dev: &IMMDevice) -> R<String> {
    unsafe {
        let p = dev.GetId()?;
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const c_void));
        Ok(s)
    }
}

fn device_name(dev: &IMMDevice) -> String {
    unsafe {
        dev.OpenPropertyStore(STGM_READ)
            .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName))
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "Périphérique audio".into())
    }
}

pub fn state() -> R<AudioState> {
    let en = enumerator()?;
    let default_id = default_device(&en).and_then(|d| device_id(&d)).unwrap_or_default();
    let mut devices = Vec::new();
    unsafe {
        let coll = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..coll.GetCount()? {
            let dev = coll.Item(i)?;
            let id = device_id(&dev)?;
            devices.push(Device {
                default: id == default_id,
                name: device_name(&dev),
                id,
            });
        }
    }
    let (volume, muted) = match endpoint_volume() {
        Ok(v) => unsafe {
            (
                v.GetMasterVolumeLevelScalar().unwrap_or(0.0),
                v.GetMute().map(|b| b.as_bool()).unwrap_or(false),
            )
        },
        Err(_) => (0.0, false),
    };
    Ok(AudioState {
        volume,
        muted,
        devices,
    })
}

pub fn set_volume(v: f32) -> R<()> {
    unsafe { endpoint_volume()?.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null()) }
}

pub fn set_muted(m: bool) -> R<()> {
    unsafe { endpoint_volume()?.SetMute(m, std::ptr::null()) }
}

// Interface non documentée mais stable depuis Windows 7, utilisée par tous les
// outils qui changent la sortie audio par défaut.
#[allow(non_snake_case)]
mod policy {
    use std::ffi::c_void;
    use windows::core::{interface, IUnknown, IUnknown_Vtbl, HRESULT, PCWSTR};
    use windows::Win32::Media::Audio::ERole;

    #[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    pub unsafe trait IPolicyConfig: IUnknown {
        fn GetMixFormat(&self, id: PCWSTR, fmt: *mut *mut c_void) -> HRESULT;
        fn GetDeviceFormat(&self, id: PCWSTR, default: i32, fmt: *mut *mut c_void) -> HRESULT;
        fn ResetDeviceFormat(&self, id: PCWSTR) -> HRESULT;
        fn SetDeviceFormat(&self, id: PCWSTR, a: *mut c_void, b: *mut c_void) -> HRESULT;
        fn GetProcessingPeriod(&self, id: PCWSTR, default: i32, a: *mut i64, b: *mut i64) -> HRESULT;
        fn SetProcessingPeriod(&self, id: PCWSTR, a: *mut i64) -> HRESULT;
        fn GetShareMode(&self, id: PCWSTR, mode: *mut c_void) -> HRESULT;
        fn SetShareMode(&self, id: PCWSTR, mode: *mut c_void) -> HRESULT;
        fn GetPropertyValue(&self, id: PCWSTR, key: *const c_void, v: *mut c_void) -> HRESULT;
        fn SetPropertyValue(&self, id: PCWSTR, key: *const c_void, v: *mut c_void) -> HRESULT;
        fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
        fn SetEndpointVisibility(&self, id: PCWSTR, visible: i32) -> HRESULT;
    }

    /// Rend ce périphérique par défaut pour les trois rôles (jeux/musique, multimédia, appels).
    pub unsafe fn set_default(pc: &IPolicyConfig, id: PCWSTR) -> windows::core::Result<()> {
        use windows::Win32::Media::Audio::{eCommunications, eConsole, eMultimedia};
        for role in [eConsole, eMultimedia, eCommunications] {
            pc.SetDefaultEndpoint(id, role).ok()?;
        }
        Ok(())
    }
}
use policy::IPolicyConfig;

const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

pub fn set_default_device(id: &str) -> R<()> {
    init();
    let wid = super::to_wide(id);
    unsafe {
        let pc: IPolicyConfig = CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL)?;
        policy::set_default(&pc, PCWSTR(wid.as_ptr()))
    }
}

/// Toutes les sessions audio de la sortie par défaut, avec leur processus.
fn sessions() -> R<Vec<(u32, bool, ISimpleAudioVolume)>> {
    let dev = default_device(&enumerator()?)?;
    let mut out = Vec::new();
    unsafe {
        let mgr: IAudioSessionManager2 = dev.Activate(CLSCTX_ALL, None)?;
        let list = mgr.GetSessionEnumerator()?;
        for i in 0..list.GetCount()? {
            let ctl = list.GetSession(i)?;
            if ctl.GetState().map(|s| s == AudioSessionStateExpired).unwrap_or(true) {
                continue;
            }
            let ctl2: IAudioSessionControl2 = ctl.cast()?;
            let system = ctl2.IsSystemSoundsSession() == HRESULT(0);
            let pid = ctl2.GetProcessId().unwrap_or(0);
            out.push((pid, system, ctl.cast::<ISimpleAudioVolume>()?));
        }
    }
    Ok(out)
}

fn session_path(pid: u32, system: bool) -> String {
    if system || pid == 0 {
        String::new()
    } else {
        apps::process_path(pid).map(|p| p.to_lowercase()).unwrap_or_default()
    }
}

pub fn app_volumes() -> R<Vec<AppVolume>> {
    let mut by_app: BTreeMap<String, AppVolume> = BTreeMap::new();
    for (pid, system, vol) in sessions()? {
        let path = session_path(pid, system);
        if path.is_empty() && !system {
            continue;
        }
        if by_app.contains_key(&path) {
            continue;
        }
        let name = if path.is_empty() {
            "Sons système".to_string()
        } else {
            apps::display_name(&path)
        };
        unsafe {
            by_app.insert(
                path.clone(),
                AppVolume {
                    path,
                    name,
                    volume: vol.GetMasterVolume().unwrap_or(1.0),
                    muted: vol.GetMute().map(|b| b.as_bool()).unwrap_or(false),
                },
            );
        }
    }
    let mut list: Vec<AppVolume> = by_app.into_values().collect();
    // Les sons système à la fin.
    list.sort_by_key(|a| (a.path.is_empty(), a.name.to_lowercase()));
    Ok(list)
}

pub fn set_app_volume(path: &str, volume: Option<f32>, muted: Option<bool>) -> R<()> {
    for (pid, system, vol) in sessions()? {
        if session_path(pid, system) != path {
            continue;
        }
        unsafe {
            if let Some(v) = volume {
                vol.SetMasterVolume(v.clamp(0.0, 1.0), std::ptr::null())?;
            }
            if let Some(m) = muted {
                vol.SetMute(m, std::ptr::null())?;
            }
        }
    }
    Ok(())
}
