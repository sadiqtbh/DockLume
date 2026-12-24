//! Docklume-owned island process. No injection, mod loader or third-party runtime.
use docklume_config::Config;
use std::{process::{Child,Command},sync::Mutex};
use windows::{core::w,Win32::System::Threading::{OpenEventW,SetEvent,EVENT_MODIFY_STATE},Win32::Foundation::CloseHandle};
static CHILD:Mutex<Option<Child>>=Mutex::new(None);
/// Whether the island should be running; the keeper below restarts it if it
/// stops on its own (a crash or a driver reset), at most a few times.
static WANTED:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
static KEEPER:std::sync::Once=std::sync::Once::new();
pub fn stop(){WANTED.store(false,std::sync::atomic::Ordering::Relaxed);if let Ok(mut child)=CHILD.lock(){if let Some(mut p)=child.take(){let _=p.kill();let _=p.wait();}}}
fn spawn_island()->std::io::Result<Child>{
    let exe=std::env::current_exe()?.with_file_name("docklume-island.exe");
    Command::new(exe).env("DOCKLUME_PARENT_PID",std::process::id().to_string()).spawn()
}
/// Restarts the island if it exits unexpectedly while it is wanted: up to 5
/// times in 10 minutes, so a build that keeps failing does not loop forever.
fn start_keeper(){
    KEEPER.call_once(||{std::thread::spawn(||{
        use std::time::{Duration,Instant};
        let mut restarts:Vec<Instant>=Vec::new();
        loop{
            std::thread::sleep(Duration::from_secs(2));
            if !WANTED.load(std::sync::atomic::Ordering::Relaxed){continue;}
            let Ok(mut slot)=CHILD.lock() else {continue};
            // Turned off while this waited for the lock.
            if !WANTED.load(std::sync::atomic::Ordering::Relaxed){continue;}
            // `None`: it could not even be started, as can happen at sign-in.
            let exited=slot.as_mut().is_none_or(|p|matches!(p.try_wait(),Ok(Some(_))));
            if !exited{continue;}
            restarts.retain(|at|at.elapsed()<Duration::from_secs(600));
            if restarts.len()>=5{continue;}
            restarts.push(Instant::now());
            match spawn_island(){Ok(p)=>*slot=Some(p),Err(e)=>eprintln!("Docklume native island restart: {e}")}
        }
    });});
}
pub fn configure(c:&Config){
    if !c.island_enabled || crate::side_mode(){stop();return;}
    // The island stays on screen unless the user asked it to hide when idle.
    // With the dock off it is the only thing to see, so it stays then too.
    let stays=!c.island_auto_hide||!c.dock_enabled;
    let result=(||->std::io::Result<()> {
        let folder=docklume_config::default_path().parent().unwrap().to_owned();
        std::fs::create_dir_all(&folder)?;
        let mut values=vec![
            ("Appearance.Position",c.island_position.clone()),("Appearance.SizeScale",format!("{:.2}",c.island_scale as f32/100.0)),
            ("Appearance.OffsetY","12".into()),("Modules.Language","en".into()),
            ("Behavior.AutoHideIdleSeconds",if stays{"0"}else{"2"}.into()),
            ("Themes.ThemePreset","obsidian".into()),
        ];
        for (key,on) in [("Docklume.ReducedMotion",c.reduced_motion),("Modules.Media",c.status_media),("Modules.Volume",c.status_volume),("Modules.Battery",c.status_battery),("Modules.Clipboard",c.status_clipboard),("Behavior.ExpandOnHover",c.island_expand_hover),("Modules.Weather",c.status_weather&&c.weather_latitude.is_some()&&c.weather_longitude.is_some()),("Animations.ExpandedMediaTransitions",!c.reduced_motion),("Animations.PillCoverSpin",false),("Docklume.PillWeather",c.island_pill_weather),("Docklume.PillWifi",c.island_wifi),("Docklume.PillBattery",c.island_pill_battery),("Docklume.PillNetSpeed",c.island_net_speed),("Modules.HardwareMonitorModule",c.island_hardware),("Modules.GameOverlay",c.island_performance),("Modules.GameOverlayShowFps",c.island_performance_fps),("Modules.ShowMetricText",true),("Docklume.Notifications",c.island_notifications),("Modules.NotificationRespectDnD",c.notification_focus),("Docklume.NotificationFlash",c.island_notification_flash),("Modules.MediaPillClock",true)] {values.push((key,(on as u8).to_string()));}
        values.push(("Docklume.NotificationStyle", c.notification_style.clone()));
        // The timer shows only once it is started from the island's menu.
        for key in ["Modules.Brightness","Modules.TimerModule"]{values.push((key,"1".into()));}
        for key in ["Modules.CapsLock","Modules.BluetoothIndicator","Modules.Progress","Modules.Lyrics","Modules.MediaTabLyrics","Modules.QuickLookup","Modules.FileTrayModule","Modules.SongRecognition"]{values.push((key,"0".into()));}
        if let (Some(lat),Some(lon))=(c.weather_latitude,c.weather_longitude){values.push(("Modules.WeatherCity",format!("{:.3},{:.3}",lat as f64/1000.0,lon as f64/1000.0)));}
        let content=format!("[Settings]\r\n{}\r\n",values.iter().map(|(k,v)|format!("{k}={v}")).collect::<Vec<_>>().join("\r\n"));
        let temp=folder.join("island.ini.tmp");std::fs::write(&temp,content)?;
        // The island may be reading it at this moment.
        docklume_config::retry_busy(||std::fs::rename(&temp,folder.join("island.ini")))?;
        let mut slot=CHILD.lock().map_err(|_|std::io::Error::other("Island process lock failed"))?;
        if slot.as_mut().is_some_and(|p|matches!(p.try_wait(),Ok(None))){WANTED.store(true,std::sync::atomic::Ordering::Relaxed);unsafe{if let Ok(e)=OpenEventW(EVENT_MODIFY_STATE,false,w!("Local\\Docklume.Island.Reload")){let _=SetEvent(e);let _=CloseHandle(e);}}return Ok(());}
        // Wanted from here on, so that the keeper tries again if this fails.
        WANTED.store(true,std::sync::atomic::Ordering::Relaxed);start_keeper();*slot=Some(spawn_island()?);Ok(())
    })();
    if let Err(e)=result{eprintln!("Docklume native island: {e}");}
}
