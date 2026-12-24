//! Starting Docklume when the user signs in.
//!
//! A scheduled task with a logon trigger, not the `Run` registry key: Windows
//! launches `Run` entries several seconds after the desktop appears, at low
//! priority, so the full Windows taskbar showed for a long while at every
//! sign-in. A logon task starts with the session. Creating one for yourself
//! needs no administrator rights.
//!
//! Inside an MSIX package the logon task is replaced by the package's own
//! `windows.startupTask` (id `DocklumeStartup`): a task pointing into the
//! package folder would break on every update, and the user manages the
//! package's startup entry in Settings > Apps > Startup and Task Manager.
//!
//! Whether autostart is on is also written to `HKCU\Software\Docklume`, because
//! task registrations cannot be read without administrator rights and the
//! watchdog has to know it instantly while Windows shuts down.

use std::{env, fs, os::windows::process::CommandExt, path::PathBuf, process::Command};

use windows::{
    ApplicationModel::{StartupTask, StartupTaskState},
    Win32::{
        Foundation::{E_FAIL, WIN32_ERROR},
        Storage::Packaging::Appx::GetCurrentPackageFullName,
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
            RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteValueW,
            RegGetValueW, RegSetValueExW,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

/// The value Docklume used to add under `Run`, before the logon task.
const LEGACY_RUN_VALUE: PCWSTR = w!("Docklume");
const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const DOCKLUME_KEY: PCWSTR = w!(r"Software\Docklume");
const MARKER_VALUE: PCWSTR = w!("Autostart");
/// The program the logon entry starts, to notice when it is out of date.
const TARGET_VALUE: PCWSTR = w!("AutostartTarget");
/// `schtasks.exe` runs without a console window.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The id of the package's startup task in `AppxManifest.xml`.
const STARTUP_TASK_ID: &str = "DocklumeStartup";
/// `APPMODEL_ERROR_NO_PACKAGE`: the process has no package identity.
const NO_PACKAGE: WIN32_ERROR = WIN32_ERROR(15700);

/// `true` when running from an MSIX package (the Microsoft Store build).
#[must_use]
pub fn packaged() -> bool {
    let mut length = 0u32;
    // SAFETY: Only asks for the length of the package name; no buffer is passed.
    unsafe { GetCurrentPackageFullName(&mut length, None) != NO_PACKAGE }
}

fn startup_task() -> windows::core::Result<StartupTask> {
    // The calling thread may be a plain worker thread. Already initialized in
    // another mode is fine; it only matters that COM is usable.
    // SAFETY: Initializes COM for this thread; the result is deliberately ignored.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    StartupTask::GetAsync(&HSTRING::from(STARTUP_TASK_ID))?.join()
}

fn set_packaged(on: bool) -> windows::core::Result<()> {
    let task = startup_task()?;
    if on {
        let state = task.RequestEnableAsync()?.join()?;
        let enabled = matches!(state, StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy);
        set_marker(enabled)?;
        if !enabled {
            // Turned off in Windows Settings or Task Manager, or by policy:
            // only the user can turn it back on there.
            return Err(windows::core::Error::new(
                E_FAIL,
                "Windows has Docklume's startup entry turned off (Settings > Apps > Startup).",
            ));
        }
        Ok(())
    } else {
        task.Disable()?;
        set_marker(false)
    }
}

/// Inside a package, copies the state of the startup task (which the user can
/// change in Windows Settings and Task Manager) to the registry marker the
/// watchdog reads. Does nothing outside a package.
pub fn sync_with_system() {
    if !packaged() {
        return;
    }
    if let Ok(task) = startup_task()
        && let Ok(state) = task.State()
    {
        let _ = set_marker(matches!(
            state,
            StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy
        ));
    }
}

/// Starts `exe` at every sign-in, or stops doing so (`None`).
pub fn set(exe: Option<&str>) -> windows::core::Result<()> {
    if packaged() {
        return set_packaged(exe.is_some());
    }
    match exe {
        Some(exe) => {
            if create_task(exe) {
                // Only one entry should remain, but a leftover does no harm:
                // a second dock closes itself.
                let _ = delete_legacy_run_value();
            } else {
                // Without the Task Scheduler service, the slower `Run` entry
                // still starts the dock.
                set_legacy_run_value(exe)?;
            }
            let _ = set_target(exe);
            set_marker(true)
        }
        None => {
            delete_task();
            // Turned off first, so a failure below never leaves it reading on.
            set_marker(false)?;
            delete_legacy_run_value()
        }
    }
}

/// What to do about the logon entry when the dock starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Upkeep {
    /// Nothing: the user turned it off, or the entry is right.
    Leave,
    /// Create the entry, or point it at the running program.
    Register,
}

/// `choice` is the saved on/off choice (`None`: never made, the first run or
/// a clean reinstall), `target` the program the entry was made for and
/// `present` whether Windows still has the entry.
fn upkeep(
    choice: Option<bool>,
    target: Option<&str>,
    present: bool,
    exe: &str,
    exists: impl Fn(&str) -> bool,
) -> Upkeep {
    match choice {
        Some(false) => Upkeep::Leave,
        None => Upkeep::Register,
        Some(true) => match target {
            Some(target) if target.eq_ignore_ascii_case(exe) && present => Upkeep::Leave,
            // Another working copy owns the entry (an installed Docklume while
            // this one runs from elsewhere). The portable app is different: it
            // unpacks each version to its own folder, and the newest one wins.
            Some(target)
                if present
                    && exists(target)
                    && !(portable_copy(target) && portable_copy(exe)) =>
            {
                Upkeep::Leave
            }
            _ => Upkeep::Register,
        },
    }
}

/// Whether `exe` is in a folder the portable app unpacked itself to.
fn portable_copy(exe: &str) -> bool {
    exe.to_lowercase().contains("\\docklume\\runtime-")
}

/// Makes sure Docklume starts at sign-in unless the user turned that off:
/// it is on from the first run, and an entry that was lost or that points at a
/// program that is gone is made again. `exe` is the dock's program.
pub fn ensure(exe: &str) {
    // A development build must not take over the installed one's entry.
    if cfg!(debug_assertions) {
        return;
    }
    if packaged() {
        // The package's manifest declares its entry; Windows keeps the user's
        // choice, and asking again after they turned it off is refused.
        if saved_choice().is_none() {
            let _ = set_packaged(true);
        }
        sync_with_system();
        return;
    }
    // An entry from before the logon task counts as "on".
    let choice = saved_choice().or_else(|| legacy_run_value_exists().then_some(true));
    if choice == Some(false) {
        return;
    }
    let target = saved_target();
    let present = task_exists() || legacy_run_value_exists();
    if upkeep(choice, target.as_deref(), present, exe, |path| PathBuf::from(path).exists())
        == Upkeep::Register
        && let Err(error) = set(Some(exe))
    {
        eprintln!("docklume: start at sign-in: {error}");
    }
}

/// `true` if Docklume is set to start when the user signs in. Reads only the
/// registry, so it is instant and works while Windows shuts down.
#[must_use]
pub fn is_enabled() -> bool {
    marker() || legacy_run_value_exists()
}

/// The dock's own check when it starts (see [`ensure`]). It also moves an
/// entry made by an older Docklume (the `Run` key) to the faster logon task.
pub fn ensure_for_this_program() {
    let Ok(exe) = env::current_exe() else {
        return;
    };
    let exe = exe.to_string_lossy();
    if !cfg!(debug_assertions) && !packaged() && legacy_run_value_exists() {
        let _ = set(Some(&exe));
        return;
    }
    ensure(&exe);
}

fn task_exists() -> bool {
    schtasks(&["/Query", "/TN", &task_name()])
}

/// The task name: one per user, since task names are shared by the whole PC.
fn task_name() -> String {
    format!("Docklume ({})", env::var("USERNAME").unwrap_or_default())
}

fn schtasks(args: &[&str]) -> bool {
    let system =
        env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    Command::new(system.join(r"System32\schtasks.exe"))
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|output| output.status.success())
}

fn create_task(exe: &str) -> bool {
    let user = match (env::var("USERDOMAIN"), env::var("USERNAME")) {
        (Ok(domain), Ok(name)) => format!("{domain}\\{name}"),
        (_, Ok(name)) => name,
        _ => return false,
    };
    let path = env::temp_dir().join(format!("docklume-autostart-{}.xml", std::process::id()));
    // schtasks wants the definition as UTF-16 with a byte order mark.
    let bytes: Vec<u8> = std::iter::once(0xFEFF_u16)
        .chain(task_xml(&user, exe).encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    if fs::write(&path, bytes).is_err() {
        return false;
    }
    let created = schtasks(&[
        "/Create",
        "/TN",
        &task_name(),
        "/XML",
        &path.to_string_lossy(),
        "/F",
    ]);
    let _ = fs::remove_file(&path);
    created
}

fn delete_task() {
    // Deleting a task that does not exist fails harmlessly.
    schtasks(&["/Delete", "/TN", &task_name(), "/F"]);
}

/// The task: at this user's sign-in, run `exe` as them, without admin rights,
/// at normal priority (tasks default to below normal), on battery too, with
/// no time limit.
fn task_xml(user: &str, exe: &str) -> String {
    let user = escape(user);
    let exe = escape(exe);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Starts the Docklume dock when you sign in. Turn it off in Docklume Settings.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn marker() -> bool {
    saved_choice() == Some(true)
}

/// The on/off choice, or `None` if none was ever saved.
fn saved_choice() -> Option<bool> {
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: `value` and `size` describe a valid 4-byte buffer.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            DOCKLUME_KEY,
            MARKER_VALUE,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(value != 0)
}

fn saved_target() -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    // SAFETY: `buffer` and `size` describe the same valid buffer.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            DOCKLUME_KEY,
            TARGET_VALUE,
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let length = buffer.iter().position(|&unit| unit == 0)?;
    (status.is_ok() && length > 0).then(|| String::from_utf16_lossy(&buffer[..length]))
}

fn set_target(exe: &str) -> windows::core::Result<()> {
    let text: Vec<u16> = exe.encode_utf16().chain(Some(0)).collect();
    with_key(DOCKLUME_KEY, |key| {
        // SAFETY: `text` lives through the call.
        unsafe {
            let bytes = std::slice::from_raw_parts(text.as_ptr().cast(), text.len() * 2);
            RegSetValueExW(key, TARGET_VALUE, None, REG_SZ, Some(bytes))
        }
    })
}

fn set_marker(on: bool) -> windows::core::Result<()> {
    let value = u32::from(on).to_le_bytes();
    // SAFETY: `value` lives through the call.
    with_key(DOCKLUME_KEY, |key| unsafe {
        RegSetValueExW(key, MARKER_VALUE, None, REG_DWORD, Some(&value))
    })
}

fn legacy_run_value_exists() -> bool {
    // SAFETY: Only asks whether the value exists; no buffers are passed.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            LEGACY_RUN_VALUE,
            RRF_RT_REG_SZ,
            None,
            None,
            None,
        )
        .is_ok()
    }
}

fn set_legacy_run_value(exe: &str) -> windows::core::Result<()> {
    with_key(RUN_KEY, |key| {
        let command: Vec<u16> = format!("\"{exe}\"").encode_utf16().chain(Some(0)).collect();
        // SAFETY: `command` lives through the call.
        unsafe {
            let bytes = std::slice::from_raw_parts(command.as_ptr().cast(), command.len() * 2);
            RegSetValueExW(key, LEGACY_RUN_VALUE, None, REG_SZ, Some(bytes))
        }
    })
}

fn delete_legacy_run_value() -> windows::core::Result<()> {
    // SAFETY: Deletes a value of the open key.
    with_key(
        RUN_KEY,
        |key| match unsafe { RegDeleteValueW(key, LEGACY_RUN_VALUE) } {
            // Removing a value that does not exist is not an error.
            WIN32_ERROR(2) => WIN32_ERROR(0),
            other => other,
        },
    )
}

/// Opens the user's key at `path`, creating it if needed: a new Windows
/// profile may have no `Run` key at all, which is not an error.
fn with_key(
    path: PCWSTR,
    action: impl FnOnce(HKEY) -> WIN32_ERROR,
) -> windows::core::Result<()> {
    let mut key = HKEY::default();
    // SAFETY: The key is closed before returning.
    unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            path,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .ok()?;
        let result = action(key);
        let _ = RegCloseKey(key);
        result.ok()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn task_xml_should_escape_the_path_and_keep_the_user() {
        let xml = task_xml(r"PC\ana", r"C:\Apps & Tools\docklume.exe");
        assert!(xml.contains(r"<Command>C:\Apps &amp; Tools\docklume.exe</Command>"));
        assert!(xml.contains(r"<UserId>PC\ana</UserId>"));
        assert!(xml.contains("<Priority>4</Priority>"));
        // A bare start: no window of its own, only the dock and the taskbar icons.
        assert!(!xml.contains("<Arguments>"));
    }

    const HERE: &str = r"C:\Program Files\Docklume\docklume.exe";

    #[test]
    fn first_run_should_turn_autostart_on_and_a_no_should_stick() {
        assert_eq!(upkeep(None, None, false, HERE, |_| true), Upkeep::Register);
        assert_eq!(upkeep(Some(false), None, false, HERE, |_| true), Upkeep::Leave);
        assert_eq!(upkeep(Some(false), Some(HERE), true, HERE, |_| true), Upkeep::Leave);
    }

    #[test]
    fn a_lost_or_stale_entry_should_be_made_again() {
        let old = r"D:\Old\docklume.exe";
        assert_eq!(upkeep(Some(true), Some(HERE), true, HERE, |_| true), Upkeep::Leave);
        assert_eq!(upkeep(Some(true), Some(HERE), false, HERE, |_| true), Upkeep::Register);
        assert_eq!(upkeep(Some(true), Some(old), true, HERE, |_| false), Upkeep::Register);
        // 1.1.4 did not note which program it registered.
        assert_eq!(upkeep(Some(true), None, true, HERE, |_| true), Upkeep::Register);
        // A second copy leaves a working entry alone.
        assert_eq!(upkeep(Some(true), Some(old), true, HERE, |_| true), Upkeep::Leave);
    }

    #[test]
    fn the_newest_portable_copy_should_own_the_entry() {
        let copy = |version: &str| format!(r"C:\Users\a\AppData\Local\Docklume\runtime-{version}\docklume.exe");
        assert_eq!(
            upkeep(Some(true), Some(&copy("1.1.4-AA")), true, &copy("1.1.6-BB"), |_| true),
            Upkeep::Register
        );
    }

    #[test]
    fn the_choice_should_round_trip_through_the_registry() {
        let before = saved_choice();
        set_marker(false).unwrap();
        assert_eq!((saved_choice(), marker()), (Some(false), false));
        set_marker(true).unwrap();
        assert_eq!((saved_choice(), marker()), (Some(true), true));
        set_target(HERE).unwrap();
        assert_eq!(saved_target().as_deref(), Some(HERE));
        if let Some(before) = before {
            set_marker(before).unwrap();
        }
    }
}
