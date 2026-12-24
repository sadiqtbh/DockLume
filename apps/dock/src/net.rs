//! Wi-Fi networks and the radios (Wi-Fi, Bluetooth, airplane mode) for the
//! network panel. Everything here may block: call it from a worker thread.

use windows::{
    Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState},
    Win32::{
        Foundation::HANDLE,
        NetworkManagement::WiFi::{
            WLAN_AVAILABLE_NETWORK, WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_ATTRIBUTES,
            WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST, WlanCloseHandle, WlanConnect,
            WlanEnumInterfaces, WlanFreeMemory, WlanGetAvailableNetworkList,
            WlanOpenHandle, WlanQueryInterface, WlanScan, dot11_BSS_type_any,
            wlan_connection_mode_profile, wlan_interface_state_connected,
            wlan_intf_opcode_current_connection,
        },
    },
    core::{GUID, PCWSTR},
};

/// A Wi-Fi network in range.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WifiNet {
    pub ssid: String,
    /// Signal quality, `0` to `100`.
    pub quality: u32,
    pub secure: bool,
    /// Windows has a saved profile for it, so it connects without a password.
    pub profile: Option<String>,
    pub connected: bool,
}

struct Wlan(HANDLE);

impl Wlan {
    fn open() -> Option<Self> {
        let mut version = 0;
        let mut handle = HANDLE::default();
        // SAFETY: Out parameters are valid.
        let status = unsafe { WlanOpenHandle(2, None, &mut version, &mut handle) };
        (status == 0).then_some(Self(handle))
    }

    /// The first wireless adapter.
    fn adapter(&self) -> Option<GUID> {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        // SAFETY: The list is freed below.
        unsafe {
            if WlanEnumInterfaces(self.0, None, &mut list) != 0 || list.is_null() {
                return None;
            }
            let guid = ((*list).dwNumberOfItems > 0).then(|| (*list).InterfaceInfo[0].InterfaceGuid);
            WlanFreeMemory(list.cast());
            guid
        }
    }
}

impl Drop for Wlan {
    fn drop(&mut self) {
        // SAFETY: The handle was opened by `open`.
        unsafe {
            let _ = WlanCloseHandle(self.0, None);
        }
    }
}

fn text(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// Asks the adapter to look for networks again.
pub fn wifi_scan() {
    if let Some(wlan) = Wlan::open()
        && let Some(adapter) = wlan.adapter()
    {
        // SAFETY: Valid handle and adapter.
        unsafe {
            let _ = WlanScan(wlan.0, &adapter, None, None, None);
        }
    }
}

/// The networks in range, strongest first, and the one connected. `None` when
/// the PC has no Wi-Fi adapter.
#[must_use]
pub fn wifi_list() -> Option<Vec<WifiNet>> {
    let wlan = Wlan::open()?;
    let adapter = wlan.adapter()?;
    let connected = connected_ssid(&wlan, &adapter);
    let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
    let mut nets: Vec<WifiNet> = Vec::new();
    // SAFETY: The list is freed below; the slice stays inside it.
    unsafe {
        if WlanGetAvailableNetworkList(wlan.0, &adapter, 0, None, &mut list) != 0 || list.is_null() {
            return Some(nets);
        }
        let items: &[WLAN_AVAILABLE_NETWORK] =
            std::slice::from_raw_parts((*list).Network.as_ptr(), (*list).dwNumberOfItems as usize);
        for item in items {
            let length = (item.dot11Ssid.uSSIDLength as usize).min(32);
            let ssid = String::from_utf8_lossy(&item.dot11Ssid.ucSSID[..length]).into_owned();
            if ssid.is_empty() {
                continue;
            }
            let profile = text(&item.strProfileName);
            let net = WifiNet {
                connected: connected.as_deref() == Some(ssid.as_str()),
                quality: item.wlanSignalQuality,
                secure: item.bSecurityEnabled.as_bool(),
                profile: (!profile.is_empty()).then_some(profile),
                ssid,
            };
            match nets.iter_mut().find(|other| other.ssid == net.ssid) {
                Some(other) => {
                    if net.quality > other.quality {
                        other.quality = net.quality;
                    }
                    other.connected |= net.connected;
                    if other.profile.is_none() {
                        other.profile = net.profile;
                    }
                }
                None => nets.push(net),
            }
        }
        WlanFreeMemory(list.cast());
    }
    nets.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then(b.quality.cmp(&a.quality))
            .then(a.ssid.cmp(&b.ssid))
    });
    Some(nets)
}

fn connected_ssid(wlan: &Wlan, adapter: &GUID) -> Option<String> {
    let mut size = 0;
    let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: The data is freed below.
    unsafe {
        if WlanQueryInterface(
            wlan.0,
            adapter,
            wlan_intf_opcode_current_connection,
            None,
            &mut size,
            &mut data,
            None,
        ) != 0
            || data.is_null()
        {
            return None;
        }
        let attributes = &*data.cast::<WLAN_CONNECTION_ATTRIBUTES>();
        let ssid = (attributes.isState == wlan_interface_state_connected).then(|| {
            let ssid = &attributes.wlanAssociationAttributes.dot11Ssid;
            let length = (ssid.uSSIDLength as usize).min(32);
            String::from_utf8_lossy(&ssid.ucSSID[..length]).into_owned()
        });
        WlanFreeMemory(data.cast_const());
        ssid
    }
}

/// Connects to a network Windows already has a profile for.
pub fn wifi_connect(profile: &str) -> bool {
    let Some(wlan) = Wlan::open() else {
        return false;
    };
    let Some(adapter) = wlan.adapter() else {
        return false;
    };
    let wide: Vec<u16> = profile.encode_utf16().chain(Some(0)).collect();
    let parameters = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: PCWSTR(wide.as_ptr()),
        pDot11Ssid: std::ptr::null_mut(),
        pDesiredBssidList: std::ptr::null_mut(),
        dot11BssType: dot11_BSS_type_any,
        dwFlags: 0,
    };
    // SAFETY: `wide` and `parameters` outlive the call.
    unsafe { WlanConnect(wlan.0, &adapter, &parameters, None) == 0 }
}

/// State of the radios the PC has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Radios {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    /// Airplane mode as this dock set it, or every radio the PC has is off
    /// (needs at least two radios, so a lone Bluetooth switch is not "airplane").
    pub airplane: bool,
}

static AIRPLANE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Remembers that airplane mode was turned on (or off) from the panel.
pub fn set_airplane_flag(on: bool) {
    AIRPLANE.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn radios_list() -> Vec<Radio> {
    let _ = Radio::RequestAccessAsync().and_then(|operation| operation.join());
    let Ok(radios) = Radio::GetRadiosAsync().and_then(|operation| operation.join()) else {
        return Vec::new();
    };
    (0..radios.Size().unwrap_or(0))
        .filter_map(|index| radios.GetAt(index).ok())
        .collect()
}

/// Reads the radios.
#[must_use]
pub fn radios() -> Radios {
    let mut state = Radios::default();
    for radio in radios_list() {
        let on = radio.State().is_ok_and(|value| value == RadioState::On);
        match radio.Kind() {
            Ok(RadioKind::WiFi) => state.wifi = Some(on),
            Ok(RadioKind::Bluetooth) => state.bluetooth = Some(on),
            _ => {}
        }
    }
    let known = [state.wifi, state.bluetooth];
    let any_on = known.iter().flatten().any(|on| *on);
    if any_on {
        AIRPLANE.store(false, std::sync::atomic::Ordering::Relaxed);
    }
    state.airplane = !any_on
        && (AIRPLANE.load(std::sync::atomic::Ordering::Relaxed) || known.iter().flatten().count() >= 2);
    state
}

/// Turns every radio of `kind` on or off. `None` is all of them.
pub fn set_radios(kind: Option<RadioKind>, on: bool) {
    let wanted = if on { RadioState::On } else { RadioState::Off };
    for radio in radios_list() {
        if kind.is_none_or(|kind| radio.Kind().is_ok_and(|other| other == kind)) {
            let result = radio.SetStateAsync(wanted).and_then(|operation| operation.join());
            if result.is_ok_and(|status| status != RadioAccessStatus::Allowed) {
                eprintln!("docklume: radio change not allowed");
            }
        }
    }
}
