//! The system tray section at the end of the main dock: a divider, then the
//! hidden icons "^", the network, the battery, the volume, the notifications
//! and Quick Settings. Windows
//! has no taskbar to show them while Docklume hides it, so the dock does.
//!
//! Each item is an ordinary dock icon whose id carries what it shows
//! (`docklume:tray:vol:2:u:40`). When the state changes the id changes, the
//! dock sees a different entry and draws the new picture; nothing else needs
//! to know. The pictures are Docklume's own line drawings (see `trayart`),
//! drawn in the dock's ink, so the section follows the theme and the dock's look.

use docklume_config::SystemTray;
use docklume_shell::status::Network;

use crate::strings::text;

/// Every tray id starts with this.
const PREFIX: &str = "docklume:tray:";

pub use crate::trayart::Art;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Overflow,
    Network,
    Battery,
    Volume,
    Notifications,
    Quick,
}

/// What the tray shows now. Read when Windows reports a change, and every few
/// seconds for the Wi-Fi strength and the battery level.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// `None` until the first read.
    pub network: Option<Network>,
    /// Output volume in percent and whether it is muted; `None` without a
    /// sound device.
    pub volume: Option<(u32, bool)>,
    /// Battery charge in percent and whether the charger is plugged in; `None`
    /// on a computer without a battery.
    pub battery: Option<(u8, bool)>,
    /// Notifications arrived since the list was last opened: the bell's dot.
    pub unread: bool,
}

/// The tray items to show, in order, as dock entry ids.
#[must_use]
pub fn ids(tray: &SystemTray, state: &State) -> Vec<String> {
    let mut ids = Vec::new();
    if tray.overflow {
        ids.push(format!("{PREFIX}overflow"));
    }
    if tray.network {
        ids.push(format!("{PREFIX}net:{}", network_code(state.network)));
    }
    if tray.battery
        && let Some((percent, charging)) = state.battery
    {
        let power = if charging { 'c' } else { 'd' };
        ids.push(format!("{PREFIX}batt:{percent}:{power}"));
    }
    if tray.volume {
        ids.push(match state.volume {
            Some((percent, muted)) => format!(
                "{PREFIX}vol:{}:{}:{percent}",
                volume_level(percent),
                if muted { 'm' } else { 'u' }
            ),
            None => format!("{PREFIX}vol:none"),
        });
    }
    if tray.notifications {
        ids.push(format!("{PREFIX}notif:{}", u8::from(state.unread)));
    }
    if tray.quick_settings {
        ids.push(format!("{PREFIX}quick"));
    }
    ids
}

/// Which tray item `id` is, if it is one.
#[must_use]
pub fn kind(id: &str) -> Option<Kind> {
    let rest = id.strip_prefix(PREFIX)?;
    let name = rest.split(':').next()?;
    match name {
        "overflow" => Some(Kind::Overflow),
        "net" => Some(Kind::Network),
        "batt" => Some(Kind::Battery),
        "vol" => Some(Kind::Volume),
        "notif" => Some(Kind::Notifications),
        "quick" => Some(Kind::Quick),
        _ => None,
    }
}

/// The glyph steps of the speaker: 0 silent, 1 low, 2 medium, 3 loud.
#[must_use]
pub fn volume_level(percent: u32) -> usize {
    match percent {
        0 => 0,
        1..=33 => 1,
        34..=66 => 2,
        _ => 3,
    }
}

fn network_code(network: Option<Network>) -> String {
    match network {
        None | Some(Network::Offline) => "off".into(),
        Some(Network::Ethernet) => "eth".into(),
        Some(Network::Wifi { bars }) => format!("wifi{}", bars.clamp(1, 4)),
    }
}

/// The picture and the label of the item `id`.
#[must_use]
pub fn describe(id: &str) -> Option<(Art, String)> {
    let t = text();
    let parts: Vec<&str> = id.strip_prefix(PREFIX)?.split(':').collect();
    Some(match *parts.first()? {
        "overflow" => (Art::Chevron, t.tray_hidden.to_owned()),
        "quick" => (Art::Quick, t.tray_quick.to_owned()),
        "notif" => (
            Art::Bell {
                dot: parts.get(1).copied() == Some("1"),
            },
            t.tray_notifications.to_owned(),
        ),
        "net" => {
            let code = parts.get(1).copied().unwrap_or("off");
            let (art, state) = match code {
                "eth" => (Art::Ethernet, t.tray_ethernet.to_owned()),
                "off" => (Art::Offline, t.tray_offline.to_owned()),
                wifi => {
                    let bars = wifi
                        .strip_prefix("wifi")
                        .and_then(|bars| bars.parse::<u8>().ok())
                        .unwrap_or(4)
                        .clamp(1, 4);
                    (Art::Wifi { bars }, t.tray_wifi.to_owned())
                }
            };
            (art, format!("{}: {state}", t.tray_network))
        }
        "batt" => {
            let percent = parts.get(1).and_then(|p| p.parse::<u8>().ok())?.min(100);
            let charging = parts.get(2).copied() == Some("c");
            let mut label = format!("{}: {percent}%", t.tray_battery);
            if charging {
                label = format!("{label}, {}", t.tray_charging);
            }
            (Art::Battery { percent, charging }, label)
        }
        "vol" => match (parts.get(1), parts.get(2), parts.get(3)) {
            (Some(level), Some(muted), Some(percent)) => {
                let level = level.parse::<u8>().unwrap_or(0).min(3);
                let muted = *muted == "m";
                let label = if muted {
                    format!("{}: {}", t.tray_volume, t.tray_muted)
                } else {
                    format!("{}: {percent}%", t.tray_volume)
                };
                (Art::Speaker { level, muted }, label)
            }
            _ => (
                Art::Speaker { level: 0, muted: true },
                format!("{}: {}", t.tray_volume, t.tray_no_output),
            ),
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        State {
            network: Some(Network::Wifi { bars: 3 }),
            volume: Some((40, false)),
            battery: None,
            unread: false,
        }
    }

    #[test]
    fn all_items_show_in_order_by_default() {
        let ids = ids(&SystemTray::default(), &state());
        assert_eq!(
            ids,
            [
                "docklume:tray:overflow",
                "docklume:tray:net:wifi3",
                "docklume:tray:vol:2:u:40",
                "docklume:tray:notif:0",
                "docklume:tray:quick",
            ]
        );
        let kinds: Vec<_> = ids.iter().map(|id| kind(id)).collect();
        assert_eq!(
            kinds,
            [
                Some(Kind::Overflow),
                Some(Kind::Network),
                Some(Kind::Volume),
                Some(Kind::Notifications),
                Some(Kind::Quick)
            ]
        );
    }

    #[test]
    fn each_item_can_be_left_out() {
        let none = SystemTray {
            overflow: false,
            network: false,
            volume: false,
            battery: false,
            quick_settings: false,
            notifications: false,
        };
        assert!(ids(&none, &state()).is_empty());
        let only_volume = SystemTray {
            volume: true,
            ..none
        };
        assert_eq!(ids(&only_volume, &state()), ["docklume:tray:vol:2:u:40"]);
        let no_network = SystemTray {
            network: false,
            ..SystemTray::default()
        };
        assert_eq!(ids(&no_network, &state()).len(), 4);
    }

    #[test]
    fn the_id_changes_when_what_it_shows_changes() {
        let mut a = state();
        let before = ids(&SystemTray::default(), &a);
        a.volume = Some((40, true));
        assert_ne!(before, ids(&SystemTray::default(), &a));
        a.volume = Some((40, false));
        a.network = Some(Network::Ethernet);
        assert_ne!(before, ids(&SystemTray::default(), &a));
        a.network = state().network;
        assert_eq!(before, ids(&SystemTray::default(), &a));
        a.unread = true;
        assert_ne!(before, ids(&SystemTray::default(), &a));
    }

    #[test]
    fn volume_level_steps_follow_the_speaker_glyph() {
        assert_eq!(volume_level(0), 0);
        assert_eq!(volume_level(1), 1);
        assert_eq!(volume_level(33), 1);
        assert_eq!(volume_level(34), 2);
        assert_eq!(volume_level(66), 2);
        assert_eq!(volume_level(67), 3);
        assert_eq!(volume_level(100), 3);
    }

    #[test]
    fn the_battery_shows_only_where_there_is_one() {
        let mut with = state();
        assert_eq!(ids(&SystemTray::default(), &with).len(), 5);
        with.battery = Some((80, false));
        let shown = ids(&SystemTray::default(), &with);
        assert_eq!(shown[2], "docklume:tray:batt:80:d");
        assert_eq!(kind(&shown[2]), Some(Kind::Battery));
        with.battery = Some((81, true));
        assert_ne!(shown, ids(&SystemTray::default(), &with));
        assert_eq!(
            describe("docklume:tray:batt:81:c").map(|d| d.0),
            Some(Art::Battery { percent: 81, charging: true })
        );
        let off = SystemTray {
            battery: false,
            ..SystemTray::default()
        };
        assert_eq!(ids(&off, &with).len(), 5);
    }

    #[test]
    fn items_describe_their_picture() {
        let Some((art, _)) = describe("docklume:tray:vol:3:m:90") else {
            panic!("a muted volume draws a speaker");
        };
        assert_eq!(art, Art::Speaker { level: 3, muted: true });
        let Some((art, _)) = describe("docklume:tray:vol:1:u:20") else {
            panic!("volume draws a speaker");
        };
        assert_eq!(art, Art::Speaker { level: 1, muted: false });
        let Some((art, _)) = describe("docklume:tray:net:wifi2") else {
            panic!("wi-fi draws a fan");
        };
        assert_eq!(art, Art::Wifi { bars: 2 });
        assert_eq!(describe("docklume:tray:net:eth").map(|d| d.0), Some(Art::Ethernet));
        assert_eq!(describe("docklume:tray:net:off").map(|d| d.0), Some(Art::Offline));
        assert_eq!(describe("docklume:tray:quick").map(|d| d.0), Some(Art::Quick));
        assert_eq!(describe("docklume:tray:notif:1").map(|d| d.0), Some(Art::Bell { dot: true }));
        assert_eq!(describe("docklume:tray:notif:0").map(|d| d.0), Some(Art::Bell { dot: false }));
        assert_eq!(kind("docklume:tray:notif:0"), Some(Kind::Notifications));
        assert!(describe("docklume:start").is_none());
        assert!(kind("docklume:start").is_none());
        assert!(kind("C:\\apps\\a.exe").is_none());
    }
}
