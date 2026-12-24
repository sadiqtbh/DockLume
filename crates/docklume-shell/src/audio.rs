//! Output devices for the sound panel: list them, make one the default, and
//! read or set the volume and mute of the current one.
//!
//! Each call opens what it needs and releases it, so a device change is
//! always respected. Call from a thread with COM initialised.

#![allow(non_snake_case)]

use std::ffi::c_void;

use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::{
            DEVICE_STATE_ACTIVE, Endpoints::IAudioEndpointVolume, IMMDevice, IMMDeviceEnumerator,
            MMDeviceEnumerator, eConsole, eMultimedia, eCommunications, eRender,
        },
        System::Com::{
            CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ,
            StructuredStorage::PropVariantToStringAlloc,
        },
    },
    core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, PCWSTR, Result, interface},
};

/// `PKEY_Device_FriendlyName`.
const FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

/// Windows' own interface to change the default device. It is not in the
/// public headers; the method order is the one every sound utility uses.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn GetMixFormat(&self, device: PCWSTR, format: *mut *mut c_void) -> HRESULT;
    fn GetDeviceFormat(&self, device: PCWSTR, default: i32, format: *mut *mut c_void) -> HRESULT;
    fn ResetDeviceFormat(&self, device: PCWSTR) -> HRESULT;
    fn SetDeviceFormat(&self, device: PCWSTR, a: *mut c_void, b: *mut c_void) -> HRESULT;
    fn GetProcessingPeriod(
        &self,
        device: PCWSTR,
        default: i32,
        a: *mut i64,
        b: *mut i64,
    ) -> HRESULT;
    fn SetProcessingPeriod(&self, device: PCWSTR, a: *mut i64) -> HRESULT;
    fn GetShareMode(&self, device: PCWSTR, a: *mut c_void) -> HRESULT;
    fn SetShareMode(&self, device: PCWSTR, a: *mut c_void) -> HRESULT;
    fn GetPropertyValue(
        &self,
        device: PCWSTR,
        a: i32,
        key: *const c_void,
        value: *mut c_void,
    ) -> HRESULT;
    fn SetPropertyValue(
        &self,
        device: PCWSTR,
        a: i32,
        key: *const c_void,
        value: *mut c_void,
    ) -> HRESULT;
    fn SetDefaultEndpoint(&self, device: PCWSTR, role: i32) -> HRESULT;
    fn SetEndpointVisibility(&self, device: PCWSTR, visible: i32) -> HRESULT;
}

/// `CPolicyConfigClient`.
const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// A sound output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub current: bool,
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    // SAFETY: Plain COM creation.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn take_string(text: windows::core::PWSTR) -> String {
    // SAFETY: A string allocated by COM, freed here.
    unsafe {
        let value = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0.cast_const().cast()));
        value
    }
}

/// The friendly name of a sound endpoint ("Headphones (Kisonli B3)").
#[must_use]
pub fn friendly_name(device: &IMMDevice) -> String {
    // SAFETY: Plain property store reads on a live device.
    unsafe {
        let Ok(store) = device.OpenPropertyStore(STGM_READ) else {
            return String::new();
        };
        let Ok(value) = store.GetValue(&FRIENDLY_NAME) else {
            return String::new();
        };
        PropVariantToStringAlloc(&value).map(take_string).unwrap_or_default()
    }
}

/// The active sound outputs, with the default one marked.
#[must_use]
pub fn outputs() -> Vec<Output> {
    let mut list = Vec::new();
    // SAFETY: Plain COM calls; strings are freed by `take_string`.
    unsafe {
        let Ok(enumerator) = enumerator() else {
            return list;
        };
        let current = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .and_then(|device| device.GetId())
            .map(take_string)
            .unwrap_or_default();
        let Ok(devices) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
            return list;
        };
        for index in 0..devices.GetCount().unwrap_or(0) {
            let Ok(device) = devices.Item(index) else {
                continue;
            };
            let Ok(id) = device.GetId().map(take_string) else {
                continue;
            };
            list.push(Output {
                current: id == current,
                name: friendly_name(&device),
                id,
            });
        }
    }
    list
}

/// Makes `id` the default output for every role.
pub fn set_default_output(id: &str) -> Result<()> {
    let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
    // SAFETY: `wide` outlives the calls.
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL)?;
        for role in [eConsole, eMultimedia, eCommunications] {
            policy
                .SetDefaultEndpoint(PCWSTR(wide.as_ptr()), role.0)
                .ok()?;
        }
    }
    Ok(())
}

/// The default output's volume endpoint.
pub fn endpoint() -> Result<IAudioEndpointVolume> {
    // SAFETY: Plain COM calls.
    unsafe {
        enumerator()?
            .GetDefaultAudioEndpoint(eRender, eConsole)?
            .Activate(CLSCTX_ALL, None)
    }
}

/// Volume `0.0` to `1.0` and whether it is muted.
#[must_use]
pub fn volume() -> Option<(f32, bool)> {
    let endpoint = endpoint().ok()?;
    // SAFETY: Plain calls on a live endpoint.
    unsafe {
        Some((
            endpoint.GetMasterVolumeLevelScalar().ok()?,
            endpoint.GetMute().ok()?.as_bool(),
        ))
    }
}

/// Sets the volume (`0.0` to `1.0`); raising it ends mute.
pub fn set_volume(value: f32) -> Result<()> {
    let endpoint = endpoint()?;
    // SAFETY: Plain calls on a live endpoint; the event context is null.
    unsafe {
        endpoint.SetMasterVolumeLevelScalar(value.clamp(0.0, 1.0), std::ptr::null())?;
        if value > 0.0 && endpoint.GetMute()?.as_bool() {
            endpoint.SetMute(false, std::ptr::null())?;
        }
    }
    Ok(())
}

/// Mutes or unmutes the current output.
pub fn set_muted(muted: bool) -> Result<()> {
    // SAFETY: A plain call on a live endpoint.
    unsafe { endpoint()?.SetMute(muted, std::ptr::null()) }
}
