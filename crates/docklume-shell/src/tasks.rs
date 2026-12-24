//! What the dock's app menu needs besides opening and closing windows: the
//! "End task" of the Windows taskbar, which ends an app that no longer
//! answers, and the app's recent documents from its jump list.

use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM},
        Storage::EnhancedStorage::PKEY_AppUserModel_ID,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, StructuredStorage::PropVariantToStringAlloc},
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
            },
        },
        UI::{
            Shell::{
                ADLT_RECENT, ApplicationDocumentLists, Common::IObjectArray,
                IApplicationDocumentLists, IShellItem, PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
                SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY,
            },
            WindowsAndMessaging::{EnumChildWindows, GetClassNameW, GetWindowThreadProcessId},
        },
    },
    core::{BOOL, HSTRING, PWSTR},
};

/// Processes that End task must never touch: the shell itself and Windows'
/// own hosts, which other apps' windows also live in.
const PROTECTED: &[&str] = &[
    "explorer.exe",
    "dwm.exe",
    "csrss.exe",
    "winlogon.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "applicationframehost.exe",
    "textinputhost.exe",
    "sihost.exe",
    "svchost.exe",
    "lsass.exe",
    "services.exe",
    "wininit.exe",
    "smss.exe",
];

fn image_name(pid: u32) -> Option<String> {
    // SAFETY: The handle is closed below; the buffer outlives the call.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut size).is_ok();
        let _ = CloseHandle(process);
        ok.then(|| String::from_utf16_lossy(&buffer[..size as usize]))
    }
}

fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_ascii_lowercase()
}

fn window_pid(hwnd: isize) -> u32 {
    let mut pid = 0;
    // SAFETY: Reads the owner of a window handle; a stale handle gives 0.
    unsafe { GetWindowThreadProcessId(HWND(hwnd as *mut _), Some(&mut pid)) };
    pid
}

fn class_name(hwnd: HWND) -> String {
    let mut buffer = [0u16; 128];
    // SAFETY: The buffer outlives the call.
    let length = unsafe { GetClassNameW(hwnd, &mut buffer) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

unsafe extern "system" fn core_window(child: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the `u32` passed by `app_pid`.
    let found = unsafe { &mut *(data.0 as *mut u32) };
    if class_name(child) == "Windows.UI.Core.CoreWindow" {
        let mut pid = 0;
        // SAFETY: Reads the owner of a live child window.
        unsafe { GetWindowThreadProcessId(child, Some(&mut pid)) };
        *found = pid;
        return BOOL(0);
    }
    BOOL(1)
}

/// The process behind a window. Store apps draw inside a frame window that
/// belongs to a Windows host, so their own process is the one of the frame's
/// content window.
fn app_pid(hwnd: isize) -> u32 {
    let window = HWND(hwnd as *mut _);
    if class_name(window) == "ApplicationFrameWindow" {
        let mut found = 0u32;
        // SAFETY: The callback writes only into `found`, which outlives the call.
        unsafe {
            let _ = EnumChildWindows(Some(window), Some(core_window), LPARAM(&mut found as *mut u32 as isize));
        }
        return found;
    }
    window_pid(hwnd)
}

/// Every process and its parent.
fn process_table() -> Vec<(u32, u32)> {
    let mut table = Vec::new();
    // SAFETY: The snapshot handle is closed below.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return table;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                table.push((entry.th32ProcessID, entry.th32ParentProcessID));
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    table
}

/// Whether End task may end the app that owns these windows: not the shell,
/// not Windows' own hosts, not Docklume.
#[must_use]
pub fn can_end(windows: &[isize]) -> bool {
    windows.iter().any(|&hwnd| {
        let pid = app_pid(hwnd);
        pid != 0
            && pid != std::process::id()
            && image_name(pid).is_some_and(|path| !PROTECTED.contains(&file_name(&path).as_str()))
    })
}

/// Ends the processes that own `windows`, and the processes they started, at
/// once and without asking them, like "End task" on the Windows taskbar.
/// Returns how many processes ended.
pub fn end_task(windows: &[isize]) -> usize {
    let own = std::process::id();
    let mut roots: Vec<u32> = windows.iter().map(|&hwnd| app_pid(hwnd)).filter(|&pid| pid != 0 && pid != own).collect();
    roots.sort_unstable();
    roots.dedup();
    roots.retain(|&pid| image_name(pid).is_some_and(|path| !PROTECTED.contains(&file_name(&path).as_str())));
    if roots.is_empty() {
        return 0;
    }
    // The tree under each root, children first, so nothing restarts its parent.
    let table = process_table();
    let mut doomed: Vec<u32> = Vec::new();
    let mut stack = roots.clone();
    while let Some(pid) = stack.pop() {
        if doomed.contains(&pid) || pid == own {
            continue;
        }
        doomed.push(pid);
        stack.extend(table.iter().filter(|&&(child, parent)| parent == pid && child != pid).map(|&(child, _)| child));
    }
    let mut ended = 0;
    for &pid in doomed.iter().rev() {
        if image_name(pid).is_some_and(|path| PROTECTED.contains(&file_name(&path).as_str())) {
            continue;
        }
        // SAFETY: The handle is closed right after use.
        unsafe {
            if let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                if TerminateProcess(process, 1).is_ok() {
                    ended += 1;
                }
                let _ = CloseHandle(process);
            }
        }
    }
    ended
}

/// The app's identity Windows groups its windows and jump list under.
#[must_use]
pub fn app_id_of_window(hwnd: isize) -> Option<String> {
    // SAFETY: Read-only property query; the string is freed below.
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(HWND(hwnd as *mut _)).ok()?;
        let value = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let text = PropVariantToStringAlloc(&value).ok()?;
        let id = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        id.filter(|id| !id.is_empty())
    }
}

/// A document in an app's jump list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recent {
    pub name: String,
    /// What to open: a file path or a shell parsing name.
    pub target: String,
}

/// The app's recent documents, newest first, as its jump list shows them.
/// Needs COM on this thread. Empty when the app keeps no list or Windows
/// does not share it.
#[must_use]
pub fn recent_documents(app_id: &str, limit: u32) -> Vec<Recent> {
    let mut list = Vec::new();
    // SAFETY: COM calls on this thread; strings are freed after use.
    unsafe {
        let Ok(lists) = CoCreateInstance::<_, IApplicationDocumentLists>(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER) else {
            return list;
        };
        if lists.SetAppID(&HSTRING::from(app_id)).is_err() {
            return list;
        }
        let Ok(items) = lists.GetList::<IObjectArray>(ADLT_RECENT, limit) else {
            return list;
        };
        for index in 0..items.GetCount().unwrap_or(0) {
            let Ok(item) = items.GetAt::<IShellItem>(index) else {
                continue;
            };
            let take = |name: windows::core::Result<PWSTR>| {
                name.ok().and_then(|text| {
                    let owned = text.to_string().ok();
                    CoTaskMemFree(Some(text.0.cast()));
                    owned
                })
            };
            let name = take(item.GetDisplayName(SIGDN_NORMALDISPLAY));
            let target = take(item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING));
            if let (Some(name), Some(target)) = (name, target)
                && !name.is_empty()
            {
                list.push(Recent { name, target });
            }
        }
    }
    list
}
