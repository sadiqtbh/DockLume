//! What the Quick Settings panel reads and changes besides the radios and the
//! volume: display brightness, Focus (do not disturb), the battery and
//! battery saver, and night light. Everything here may block: call it from a
//! worker thread with COM initialised.
//!
//! Brightness goes through the display's own control: the WMI brightness
//! class for built-in panels (laptops, tablets), then DDC/CI for external
//! monitors that support it. When neither answers, the slider is left out.

use std::sync::Mutex;

use windows::{
    UI::Shell::FocusSessionManager,
    Win32::{
        Devices::Display::{
            DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
            GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
        },
        Foundation::{LPARAM, RECT},
        Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, CoCreateInstance, CoSetProxyBlanket, EOAC_NONE,
                RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
            },
            Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW},
            Variant::{VARIANT, VT_I4, VT_UI1, VariantClear, VariantToUInt32},
            Wmi::{
                IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY,
                WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE, WBEM_INFINITE, WbemLocator,
            },
        },
    },
    core::{BOOL, BSTR, IUnknown, Param, w},
};

/* ------------------------------------------------------------ brightness */

/// Which control answered last, so a slider drag does not probe again.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Control {
    Wmi,
    Ddc,
}

static CONTROL: Mutex<Option<Control>> = Mutex::new(None);

/// Lets WMI act as the signed-in user on this connection. COM's default only
/// lets it identify the caller, and every query then fails with "access
/// denied", which hid the brightness slider on laptops. The setting belongs to
/// the one interface pointer given, so it is passed on as it is.
fn secure<T>(proxy: &T)
where
    for<'a> &'a T: Param<IUnknown>,
{
    const RPC_C_AUTHN_WINNT: u32 = 10;
    const RPC_C_AUTHZ_NONE: u32 = 0;
    // SAFETY: A live COM proxy; no authentication data is passed.
    let result = unsafe {
        CoSetProxyBlanket(
            proxy,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            None,
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
    };
    if let Err(error) = result {
        eprintln!("docklume: WMI security: {error}");
    }
}

fn wmi() -> Option<IWbemServices> {
    // SAFETY: COM is initialised by the caller's thread.
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let services = locator
            .ConnectServer(
                &BSTR::from("ROOT\\WMI"),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                0,
                &BSTR::new(),
                None,
            )
            .ok()?;
        secure(&services);
        Some(services)
    }
}

fn first(services: &IWbemServices, query: &str) -> Option<IWbemClassObject> {
    // SAFETY: Plain WMI calls on a live connection.
    unsafe {
        let rows = services
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(query),
                WBEM_GENERIC_FLAG_TYPE(WBEM_FLAG_FORWARD_ONLY.0 | WBEM_FLAG_RETURN_IMMEDIATELY.0),
                None,
            )
            .ok()?;
        // The list of results is a connection of its own.
        secure(&rows);
        let mut row = [None];
        let mut returned = 0;
        let _ = rows.Next(WBEM_INFINITE, &mut row, &mut returned);
        if returned == 0 {
            return None;
        }
        row[0].take()
    }
}

fn wmi_get() -> Option<f32> {
    let services = wmi()?;
    let row = first(&services, "SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE")?;
    // SAFETY: The variant is cleared after use.
    unsafe {
        let mut value = VARIANT::default();
        row.Get(w!("CurrentBrightness"), 0, &mut value, None, None).ok()?;
        let percent = VariantToUInt32(&value).ok();
        let _ = VariantClear(&mut value);
        percent.map(|percent| percent.min(100) as f32 / 100.0)
    }
}

fn variant_i4(value: i32) -> VARIANT {
    let mut variant = VARIANT::default();
    // SAFETY: Writes the tag and the matching union member.
    unsafe {
        let inner = &mut *variant.Anonymous.Anonymous;
        inner.vt = VT_I4;
        inner.Anonymous.lVal = value;
    }
    variant
}

fn variant_u1(value: u8) -> VARIANT {
    let mut variant = VARIANT::default();
    // SAFETY: Writes the tag and the matching union member.
    unsafe {
        let inner = &mut *variant.Anonymous.Anonymous;
        inner.vt = VT_UI1;
        inner.Anonymous.bVal = value;
    }
    variant
}

fn wmi_set(value: f32) -> bool {
    let Some(services) = wmi() else {
        return false;
    };
    let Some(row) = first(&services, "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE") else {
        return false;
    };
    // SAFETY: Plain WMI calls; variants are cleared after use.
    unsafe {
        let mut path = VARIANT::default();
        if row.Get(w!("__PATH"), 0, &mut path, None, None).is_err() {
            return false;
        }
        let path_text = BSTR::from(
            windows::Win32::System::Variant::VariantToStringAlloc(&path)
                .ok()
                .and_then(|text| {
                    let owned = text.to_string().ok();
                    windows::Win32::System::Com::CoTaskMemFree(Some(text.0.cast()));
                    owned
                })
                .unwrap_or_default(),
        );
        let _ = VariantClear(&mut path);
        let mut class = None;
        if services
            .GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), WBEM_GENERIC_FLAG_TYPE(0), None, Some(&mut class), None)
            .is_err()
        {
            return false;
        }
        let Some(class) = class else {
            return false;
        };
        let mut signature = None;
        if class.GetMethod(w!("WmiSetBrightness"), 0, &mut signature, std::ptr::null_mut()).is_err() {
            return false;
        }
        let Some(input) = signature.and_then(|signature| signature.SpawnInstance(0).ok()) else {
            return false;
        };
        let timeout = variant_i4(1);
        let level = variant_u1((value.clamp(0.0, 1.0) * 100.0).round() as u8);
        let _ = input.Put(w!("Timeout"), 0, &timeout, 0);
        let _ = input.Put(w!("Brightness"), 0, &level, 0);
        services
            .ExecMethod(&path_text, &BSTR::from("WmiSetBrightness"), WBEM_GENERIC_FLAG_TYPE(0), None, &input, None, None)
            .is_ok()
    }
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the vector passed by `monitors`.
    let list = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
    list.push(monitor);
    BOOL(1)
}

fn monitors() -> Vec<HMONITOR> {
    let mut list: Vec<HMONITOR> = Vec::new();
    // SAFETY: The callback only pushes into `list`, which outlives the call.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

/// Runs `each` on every physical monitor that answers DDC/CI brightness.
fn with_ddc(mut each: impl FnMut(&PHYSICAL_MONITOR, u32, u32, u32) -> bool) -> bool {
    let mut any = false;
    for monitor in monitors() {
        // SAFETY: The physical monitor handles are destroyed below.
        unsafe {
            let mut count = 0;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count).is_err() || count == 0 {
                continue;
            }
            let mut physical = vec![PHYSICAL_MONITOR::default(); count as usize];
            if GetPhysicalMonitorsFromHMONITOR(monitor, &mut physical).is_err() {
                continue;
            }
            for item in &physical {
                let (mut low, mut now, mut high) = (0, 0, 0);
                if GetMonitorBrightness(item.hPhysicalMonitor, &mut low, &mut now, &mut high) != 0 && high > low {
                    any |= each(item, low, now, high);
                }
            }
            let _ = DestroyPhysicalMonitors(&physical);
        }
    }
    any
}

fn ddc_get() -> Option<f32> {
    let mut value = None;
    with_ddc(|_, low, now, high| {
        if value.is_none() {
            value = Some((now.saturating_sub(low)) as f32 / (high - low) as f32);
        }
        true
    });
    value.map(|value| value.clamp(0.0, 1.0))
}

fn ddc_set(value: f32) -> bool {
    with_ddc(|item, low, _, high| {
        let level = low + ((high - low) as f32 * value.clamp(0.0, 1.0)).round() as u32;
        // SAFETY: A live physical monitor handle.
        unsafe { SetMonitorBrightness(item.hPhysicalMonitor, level) != 0 }
    })
}

/// The display brightness, `0` to `1`; `None` when no display lets Docklume
/// change it (most desktop monitors without DDC/CI).
#[must_use]
pub fn brightness() -> Option<f32> {
    if let Some(value) = wmi_get() {
        *CONTROL.lock().ok()? = Some(Control::Wmi);
        return Some(value);
    }
    let value = ddc_get()?;
    *CONTROL.lock().ok()? = Some(Control::Ddc);
    Some(value)
}

/// Sets the display brightness, `0` to `1`.
pub fn set_brightness(value: f32) -> bool {
    let control = CONTROL.lock().ok().and_then(|control| *control);
    match control {
        Some(Control::Wmi) => wmi_set(value),
        Some(Control::Ddc) => ddc_set(value),
        None => wmi_set(value) || ddc_set(value),
    }
}

/* ----------------------------------------------------------------- focus */

/// Whether Focus (which silences notifications) is on; `None` when Windows
/// does not let other apps start or stop it, so the tile opens its settings.
#[must_use]
pub fn focus() -> Option<bool> {
    if !FocusSessionManager::IsSupported().ok()? {
        return None;
    }
    FocusSessionManager::GetDefault().ok()?.IsFocusActive().ok()
}

/// Starts or stops Focus. Returns whether Windows did it.
pub fn set_focus(on: bool) -> bool {
    let Ok(manager) = FocusSessionManager::GetDefault() else {
        return false;
    };
    if on {
        manager.TryStartFocusSession().is_ok()
    } else {
        manager.DeactivateFocus().is_ok()
    }
}

/* --------------------------------------------------------------- battery */

/// The battery, when the PC has one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    /// Battery saver is on.
    pub saver: bool,
}

#[must_use]
pub fn battery() -> Option<Battery> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: A correctly sized out structure.
    unsafe { GetSystemPowerStatus(&mut status).ok()? };
    // 128 = no system battery, 255 = unknown.
    if status.BatteryFlag & 128 != 0 || status.BatteryFlag == 255 || status.BatteryLifePercent > 100 {
        return None;
    }
    Some(Battery {
        percent: status.BatteryLifePercent,
        charging: status.ACLineStatus == 1,
        saver: status.SystemStatusFlag == 1,
    })
}

/* ----------------------------------------------------------- night light */

/// Whether night light is on, read from the state Windows keeps for it;
/// `None` when it cannot be read. Windows offers apps no way to change it,
/// so the tile opens its settings page.
#[must_use]
pub fn night_light() -> Option<bool> {
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\CloudStore\\Store\\DefaultAccount\\Current\\default$windows.data.bluelightreduction.bluelightreductionstate\\windows.data.bluelightreduction.bluelightreductionstate");
    let mut size = 0u32;
    // SAFETY: First call reads the size, the second fills the buffer.
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, key, w!("Data"), RRF_RT_REG_BINARY, None, None, Some(&mut size)).is_err() || size < 24 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if RegGetValueW(HKEY_CURRENT_USER, key, w!("Data"), RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr().cast()), Some(&mut size)).is_err() {
            return None;
        }
        // The state record carries 0x15 at byte 18 while night light is on
        // and 0x13 while it is off.
        match data.get(18) {
            Some(0x15) => Some(true),
            Some(0x13) => Some(false),
            _ => None,
        }
    }
}
