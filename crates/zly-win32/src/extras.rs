//! Official Ring-3 Windows 11 System Extensions for Zly:
//! - Live Wi-Fi adapter inspection, available network list, scan, connect & disconnect (`wlanapi`)
//! - Live Bluetooth radio & paired/connected device enumeration (`BluetoothAPIs`)
//! - Live WASAPI Per-App Volume Mixer (`IAudioSessionManager2` + `ISimpleAudioVolume`)
//!   & active audio output devices (`IMMDeviceEnumerator`)
//! - Real-time System Health Telemetry (`GetSystemTimes`, `GlobalMemoryStatusEx`, `GetIfTable2`, uptime)
//! - Media transport keys (`VK_MEDIA_PLAY_PAUSE`/`NEXT`/`PREV`), Caffeine Keep-Awake,
//!   Power controls (Lock, Sleep, Restart, Shut Down) & Native Windows Settings launcher!
//!
//! 100% Pure Ring-3, ZERO Admin required, ZERO DLL injection.

use std::path::{Path, PathBuf};
use std::time::Instant;

use windows::Win32::Devices::Bluetooth::{
    BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BLUETOOTH_FIND_RADIO_PARAMS,
    BluetoothFindDeviceClose, BluetoothFindFirstDevice, BluetoothFindFirstRadio,
    BluetoothFindNextDevice, BluetoothFindRadioClose,
};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, PROPERTYKEY, S_OK};
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::WiFi::{
    DOT11_BSS_TYPE, WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_MODE, WLAN_CONNECTION_PARAMETERS,
    WLAN_INTERFACE_INFO_LIST, WlanCloseHandle, WlanConnect, WlanDisconnect, WlanEnumInterfaces,
    WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle, WlanScan, wlan_connection_mode_profile,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::SystemInformation::{
    GetSystemInfo, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO,
};
use windows::Win32::System::Threading::{
    GetSystemTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
    VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
};
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog,
    SIGDN_FILESYSPATH, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{GUID, Interface, PCWSTR, PWSTR, w};

// PKEY_Device_FriendlyName = {a45c254e-df1c-4efd-8020-67d146a850e0}, pid 14
const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

#[derive(Debug, Clone)]
pub struct WifiNetworkInfo {
    pub ssid: String,
    pub profile_name: String,
    pub signal_quality: u8, // 0..=100
    pub is_connected: bool,
    pub is_secured: bool,
    pub has_profile: bool,
    pub interface_guid: GUID,
    pub bss_type: DOT11_BSS_TYPE,
}

#[derive(Debug, Clone)]
pub struct BluetoothDeviceInfo {
    pub name: String,
    pub connected: bool,
    pub remembered: bool,
}

#[derive(Debug, Clone, Default)]
pub struct NetworkSnapshot {
    pub wifi_available: bool,
    pub connected_ssid: Option<String>,
    pub connected_signal: u8,
    pub wifi_interface: Option<GUID>,
    pub networks: Vec<WifiNetworkInfo>,
    pub bt_available: bool,
    pub bt_devices: Vec<BluetoothDeviceInfo>,
}

#[derive(Debug, Clone)]
pub struct AudioAppSession {
    pub pid: u32,
    pub app_name: String,
    pub exe_path: String,
    pub volume: f32, // 0.0..=1.0
    pub muted: bool,
}

#[derive(Debug, Clone)]
pub struct AudioOutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemHealthMetrics {
    pub cpu_percent: u8,
    pub cpu_cores: u32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub ram_percent: u8,
    pub net_down_kbps: f32,
    pub net_up_kbps: f32,
    pub uptime_secs: u64,
}

/// Zero-allocation, pure Win32 real-time CPU / RAM / Network / Uptime telemetry sampler.
pub struct SystemHealthSampler {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    prev_rx: u64,
    prev_tx: u64,
    prev_time: Instant,
    cores: u32,
    pub latest: SystemHealthMetrics,
}

impl Default for SystemHealthSampler {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemHealthSampler {
    pub fn new() -> Self {
        let mut si = SYSTEM_INFO::default();
        unsafe {
            GetSystemInfo(&mut si);
        }
        let (idle, kernel, user) = read_cpu_times();
        let (rx, tx) = read_network_bytes();
        let mut s = Self {
            prev_idle: idle,
            prev_kernel: kernel,
            prev_user: user,
            prev_rx: rx,
            prev_tx: tx,
            prev_time: Instant::now(),
            cores: si.dwNumberOfProcessors.max(1),
            latest: SystemHealthMetrics {
                cpu_cores: si.dwNumberOfProcessors.max(1),
                ..Default::default()
            },
        };
        s.sample();
        s
    }

    pub fn sample(&mut self) -> SystemHealthMetrics {
        let now = Instant::now();
        let dt = now.duration_since(self.prev_time).as_secs_f32().max(0.05);
        self.prev_time = now;

        // 1. Real CPU utilization via GetSystemTimes delta
        let (idle, kernel, user) = read_cpu_times();
        let d_idle = idle.saturating_sub(self.prev_idle);
        let d_kernel = kernel.saturating_sub(self.prev_kernel);
        let d_user = user.saturating_sub(self.prev_user);
        self.prev_idle = idle;
        self.prev_kernel = kernel;
        self.prev_user = user;
        let total = d_kernel.saturating_add(d_user);
        let cpu_pct = if total > 0 {
            let busy = total.saturating_sub(d_idle);
            ((busy as f64 / total as f64) * 100.0).round().clamp(0.0, 100.0) as u8
        } else {
            self.latest.cpu_percent
        };

        // 2. Real RAM telemetry via GlobalMemoryStatusEx
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let (ram_used_gb, ram_total_gb, ram_pct) = if unsafe { GlobalMemoryStatusEx(&mut mem).is_ok() }
        {
            let total_b = mem.ullTotalPhys as f64;
            let avail_b = mem.ullAvailPhys as f64;
            let used_b = (total_b - avail_b).max(0.0);
            let gb = 1024.0 * 1024.0 * 1024.0;
            (
                (used_b / gb) as f32,
                (total_b / gb) as f32,
                mem.dwMemoryLoad.min(100) as u8,
            )
        } else {
            (0.0, 0.0, 0)
        };

        // 3. Real Network Rx/Tx throughput via GetIfTable2
        let (rx, tx) = read_network_bytes();
        let d_rx = rx.saturating_sub(self.prev_rx);
        let d_tx = tx.saturating_sub(self.prev_tx);
        self.prev_rx = rx;
        self.prev_tx = tx;
        let down_kbps = (d_rx as f32 / 1024.0) / dt;
        let up_kbps = (d_tx as f32 / 1024.0) / dt;

        // 4. System Uptime
        let uptime_secs = unsafe { GetTickCount64() } / 1000;

        self.latest = SystemHealthMetrics {
            cpu_percent: cpu_pct,
            cpu_cores: self.cores,
            ram_used_gb,
            ram_total_gb,
            ram_percent: ram_pct,
            net_down_kbps: down_kbps,
            net_up_kbps: up_kbps,
            uptime_secs,
        };
        self.latest
    }
}

fn filetime_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_cpu_times() -> (u64, u64, u64) {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe {
        if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
            (filetime_u64(idle), filetime_u64(kernel), filetime_u64(user))
        } else {
            (0, 0, 0)
        }
    }
}

fn read_network_bytes() -> (u64, u64) {
    unsafe {
        let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table_ptr).0 != 0 || table_ptr.is_null() {
            return (0, 0);
        }
        let num = (*table_ptr).NumEntries as usize;
        let rows = std::slice::from_raw_parts((*table_ptr).Table.as_ptr(), num);
        let mut rx = 0u64;
        let mut tx = 0u64;
        for row in rows {
            // Skip loopback (type 24) and virtual/non-hardware filter interfaces
            if row.Type == 24 || row.InterfaceAndOperStatusFlags._bitfield & 0x01 == 0 {
                continue;
            }
            if row.OperStatus.0 == 1 {
                // IfOperStatusUp == 1
                rx = rx.saturating_add(row.InOctets);
                tx = tx.saturating_add(row.OutOctets);
            }
        }
        FreeMibTable(table_ptr as *const _);
        (rx, tx)
    }
}

pub struct Win32Extras;

impl Win32Extras {
    /// Queries live Wi-Fi networks (`wlanapi`) + paired/connected Bluetooth devices (`BluetoothAPIs`).
    pub fn snapshot_network_and_bluetooth() -> NetworkSnapshot {
        let mut snap = NetworkSnapshot::default();
        Self::fill_wifi(&mut snap);
        Self::fill_bluetooth(&mut snap);
        snap
    }

    fn fill_wifi(snap: &mut NetworkSnapshot) {
        unsafe {
            let mut neg_ver = 0u32;
            let mut client = HANDLE::default();
            if WlanOpenHandle(2, None, &mut neg_ver, &mut client) != 0 {
                return;
            }
            let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
            if WlanEnumInterfaces(client, None, &mut iface_list_ptr) == 0 && !iface_list_ptr.is_null()
            {
                let count = (*iface_list_ptr).dwNumberOfItems as usize;
                let ifaces =
                    std::slice::from_raw_parts((*iface_list_ptr).InterfaceInfo.as_ptr(), count);
                if let Some(iface) = ifaces.first() {
                    snap.wifi_available = true;
                    let guid = iface.InterfaceGuid;
                    snap.wifi_interface = Some(guid);

                    let mut net_list_ptr: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
                    if WlanGetAvailableNetworkList(client, &guid, 0, None, &mut net_list_ptr) == 0
                        && !net_list_ptr.is_null()
                    {
                        let ncount = (*net_list_ptr).dwNumberOfItems as usize;
                        let nets = std::slice::from_raw_parts(
                            (*net_list_ptr).Network.as_ptr(),
                            ncount,
                        );
                        let mut seen = std::collections::HashSet::new();
                        for net in nets {
                            let ssid_len = (net.dot11Ssid.uSSIDLength as usize).min(32);
                            if ssid_len == 0 {
                                continue;
                            }
                            let ssid =
                                String::from_utf8_lossy(&net.dot11Ssid.ucSSID[..ssid_len]).into_owned();
                            if ssid.trim().is_empty() || !seen.insert(ssid.clone()) {
                                continue;
                            }
                            let prof_end = net
                                .strProfileName
                                .iter()
                                .position(|&c| c == 0)
                                .unwrap_or(net.strProfileName.len());
                            let profile_name =
                                String::from_utf16_lossy(&net.strProfileName[..prof_end]);
                            let is_connected = (net.dwFlags & 0x01) != 0; // WLAN_AVAILABLE_NETWORK_CONNECTED
                            let has_profile = (net.dwFlags & 0x02) != 0 || !profile_name.is_empty();
                            let sig = net.wlanSignalQuality.min(100) as u8;
                            if is_connected {
                                snap.connected_ssid = Some(ssid.clone());
                                snap.connected_signal = sig;
                            }
                            snap.networks.push(WifiNetworkInfo {
                                ssid,
                                profile_name,
                                signal_quality: sig,
                                is_connected,
                                is_secured: net.bSecurityEnabled.as_bool(),
                                has_profile,
                                interface_guid: guid,
                                bss_type: net.dot11BssType,
                            });
                        }
                        WlanFreeMemory(net_list_ptr as *mut _);
                    }
                }
                WlanFreeMemory(iface_list_ptr as *mut _);
            }
            let _ = WlanCloseHandle(client, None);
        }

        // Connected network first, then known profiles, then strongest signal!
        snap.networks.sort_by(|a, b| {
            b.is_connected
                .cmp(&a.is_connected)
                .then_with(|| b.has_profile.cmp(&a.has_profile))
                .then_with(|| b.signal_quality.cmp(&a.signal_quality))
        });
    }

    pub fn trigger_wifi_scan() {
        unsafe {
            let mut neg_ver = 0u32;
            let mut client = HANDLE::default();
            if WlanOpenHandle(2, None, &mut neg_ver, &mut client) != 0 {
                return;
            }
            let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
            if WlanEnumInterfaces(client, None, &mut iface_list_ptr) == 0 && !iface_list_ptr.is_null()
            {
                let count = (*iface_list_ptr).dwNumberOfItems as usize;
                let ifaces =
                    std::slice::from_raw_parts((*iface_list_ptr).InterfaceInfo.as_ptr(), count);
                if let Some(iface) = ifaces.first() {
                    let _ = WlanScan(client, &iface.InterfaceGuid, None, None, None);
                }
                WlanFreeMemory(iface_list_ptr as *mut _);
            }
            let _ = WlanCloseHandle(client, None);
        }
    }

    /// Connects to a saved Wi-Fi profile via official `WlanConnect`; returns `false` if no saved
    /// profile exists (caller can open `ms-settings:network-wifi` for first-time passphrase entry).
    pub fn connect_wifi_network(net: &WifiNetworkInfo) -> bool {
        if net.profile_name.is_empty() {
            return false;
        }
        let mut prof_w: Vec<u16> = net.profile_name.encode_utf16().collect();
        prof_w.push(0);
        unsafe {
            let mut neg_ver = 0u32;
            let mut client = HANDLE::default();
            if WlanOpenHandle(2, None, &mut neg_ver, &mut client) != 0 {
                return false;
            }
            let params = WLAN_CONNECTION_PARAMETERS {
                wlanConnectionMode: WLAN_CONNECTION_MODE(wlan_connection_mode_profile.0),
                strProfile: PCWSTR(prof_w.as_ptr()),
                pDot11Ssid: std::ptr::null_mut(),
                pDesiredBssidList: std::ptr::null_mut(),
                dot11BssType: net.bss_type,
                dwFlags: 0,
            };
            let ok = WlanConnect(client, &net.interface_guid, &params, None) == 0;
            let _ = WlanCloseHandle(client, None);
            ok
        }
    }

    pub fn disconnect_wifi(interface_guid: GUID) -> bool {
        unsafe {
            let mut neg_ver = 0u32;
            let mut client = HANDLE::default();
            if WlanOpenHandle(2, None, &mut neg_ver, &mut client) != 0 {
                return false;
            }
            let ok = WlanDisconnect(client, &interface_guid, None) == 0;
            let _ = WlanCloseHandle(client, None);
            ok
        }
    }

    fn fill_bluetooth(snap: &mut NetworkSnapshot) {
        unsafe {
            let radio_params = BLUETOOTH_FIND_RADIO_PARAMS {
                dwSize: std::mem::size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
            };
            let mut radio = HANDLE::default();
            if let Ok(hfind) = BluetoothFindFirstRadio(&radio_params, &mut radio) {
                snap.bt_available = true;
                let _ = BluetoothFindRadioClose(hfind);
                if !radio.is_invalid() {
                    let _ = CloseHandle(radio);
                }
            } else {
                return;
            }

            let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
                dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
                fReturnAuthenticated: true.into(),
                fReturnRemembered: true.into(),
                fReturnUnknown: false.into(),
                fReturnConnected: true.into(),
                fIssueInquiry: false.into(),
                cTimeoutMultiplier: 1,
                hRadio: HANDLE::default(),
            };
            let mut info = BLUETOOTH_DEVICE_INFO {
                dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
                ..Default::default()
            };
            if let Ok(hdev) = BluetoothFindFirstDevice(&search, &mut info) {
                loop {
                    let end = info
                        .szName
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(info.szName.len());
                    let name = String::from_utf16_lossy(&info.szName[..end]).trim().to_owned();
                    if !name.is_empty() {
                        snap.bt_devices.push(BluetoothDeviceInfo {
                            name,
                            connected: info.fConnected.as_bool(),
                            remembered: info.fRemembered.as_bool(),
                        });
                    }
                    if BluetoothFindNextDevice(hdev, &mut info).is_err() {
                        break;
                    }
                }
                let _ = BluetoothFindDeviceClose(hdev);
            }
        }
        snap.bt_devices
            .sort_by(|a, b| b.connected.cmp(&a.connected).then_with(|| a.name.cmp(&b.name)));
    }

    /// Enumerates all active WASAPI per-application audio sessions (Chrome, Discord, Spotify, Games, etc.)
    /// with their PID, friendly name, exe path (for crisp 256x256 icon), volume, and mute state!
    pub fn list_audio_sessions() -> Vec<AudioAppSession> {
        let mut out = Vec::new();
        let mut seen_pids = std::collections::HashSet::new();
        unsafe {
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return out;
            };
            let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
                return out;
            };
            let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                return out;
            };
            let Ok(session_enum) = mgr.GetSessionEnumerator() else {
                return out;
            };
            let Ok(count) = session_enum.GetCount() else {
                return out;
            };

            for i in 0..count {
                let Ok(ctrl) = session_enum.GetSession(i) else {
                    continue;
                };
                let Ok(ctrl2): Result<IAudioSessionControl2, _> = ctrl.cast() else {
                    continue;
                };
                let Ok(pid) = ctrl2.GetProcessId() else {
                    continue;
                };
                let is_sys = ctrl2.IsSystemSoundsSession() == S_OK;
                if pid == 0 && !is_sys {
                    continue;
                }
                if !seen_pids.insert(if is_sys { 0 } else { pid }) {
                    continue;
                }
                let Ok(vol_iface): Result<ISimpleAudioVolume, _> = ctrl.cast() else {
                    continue;
                };
                let volume = vol_iface.GetMasterVolume().unwrap_or(1.0).clamp(0.0, 1.0);
                let muted = vol_iface.GetMute().map(|b| b.as_bool()).unwrap_or(false);

                let (app_name, exe_path) = if pid == 0 || is_sys {
                    ("System Sounds".to_owned(), String::new())
                } else {
                    let exe = query_pid_exe(pid).unwrap_or_default();
                    let name = if !exe.is_empty() {
                        friendly_exe_name(&exe)
                    } else {
                        ctrl.GetDisplayName()
                            .ok()
                            .and_then(|p| p.to_string().ok())
                            .filter(|s| !s.is_empty() && !s.starts_with('@'))
                            .unwrap_or_else(|| format!("App ({pid})"))
                    };
                    (name, exe)
                };

                out.push(AudioAppSession {
                    pid,
                    app_name,
                    exe_path,
                    volume,
                    muted,
                });
            }
        }
        out.sort_by(|a, b| {
            (a.pid == 0)
                .cmp(&(b.pid == 0))
                .then_with(|| a.app_name.to_ascii_lowercase().cmp(&b.app_name.to_ascii_lowercase()))
        });
        out
    }

    pub fn set_audio_session_volume(target_pid: u32, level: f32) {
        let clamped = level.clamp(0.0, 1.0);
        unsafe {
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return;
            };
            let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
                return;
            };
            let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                return;
            };
            let Ok(session_enum) = mgr.GetSessionEnumerator() else {
                return;
            };
            let Ok(count) = session_enum.GetCount() else {
                return;
            };
            for i in 0..count {
                let Ok(ctrl) = session_enum.GetSession(i) else {
                    continue;
                };
                let Ok(ctrl2): Result<IAudioSessionControl2, _> = ctrl.cast() else {
                    continue;
                };
                let pid = ctrl2.GetProcessId().unwrap_or(u32::MAX);
                let is_sys = target_pid == 0 && ctrl2.IsSystemSoundsSession() == S_OK;
                if pid == target_pid || is_sys {
                    if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                        let _ = vol.SetMasterVolume(clamped, std::ptr::null());
                        if clamped > 0.01 {
                            let _ = vol.SetMute(false, std::ptr::null());
                        }
                    }
                }
            }
        }
    }

    pub fn toggle_audio_session_mute(target_pid: u32) -> bool {
        let mut new_muted = false;
        unsafe {
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return false;
            };
            let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
                return false;
            };
            let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                return false;
            };
            let Ok(session_enum) = mgr.GetSessionEnumerator() else {
                return false;
            };
            let Ok(count) = session_enum.GetCount() else {
                return false;
            };
            for i in 0..count {
                let Ok(ctrl) = session_enum.GetSession(i) else {
                    continue;
                };
                let Ok(ctrl2): Result<IAudioSessionControl2, _> = ctrl.cast() else {
                    continue;
                };
                let pid = ctrl2.GetProcessId().unwrap_or(u32::MAX);
                let is_sys = target_pid == 0 && ctrl2.IsSystemSoundsSession() == S_OK;
                if pid == target_pid || is_sys {
                    if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                        let cur = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                        new_muted = !cur;
                        let _ = vol.SetMute(new_muted, std::ptr::null());
                    }
                }
            }
        }
        new_muted
    }

    /// Lists active WASAPI playback devices (Speakers, Headphones, HDMI Monitor, etc.).
    pub fn list_audio_output_devices() -> Vec<AudioOutputDevice> {
        let mut out = Vec::new();
        unsafe {
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return out;
            };
            let default_id = enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .ok()
                .and_then(|d| d.GetId().ok())
                .and_then(|p| p.to_string().ok())
                .unwrap_or_default();

            let Ok(coll) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
                return out;
            };
            let Ok(count) = coll.GetCount() else {
                return out;
            };
            for i in 0..count {
                let Ok(dev) = coll.Item(i) else {
                    continue;
                };
                let id = dev
                    .GetId()
                    .ok()
                    .and_then(|p| p.to_string().ok())
                    .unwrap_or_default();
                let name = dev
                    .OpenPropertyStore(STGM_READ)
                    .ok()
                    .and_then(|store| store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME).ok())
                    .map(|pv| pv.to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("Audio Output {}", i + 1));
                out.push(AudioOutputDevice {
                    is_default: !default_id.is_empty() && id == default_id,
                    id,
                    name,
                });
            }
        }
        out
    }

    /// Sends a hardware media transport key (Play/Pause, Next, Previous) to the active media player.
    pub fn send_media_key(kind: u8) {
        let vk: VIRTUAL_KEY = match kind {
            0 => VK_MEDIA_PREV_TRACK,
            2 => VK_MEDIA_NEXT_TRACK,
            _ => VK_MEDIA_PLAY_PAUSE,
        };
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        ..Default::default()
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        dwFlags: KEYEVENTF_KEYUP,
                        ..Default::default()
                    },
                },
            },
        ];
        unsafe {
            let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }

    /// Toggles Windows Caffeine (Keep Display & System Awake) using official `SetThreadExecutionState`.
    pub fn set_caffeine(enabled: bool) {
        unsafe {
            if enabled {
                let _ = SetThreadExecutionState(
                    ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED,
                );
            } else {
                let _ = SetThreadExecutionState(ES_CONTINUOUS);
            }
        }
    }

    pub fn open_uri(uri: &str) {
        let mut wide: Vec<u16> = uri.encode_utf16().collect();
        wide.push(0);
        unsafe {
            let _ = ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(wide.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }

    pub fn open_windows_settings(page: &str) {
        if page.is_empty() {
            Self::open_uri("ms-settings:");
        } else {
            Self::open_uri(&format!("ms-settings:{page}"));
        }
    }

    pub fn open_task_manager() {
        let _ = std::process::Command::new("taskmgr.exe").spawn();
    }

    pub fn open_snipping_tool() {
        Self::open_uri("ms-screenclip:");
    }

    pub fn power_lock() {
        unsafe {
            let _ = LockWorkStation();
        }
    }

    pub fn power_sleep() {
        let _ = std::process::Command::new("rundll32.exe")
            .args(["powrprof.dll,SetSuspendState", "0,1,0"])
            .spawn();
    }

    pub fn power_restart() {
        let _ = std::process::Command::new("shutdown.exe")
            .args(["/r", "/t", "0"])
            .spawn();
    }

    pub fn power_shutdown() {
        let _ = std::process::Command::new("shutdown.exe")
            .args(["/s", "/t", "0"])
            .spawn();
    }

    /// Opens Microsoft's official pure Ring-3 COM `IFileOpenDialog` to let the user choose any
    /// file, `.exe`, `.lnk`, or script. Call from a background thread (never on the UI render loop!).
    pub fn pick_file_dialog(title: &str) -> Option<PathBuf> {
        run_open_dialog(title, false)
    }

    /// Opens Microsoft's official pure Ring-3 COM `IFileOpenDialog` (`FOS_PICKFOLDERS`) to let
    /// the user choose any folder. Call from a background thread (never on the UI render loop!).
    pub fn pick_folder_dialog(title: &str) -> Option<PathBuf> {
        run_open_dialog(title, true)
    }
}

fn run_open_dialog(title: &str, pick_folders: bool) -> Option<PathBuf> {
    unsafe {
        let hr_init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = hr_init.is_ok();
        let result = (|| -> Option<PathBuf> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
            let mut opts = dialog.GetOptions().ok()?;
            opts |= FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST;
            if pick_folders {
                opts |= FOS_PICKFOLDERS;
            }
            dialog.SetOptions(opts).ok()?;
            let wide_title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
            let _ = dialog.SetTitle(PCWSTR(wide_title.as_ptr()));
            dialog.Show(None).ok()?;
            let item = dialog.GetResult().ok()?;
            let pw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let path_str = pw.to_string().ok();
            CoTaskMemFree(Some(pw.0 as *const _));
            path_str.filter(|s| !s.is_empty()).map(PathBuf::from)
        })();
        if should_uninit {
            CoUninitialize();
        }
        result
    }
}

fn query_pid_exe(pid: u32) -> Option<String> {
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return None;
        };
        let mut buf = [0u16; 512];
        let mut sz = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut sz,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if ok && sz > 0 {
            Some(String::from_utf16_lossy(&buf[..sz as usize]))
        } else {
            None
        }
    }
}

fn friendly_exe_name(exe: &str) -> String {
    let stem = Path::new(exe)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "App".to_owned());
    match stem.to_ascii_lowercase().as_str() {
        "chrome" => "Chrome".to_owned(),
        "msedge" => "Edge".to_owned(),
        "firefox" => "Firefox".to_owned(),
        "brave" => "Brave".to_owned(),
        "discord" => "Discord".to_owned(),
        "spotify" => "Spotify".to_owned(),
        "whatsapp" | "whatsapp.root" => "WhatsApp".to_owned(),
        "obsidian" => "Obsidian".to_owned(),
        "code" => "VS Code".to_owned(),
        "steam" | "steamwebhelper" => "Steam".to_owned(),
        "vlc" => "VLC".to_owned(),
        "explorer" => "Windows Explorer".to_owned(),
        _ => {
            let mut ch = stem.chars();
            match ch.next() {
                Some(c) => c.to_uppercase().collect::<String>() + ch.as_str(),
                None => "App".to_owned(),
            }
        }
    }
}
