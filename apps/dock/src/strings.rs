//! User-facing dock text in Spanish and English. The language follows the
//! Windows display language; Settings will be able to override it (phase 7).
//! `&` marks the menu access key.

use std::sync::atomic::{AtomicU8, Ordering};

use docklume_config::Language;
use docklume_shell::system::ui_language_is_spanish;

pub struct Strings {
    pub open: &'static str,
    pub new_window: &'static str,
    pub move_to_side_dock: &'static str,
    pub move_to_main_dock: &'static str,
    pub show_in_explorer: &'static str,
    pub turn_hiding_on: &'static str,
    pub turn_hiding_off: &'static str,
    pub quit_dock: &'static str,
    pub start: &'static str,
    pub remove: &'static str,
    pub close_window: &'static str,
    pub settings: &'static str,
    pub website: &'static str,
    pub send_feedback: &'static str,
    pub import_pins: &'static str,
    pub run_as_admin: &'static str,
    pub show_desktop: &'static str,
    pub tray_hidden: &'static str,
    pub tray_network: &'static str,
    pub tray_volume: &'static str,
    pub tray_battery: &'static str,
    pub tray_charging: &'static str,
    pub tray_ethernet: &'static str,
    pub tray_wifi: &'static str,
    pub tray_offline: &'static str,
    pub tray_muted: &'static str,
    pub tray_no_output: &'static str,
    pub tray_quick: &'static str,
    pub tray_notifications: &'static str,
    pub now: &'static str,
    pub new_notification: &'static str,
    pub pin_to_dock: &'static str,
    pub unpin_from_dock: &'static str,
    pub close_one_window: &'static str,
    pub close_all_windows: &'static str,
    pub end_task: &'static str,
    pub recent: &'static str,
}

const ES: Strings = Strings {
    open: "&Abrir",
    new_window: "&Nueva ventana",
    move_to_side_dock: "Mover al Dock &lateral",
    move_to_main_dock: "Mover al Dock &principal",
    show_in_explorer: "Mostrar en el &Explorador",
    turn_hiding_on: "Activar &ocultación automática",
    turn_hiding_off: "Desactivar &ocultación automática",
    quit_dock: "Salir de &Docklume",
    start: "Inicio",
    remove: "Quitar",
    close_window: "&Cerrar",
    settings: "&Ajustes de Docklume…",
    website: "Sitio &web de Docklume",
    send_feedback: "Enviar &comentarios / informar de un problema…",
    import_pins: "Añadir apps &fijadas en la barra de Windows",
    run_as_admin: "Ejecutar como a&dministrador",
    show_desktop: "Mostrar &escritorio",
    tray_hidden: "Iconos ocultos",
    tray_network: "Red",
    tray_volume: "Volumen",
    tray_battery: "Batería",
    tray_charging: "cargando",
    tray_ethernet: "Ethernet",
    tray_wifi: "Wi-Fi",
    tray_offline: "Sin conexión",
    tray_muted: "Silenciado",
    tray_no_output: "Sin salida de audio",
    tray_quick: "Configuración rápida",
    tray_notifications: "Notificaciones",
    now: "ahora",
    new_notification: "Notificación nueva",
    pin_to_dock: "&Anclar al Dock",
    unpin_from_dock: "&Desanclar del Dock",
    close_one_window: "&Cerrar ventana",
    close_all_windows: "&Cerrar todas las ventanas",
    end_task: "&Finalizar tarea",
    recent: "Recientes",
};

const EN: Strings = Strings {
    open: "&Open",
    new_window: "&New Window",
    move_to_side_dock: "Move to &Side Dock",
    move_to_main_dock: "Move to &Main Dock",
    show_in_explorer: "Show in &Explorer",
    turn_hiding_on: "Turn Hiding &On",
    turn_hiding_off: "Turn Hiding &Off",
    quit_dock: "Quit &Docklume",
    start: "Start",
    remove: "Remove",
    close_window: "&Close",
    settings: "Docklume &Settings…",
    website: "Docklume &Website",
    send_feedback: "Send &Feedback / Report a Problem…",
    import_pins: "Add Apps &Pinned to the Windows Taskbar",
    run_as_admin: "Run as a&dministrator",
    show_desktop: "Show &Desktop",
    tray_hidden: "Hidden icons",
    tray_network: "Network",
    tray_volume: "Volume",
    tray_battery: "Battery",
    tray_charging: "charging",
    tray_ethernet: "Ethernet",
    tray_wifi: "Wi-Fi",
    tray_offline: "Offline",
    tray_muted: "Muted",
    tray_no_output: "No audio output",
    tray_quick: "Quick Settings",
    tray_notifications: "Notifications",
    now: "now",
    new_notification: "New notification",
    pin_to_dock: "&Pin to Dock",
    unpin_from_dock: "Un&pin from Dock",
    close_one_window: "&Close window",
    close_all_windows: "&Close all windows",
    end_task: "&End task",
    recent: "Recent",
};

/// 0 = not chosen yet (follow Windows), 1 = Spanish, 2 = English.
static LANGUAGE: AtomicU8 = AtomicU8::new(0);

pub fn set_language(language: Language) {
    let spanish = match language {
        Language::Auto => ui_language_is_spanish(),
        Language::Es => true,
        Language::En => false,
    };
    LANGUAGE.store(if spanish { 1 } else { 2 }, Ordering::Relaxed);
}

pub fn text() -> &'static Strings {
    match LANGUAGE.load(Ordering::Relaxed) {
        0 => {
            set_language(Language::Auto);
            text()
        }
        1 => &ES,
        _ => &EN,
    }
}

/// Whether the dock's text is in Spanish now.
#[must_use]
pub fn spanish() -> bool {
    std::ptr::eq(text(), &ES)
}
