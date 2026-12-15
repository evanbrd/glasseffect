//! Wi-Fi, Bluetooth, luminosité et alimentation.

use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::process::Command;
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, SetMonitorBrightness, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{HANDLE, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows::Win32::NetworkManagement::WiFi::{
    wlan_interface_state_connected, wlan_intf_opcode_current_connection, WlanCloseHandle,
    WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle, WlanQueryInterface,
    WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn init() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

// ---------- Wi-Fi ----------

#[derive(Clone, Debug, Serialize)]
pub struct Wifi {
    pub ssid: String,
    /// Qualité du signal, de 0 à 100.
    pub signal: u32,
}

pub fn wifi() -> Option<Wifi> {
    unsafe {
        let mut version = 0u32;
        let mut handle = HANDLE::default();
        if WlanOpenHandle(2, None, &mut version, &mut handle) != 0 {
            return None;
        }
        let mut result = None;
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(handle, None, &mut list) == 0 && !list.is_null() {
            let count = (*list).dwNumberOfItems as usize;
            let infos = std::slice::from_raw_parts((*list).InterfaceInfo.as_ptr(), count);
            for info in infos {
                if info.isState != wlan_interface_state_connected {
                    continue;
                }
                let mut size = 0u32;
                let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
                if WlanQueryInterface(
                    handle,
                    &info.InterfaceGuid,
                    wlan_intf_opcode_current_connection,
                    None,
                    &mut size,
                    &mut data,
                    None,
                ) == 0
                    && !data.is_null()
                {
                    let attrs = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
                    let ssid = &attrs.wlanAssociationAttributes.dot11Ssid;
                    let len = (ssid.uSSIDLength as usize).min(32);
                    result = Some(Wifi {
                        ssid: String::from_utf8_lossy(&ssid.ucSSID[..len]).to_string(),
                        signal: attrs.wlanAssociationAttributes.wlanSignalQuality,
                    });
                    WlanFreeMemory(data);
                    break;
                }
            }
            WlanFreeMemory(list as *const core::ffi::c_void);
        }
        WlanCloseHandle(handle, None);
        result
    }
}

// ---------- Bluetooth ----------

fn bluetooth_radio() -> windows::core::Result<Option<Radio>> {
    init();
    let radios = Radio::GetRadiosAsync()?.get()?;
    for r in radios {
        if r.Kind()? == RadioKind::Bluetooth {
            return Ok(Some(r));
        }
    }
    Ok(None)
}

/// `None` si le PC n'a pas de Bluetooth.
pub fn bluetooth() -> Option<bool> {
    let r = bluetooth_radio().ok().flatten()?;
    Some(r.State().ok()? == RadioState::On)
}

pub fn set_bluetooth(on: bool) -> Result<(), String> {
    let e = |e: windows::core::Error| e.message();
    let _ = Radio::RequestAccessAsync().map_err(e)?.get();
    let r = bluetooth_radio().map_err(e)?.ok_or("pas de Bluetooth")?;
    r.SetStateAsync(if on { RadioState::On } else { RadioState::Off })
        .map_err(e)?
        .get()
        .map_err(e)?;
    Ok(())
}

// ---------- Luminosité ----------
// Écrans externes : DDC/CI. Écran de portable : WMI (via PowerShell).

unsafe extern "system" fn collect_monitor(
    m: HMONITOR,
    _: HDC,
    _: *mut RECT,
    lparam: LPARAM,
) -> windows::core::BOOL {
    (*(lparam.0 as *mut Vec<HMONITOR>)).push(m);
    true.into()
}

fn with_physical_monitors<F: FnMut(&PHYSICAL_MONITOR)>(mut f: F) {
    unsafe {
        let mut monitors: Vec<HMONITOR> = Vec::new();
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect_monitor),
            LPARAM(&mut monitors as *mut _ as isize),
        );
        for m in monitors {
            let mut n = 0u32;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n).is_err() || n == 0 {
                continue;
            }
            let mut phys = vec![PHYSICAL_MONITOR::default(); n as usize];
            if GetPhysicalMonitorsFromHMONITOR(m, &mut phys).is_err() {
                continue;
            }
            for p in &phys {
                f(p);
            }
            let _ = DestroyPhysicalMonitors(&phys);
        }
    }
}

fn powershell(script: &str) -> Option<String> {
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Luminosité de 0 à 100, ou `None` si aucun écran ne se règle.
pub fn brightness() -> Option<u32> {
    let mut value = None;
    with_physical_monitors(|p| unsafe {
        if value.is_some() {
            return;
        }
        let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
        if GetMonitorBrightness(p.hPhysicalMonitor, &mut min, &mut cur, &mut max) != 0
            && max > min
        {
            value = Some((cur - min) * 100 / (max - min));
        }
    });
    value.or_else(|| {
        powershell(
            "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction Stop | Select-Object -First 1).CurrentBrightness",
        )?
        .parse()
        .ok()
    })
}

pub fn set_brightness(percent: u32) {
    let percent = percent.min(100);
    let mut done = false;
    with_physical_monitors(|p| unsafe {
        let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
        if GetMonitorBrightness(p.hPhysicalMonitor, &mut min, &mut cur, &mut max) != 0
            && max > min
        {
            let v = min + (max - min) * percent / 100;
            if SetMonitorBrightness(p.hPhysicalMonitor, v) != 0 {
                done = true;
            }
        }
    });
    if !done {
        powershell(&format!(
            "Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods | Invoke-CimMethod -MethodName WmiSetBrightness -Arguments @{{Timeout=0;Brightness={percent}}}"
        ));
    }
}

// ---------- Alimentation ----------

pub fn lock() {
    unsafe {
        let _ = windows::Win32::System::Shutdown::LockWorkStation();
    }
}

pub fn sleep() {
    unsafe {
        let _ = windows::Win32::System::Power::SetSuspendState(false, false, false);
    }
}

pub fn restart() {
    let _ = Command::new("shutdown.exe")
        .args(["/r", "/t", "0"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

pub fn shutdown() {
    let _ = Command::new("shutdown.exe")
        .args(["/s", "/t", "0"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}
