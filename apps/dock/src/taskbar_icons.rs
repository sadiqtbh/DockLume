//! Custom app icons on the Windows taskbar, with the Docklume dock off.
//!
//! The taskbar draws a pinned desktop app with the icon of its shortcut in
//! `User Pinned\TaskBar`, so this only edits that shortcut's icon and keeps
//! the original to put back. Nothing runs inside Explorer. Store apps pinned
//! to the taskbar have no shortcut there and keep their icon.

use std::{
    collections::BTreeMap,
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
};

use docklume_config::Config;
use docklume_shell::{custom_icons, pins::link_target, tracker::normalize_id};
use serde::{Deserialize, Serialize};
use windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, IPersistFile, STGM_READWRITE,
        },
        UI::Shell::{
            IShellLinkW, SHCNE_ASSOCCHANGED, SHCNE_UPDATEITEM, SHCNF_IDLIST, SHCNF_PATHW,
            SHChangeNotify, ShellLink,
        },
    },
    core::{HSTRING, Interface},
};

/// 16, 24, 32 and 48 at every Windows scale from 100 to 200 %, so the taskbar
/// finds its exact size and does not blur another one.
const SIDES: [u32; 14] = [16, 20, 24, 28, 30, 32, 36, 40, 42, 48, 60, 64, 96, 256];
/// Part of each file's name. Change it with `SIDES`: files are not rewritten,
/// and Explorer keeps showing the icon it knows by a name.
const FORMAT: u32 = 2;

/// Only one change to the shortcuts runs at a time.
static BUSY: Mutex<()> = Mutex::new(());
/// The newest request; an older one still waiting is dropped.
static LATEST: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Original {
    path: String,
    index: i32,
}

/// Original icons by shortcut file name.
type Backup = BTreeMap<String, Original>;

/// Where the shortcuts, the generated icons and the backup are.
pub struct Places {
    pub pins: PathBuf,
    pub store: PathBuf,
}

impl Places {
    pub fn system() -> Option<Self> {
        Some(Self {
            pins: PathBuf::from(env::var_os("APPDATA")?)
                .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"),
            // Not under AppData: the Store package's copy of AppData is
            // private to it, and Explorer must be able to read these files.
            store: PathBuf::from(env::var_os("USERPROFILE")?)
                .join(".docklume")
                .join("taskbar-icons"),
        })
    }

    fn backup_file(&self) -> PathBuf {
        self.store.join("backup.json")
    }

    fn read_backup(&self) -> Backup {
        fs::read(self.backup_file())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn write_backup(&self, backup: &Backup) -> std::io::Result<()> {
        if backup.is_empty() {
            return match fs::remove_file(self.backup_file()) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
        }
        fs::create_dir_all(&self.store)?;
        let temporary = self.store.join("backup.tmp");
        fs::write(&temporary, serde_json::to_vec_pretty(backup)?)?;
        fs::rename(temporary, self.backup_file())
    }

    fn owns(&self, icon: &str) -> bool {
        Path::new(&icon.to_lowercase())
            .starts_with(self.store.to_string_lossy().to_lowercase())
    }
}

/// Matches the settings: custom icons on the pinned shortcuts while the
/// option is on and the dock off, the original icons otherwise.
pub fn configure(config: &Config) {
    if crate::preview_mode() {
        return;
    }
    let wanted = !config.dock_enabled && config.windows_taskbar.icons;
    let overrides = if wanted {
        config.icon_overrides.clone()
    } else {
        BTreeMap::new()
    };
    run(overrides);
}

/// Puts every original icon back and waits until it is done.
pub fn restore_all() {
    if let Some(thread) = run(BTreeMap::new()) {
        let _ = thread.join();
    }
}

/// Applies `overrides` (app id to image file) on a thread of its own, since
/// shortcuts need COM and image resampling takes a moment.
fn run(overrides: BTreeMap<String, String>) -> Option<JoinHandle<()>> {
    let places = Places::system()?;
    // Before any early return: it also calls off a change still waiting.
    let request = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
    if overrides.is_empty() {
        // A change in progress may not have written its backup yet. This runs
        // on the window's thread, so it asks instead of waiting.
        let idle = BUSY.try_lock().is_ok();
        if idle && !places.store.exists() {
            return None;
        }
    }
    Some(thread::spawn(move || {
        let _busy = BUSY.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if LATEST.load(Ordering::SeqCst) != request {
            return;
        }
        // SAFETY: Initialized and released on this thread.
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        apply(&places, &overrides);
        if com.is_ok() {
            // SAFETY: Balances the call above.
            unsafe { CoUninitialize() };
        }
    }))
}

/// The app a pinned shortcut opens. File Explorer's has no target path.
fn app_id(link: &Path) -> Option<String> {
    if let Some(target) = link_target(link) {
        return Some(normalize_id(&target));
    }
    let explorer = link
        .file_stem()
        .is_some_and(|name| name.eq_ignore_ascii_case("File Explorer"));
    explorer.then(|| {
        normalize_id(&format!(
            "{}\\explorer.exe",
            env::var("WINDIR").unwrap_or_default()
        ))
    })
}

/// Writes `image` as a multi-size `.ico` in `folder`, once per source file.
fn icon_file(folder: &Path, image: &Path) -> Option<PathBuf> {
    let modified = fs::metadata(image).ok()?.modified().ok()?;
    let mut hasher = DefaultHasher::new();
    FORMAT.hash(&mut hasher);
    image.hash(&mut hasher);
    modified.hash(&mut hasher);
    let path = folder.join(format!("{:016x}.ico", hasher.finish()));
    if fs::metadata(&path).is_ok_and(|file| file.len() > 0) {
        return Some(path);
    }
    let images: Vec<docklume_imaging::Bgra> = SIDES
        .iter()
        .map(|&side| {
            custom_icons::load(image, side).map(|icon| docklume_imaging::Bgra {
                width: icon.width,
                height: icon.height,
                bgra: icon.bgra,
            })
        })
        .collect::<Result<_, _>>()
        .ok()?;
    fs::create_dir_all(folder).ok()?;
    // Under another name until it is whole: a half-written file would be
    // taken for a finished one from then on.
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, docklume_imaging::encode_ico(&images)).ok()?;
    fs::rename(&temporary, &path).ok()?;
    Some(path)
}

struct Link {
    shell: IShellLinkW,
    file: IPersistFile,
}

impl Link {
    fn open(path: &Path) -> windows::core::Result<Self> {
        // SAFETY: The interfaces are owned here; the path lives through `Load`.
        unsafe {
            let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let file: IPersistFile = shell.cast()?;
            file.Load(&HSTRING::from(path.as_os_str()), STGM_READWRITE)?;
            Ok(Self { shell, file })
        }
    }

    fn icon(&self) -> windows::core::Result<Original> {
        let mut buffer = [0u16; 1024];
        let mut index = 0;
        // SAFETY: The buffer and index live through the call.
        unsafe { self.shell.GetIconLocation(&mut buffer, &mut index)? };
        let length = buffer.iter().position(|&unit| unit == 0).unwrap_or(0);
        Ok(Original {
            path: String::from_utf16_lossy(&buffer[..length]),
            index,
        })
    }

    fn set_icon(&self, path: &Path, icon: &Original) -> windows::core::Result<()> {
        // SAFETY: The strings live through each call.
        unsafe {
            self.shell
                .SetIconLocation(&HSTRING::from(icon.path.as_str()), icon.index)?;
            let name = HSTRING::from(path.as_os_str());
            self.file.Save(&name, true)?;
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(name.as_ptr().cast()), None);
        }
        Ok(())
    }
}

/// One pass over the shortcuts. The backup is written before a shortcut is
/// changed, so the original survives a crash in between.
pub fn apply(places: &Places, overrides: &BTreeMap<String, String>) {
    let mut backup = places.read_backup();
    let entries = match fs::read_dir(&places.pins) {
        Ok(entries) => entries,
        Err(error) => {
            // Unreadable is not empty: the backup must outlive it.
            eprintln!("docklume: taskbar icons: {error}");
            return;
        }
    };
    let links: Vec<PathBuf> = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")))
        .collect();
    let mut changed = false;
    // The files the shortcuts use at the end; `None` if one could not be read.
    let mut used: Option<Vec<PathBuf>> = Some(Vec::new());
    for link_path in &links {
        let Some(name) = link_path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let wanted = app_id(link_path)
            .and_then(|id| {
                overrides
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(&id))
            })
            .and_then(|(_, image)| icon_file(&places.store, Path::new(image)));
        let result = (|| -> anyhow::Result<Original> {
            let link = Link::open(link_path)?;
            let current = link.icon()?;
            match &wanted {
                Some(icon) => {
                    let new = Original {
                        path: icon.to_string_lossy().into_owned(),
                        index: 0,
                    };
                    if current == new {
                        return Ok(new);
                    }
                    // An icon the user (or an update) set since then is the
                    // new original.
                    if !places.owns(&current.path) {
                        backup.insert(name.clone(), current);
                        places.write_backup(&backup)?;
                    }
                    link.set_icon(link_path, &new)?;
                    changed = true;
                    Ok(new)
                }
                None => {
                    let mut left = current;
                    if places.owns(&left.path) {
                        // With the original unknown (Windows renamed the
                        // shortcut), no icon of its own means the app's.
                        left = backup.get(&name).cloned().unwrap_or_default();
                        link.set_icon(link_path, &left)?;
                        changed = true;
                    }
                    if backup.remove(&name).is_some() {
                        places.write_backup(&backup)?;
                    }
                    Ok(left)
                }
            }
        })();
        match result {
            Ok(icon) => {
                if let Some(used) = &mut used {
                    used.push(PathBuf::from(icon.path.to_lowercase()));
                }
            }
            Err(error) => {
                eprintln!("docklume: taskbar icon for {name}: {error:#}");
                used = None;
            }
        }
    }
    if let Some(used) = used {
        remove_unused(&places.store, &used);
    }
    // Unpinned apps have nothing left to put back.
    let before = backup.len();
    backup.retain(|name, _| places.pins.join(name).exists());
    if backup.len() != before
        && let Err(error) = places.write_backup(&backup)
    {
        eprintln!("docklume: taskbar icons: {error}");
    }
    if changed {
        // SAFETY: A notification without item pointers.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }
}

/// Deletes the generated icons no shortcut uses any more. `used` is lowercase.
fn remove_unused(store: &Path, used: &[PathBuf]) {
    for path in fs::read_dir(store).into_iter().flatten().flatten().map(|entry| entry.path()) {
        let generated = path.extension().is_some_and(|e| e == "ico" || e == "tmp");
        if generated && !used.contains(&PathBuf::from(path.to_string_lossy().to_lowercase())) {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::IShellLinkW;

    #[test]
    fn icon_should_be_set_and_then_restored() {
        let root = env::temp_dir().join(format!("docklume-icons-{}", std::process::id()));
        let places = Places { pins: root.join("pins"), store: root.join("store") };
        fs::create_dir_all(&places.pins).unwrap();
        let target = env::current_exe().unwrap();
        let link_path = places.pins.join("App.lnk");
        let image = root.join("custom.png");
        let png = docklume_imaging::encode_png(&docklume_imaging::Bgra {
            width: 64,
            height: 64,
            bgra: [10, 20, 200, 255].repeat(64 * 64),
        })
        .unwrap();
        fs::write(&image, png).unwrap();
        // SAFETY: COM for this test thread.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap();
            let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            shell.SetPath(&HSTRING::from(target.as_os_str())).unwrap();
            shell.SetIconLocation(&HSTRING::from(target.as_os_str()), 3).unwrap();
            shell.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(link_path.as_os_str()), true).unwrap();
        }
        let id = app_id(&link_path).unwrap();
        let overrides = BTreeMap::from([(id.to_uppercase(), image.to_string_lossy().into_owned())]);
        let original = Original { path: target.to_string_lossy().into_owned(), index: 3 };

        apply(&places, &overrides);
        let applied = Link::open(&link_path).unwrap().icon().unwrap();
        assert!(places.owns(&applied.path), "{applied:?}");
        assert!(fs::metadata(&applied.path).unwrap().len() > 1000);
        // A second pass must not record our own icon as the original.
        apply(&places, &overrides);
        assert_eq!(places.read_backup().get("App.lnk"), Some(&original));

        // Another picture: the shortcut moves to a new file, the old one goes.
        let other = root.join("other.png");
        fs::copy(&image, &other).unwrap();
        let changed = BTreeMap::from([(id, other.to_string_lossy().into_owned())]);
        apply(&places, &changed);
        let second = Link::open(&link_path).unwrap().icon().unwrap();
        assert_ne!(second, applied);
        assert!(Path::new(&second.path).exists() && !Path::new(&applied.path).exists());

        apply(&places, &BTreeMap::new());
        assert_eq!(Link::open(&link_path).unwrap().icon().unwrap(), original);
        assert!(!places.backup_file().exists() && !Path::new(&second.path).exists());

        // An icon of ours with its backup lost goes back to the app's own.
        apply(&places, &changed);
        fs::remove_file(places.backup_file()).unwrap();
        apply(&places, &BTreeMap::new());
        assert_eq!(Link::open(&link_path).unwrap().icon().unwrap(), Original::default());
        // SAFETY: Balances the initialization above.
        unsafe { CoUninitialize() };
        let _ = fs::remove_dir_all(root);
    }
}
