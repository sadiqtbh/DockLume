//! Bluetooth devices for the Quick Settings Bluetooth panel: the devices
//! paired with this PC, whether each is connected, and connecting or
//! disconnecting the ones Windows lets an app do that for.
//!
//! Windows has no general "connect this device" call. Audio devices
//! (headphones, speakers, headsets) are connected and disconnected the way
//! Windows' own Settings does it: through the Bluetooth audio driver's
//! one-shot reconnect / disconnect request on the device's audio endpoint.
//! Other devices (mice, keyboards, phones, Bluetooth LE gadgets) connect on
//! their own when used; for them the panel only shows their state.
//!
//! Everything here may block: call it from a worker thread with COM
//! initialised.

use std::ffi::c_void;

use windows::{
    Devices::{
        Bluetooth::{
            BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice, BluetoothMajorClass,
        },
        Enumeration::DeviceInformation,
    },
    Win32::{
        Media::{
            Audio::{
                DEVICE_STATEMASK_ALL, IConnector, IDeviceTopology, IMMDeviceEnumerator, IPart,
                MMDeviceEnumerator, eAll,
            },
            KernelStreaming::{IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0, KSPROPERTY_TYPE_GET},
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance},
    },
    core::{GUID, Interface},
};

/// `KSPROPSETID_BtAudio`: the Bluetooth audio driver's property set.
const KSPROPSETID_BT_AUDIO: GUID = GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d);
const KSPROPERTY_ONESHOT_RECONNECT: u32 = 0;
const KSPROPERTY_ONESHOT_DISCONNECT: u32 = 1;

/// A device paired with this PC.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BtDevice {
    pub name: String,
    pub address: u64,
    pub connected: bool,
    /// Headphones, speakers or a headset: the panel can connect and
    /// disconnect it.
    pub audio: bool,
    /// Bluetooth LE (connects when an app uses it).
    pub low_energy: bool,
}

impl BtDevice {
    /// Whether the panel offers Connect / Disconnect for it.
    #[must_use]
    pub fn can_switch(&self) -> bool {
        self.audio
    }
}

fn find(selector: windows::core::Result<windows::core::HSTRING>) -> Vec<String> {
    let Ok(selector) = selector else {
        return Vec::new();
    };
    let Ok(found) = DeviceInformation::FindAllAsyncAqsFilter(&selector).and_then(|operation| operation.join()) else {
        return Vec::new();
    };
    (0..found.Size().unwrap_or(0))
        .filter_map(|index| found.GetAt(index).ok())
        .filter_map(|info| info.Id().ok().map(|id| id.to_string()))
        .collect()
}

/// The paired devices, connected ones first, then by name.
#[must_use]
pub fn devices() -> Vec<BtDevice> {
    let mut list: Vec<BtDevice> = Vec::new();
    for id in find(BluetoothDevice::GetDeviceSelectorFromPairingState(true)) {
        let Ok(device) = BluetoothDevice::FromIdAsync(&windows::core::HSTRING::from(&id)).and_then(|operation| operation.join()) else {
            continue;
        };
        let name = device.Name().map(|name| name.to_string()).unwrap_or_default();
        let address = device.BluetoothAddress().unwrap_or(0);
        let connected = device.ConnectionStatus().is_ok_and(|status| status == BluetoothConnectionStatus::Connected);
        let audio = device
            .ClassOfDevice()
            .and_then(|class| class.MajorClass())
            .is_ok_and(|major| major == BluetoothMajorClass::AudioVideo);
        let _ = device.Close();
        if name.trim().is_empty() || address == 0 {
            continue;
        }
        list.push(BtDevice {
            name,
            address,
            connected,
            audio,
            low_energy: false,
        });
    }
    for id in find(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)) {
        let Ok(device) = BluetoothLEDevice::FromIdAsync(&windows::core::HSTRING::from(&id)).and_then(|operation| operation.join()) else {
            continue;
        };
        let name = device.Name().map(|name| name.to_string()).unwrap_or_default();
        let address = device.BluetoothAddress().unwrap_or(0);
        let connected = device.ConnectionStatus().is_ok_and(|status| status == BluetoothConnectionStatus::Connected);
        let _ = device.Close();
        if name.trim().is_empty() || address == 0 || list.iter().any(|known| known.address == address) {
            continue;
        }
        list.push(BtDevice {
            name,
            address,
            connected,
            audio: false,
            low_energy: true,
        });
    }
    list.sort_by(|a, b| b.connected.cmp(&a.connected).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    list
}

/// Connects (`true`) or disconnects a paired audio device. `false` when no
/// Bluetooth audio endpoint of that device answered.
pub fn set_connected(address: u64, name: &str, connect: bool) -> bool {
    let mac = format!("{address:012x}");
    let name = name.to_lowercase();
    let mut asked: Vec<String> = Vec::new();
    // SAFETY: Plain COM calls; every object is released when dropped, and
    // the property buffer lives for the duration of the call.
    unsafe {
        let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
            return false;
        };
        let Ok(endpoints) = enumerator.EnumAudioEndpoints(eAll, windows::Win32::Media::Audio::DEVICE_STATE(DEVICE_STATEMASK_ALL)) else {
            return false;
        };
        let mut done = false;
        for index in 0..endpoints.GetCount().unwrap_or(0) {
            let Ok(endpoint) = endpoints.Item(index) else { continue };
            let Ok(topology) = endpoint.Activate::<IDeviceTopology>(CLSCTX_ALL, None) else { continue };
            let Ok(connector) = topology.GetConnector(0) else { continue };
            let Ok(other): windows::core::Result<IConnector> = connector.GetConnectedTo() else { continue };
            let Ok(part) = other.cast::<IPart>() else { continue };
            let Ok(filter) = part.GetTopologyObject() else { continue };
            let Ok(raw) = filter.GetDeviceId() else { continue };
            let filter_id = raw.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(raw.0 as *const c_void));
            let device_id = filter_id.to_lowercase();
            // Stereo (A2DP) filters carry the device's address; hands-free
            // (HFP) ones do not, so those match by the endpoint's name.
            let ours = if device_id.contains("bthenum") {
                device_id.contains(&mac)
            } else if device_id.contains("bthhfenum") {
                !name.is_empty() && docklume_shell::audio::friendly_name(&endpoint).to_lowercase().contains(&name)
            } else {
                false
            };
            if !ours || asked.contains(&device_id) {
                continue;
            }
            asked.push(device_id);
            // The KS filter itself answers IKsControl, opened as a device.
            let Ok(filter_device) = enumerator.GetDevice(&windows::core::HSTRING::from(filter_id.as_str())) else { continue };
            let Ok(control) = filter_device.Activate::<IKsControl>(CLSCTX_ALL, None) else { continue };
            let property = KSIDENTIFIER {
                Anonymous: KSIDENTIFIER_0 {
                    Anonymous: KSIDENTIFIER_0_0 {
                        Set: KSPROPSETID_BT_AUDIO,
                        Id: if connect { KSPROPERTY_ONESHOT_RECONNECT } else { KSPROPERTY_ONESHOT_DISCONNECT },
                        Flags: KSPROPERTY_TYPE_GET,
                    },
                },
            };
            let mut returned = 0u32;
            // The driver acts on the request and may still answer with an
            // error code (there is no data to return), so reaching the
            // device's endpoint is what counts.
            let _ = control.KsProperty(
                (&raw const property).cast(),
                size_of::<KSIDENTIFIER>() as u32,
                std::ptr::null_mut(),
                0,
                &mut returned,
            );
            done = true;
        }
        done
    }
}
