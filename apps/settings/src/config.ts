import { invoke } from "@tauri-apps/api/core";

export type Language = "auto" | "es" | "en";
export type SettingsTheme = "system" | "light" | "dark";

/** Mirrors `docklume_config::DockStyle`. Colors are `#RRGGBB` or `#RRGGBBAA`. */
export interface DockStyle {
  tintColor: string | null;
  blur: boolean;
  border: "glass" | "solid" | "none";
  borderColor: string;
  borderWidth: number;
  sheen: boolean;
  indicator: "dot" | "bar" | "line";
  indicatorColor: string | null;
  /** Open-app indicator opacity in percent, 10–100; missing means 100. */
  indicatorOpacity?: number;
  iconGap: number;
}

/** An app listed in the App Icons section. */
export interface DockApp {
  id: string;
  name: string;
  /** PNG data URL, or empty when the icon could not be read. */
  icon: string;
  custom: boolean;
}

/** Mirrors `docklume_config::SecondDock`: the optional Side Dock. */
export interface SecondDock {
  enabled: boolean;
  side: "left" | "right" | "top" | "bottom";
  /** Owned by the docks and the move commands; `set_config` keeps the saved copy. */
  pinned: string[];
  /** On: looks like the main dock. Off: the look below. */
  followMain: boolean;
  /** The gallery theme last applied to the Side Dock; empty when custom. */
  theme: string;
  appearance: Config["appearance"];
  style: DockStyle;
  iconSize: number;
  dockPadding: number;
  /** Size of its own while it follows the main dock's theme. */
  ownSize: boolean;
  /** Null follows the main dock. */
  edgeGap: number | null;
  magnification: boolean | null;
  magnifiedSize: number | null;
  autoHide: boolean;
  showIndicators: boolean | null;
  animationSpeed: number | null;
  bounceOnOpen: boolean | null;
}

/** Mirrors `docklume_config::SystemTray`: the tray section at the end of the dock. */
export interface SystemTray {
  overflow: boolean;
  network: boolean;
  volume: boolean;
  quickSettings: boolean;
  notifications: boolean;
  /** Live battery level; shown only on a PC with a battery. */
  battery: boolean;
}

/** Mirrors `docklume_config::DeskClock`: the clock on the desktop. */
export interface DeskClock {
  enabled: boolean;
  style: "digital" | "tiles" | "analog" | "rings";
  /** Size in percent, 50–250. */
  scale: number;
  hour24: boolean;
  seconds: boolean;
  light: boolean;
  /** `#RRGGBB`. */
  accent: string;
  /** Percent, 20–100. */
  opacity: number;
  locked: boolean;
  /** Where it was dragged to; null is the top right of the main screen. */
  x: number | null;
  y: number | null;
}

/** Mirrors `docklume_config::WindowsTaskbar`: options used with the dock off. */
export interface WindowsTaskbar {
  icons: boolean;
  animation: boolean;
  /** Size under the pointer in percent, 120–220. */
  zoom: number;
  enabled: boolean;
  /** Height of the Windows 11 taskbar; "windows" leaves it as it is. */
  height: "windows" | "small" | "normal" | "large";
}

/** Apps pinned to each dock. */
export interface DockPins {
  main: DockApp[];
  side: DockApp[];
}

/** Mirrors `docklume_config::Config`. */
export interface Config {
  appearance: { palette: "system" | "light" | "dark" | "midnight" | "obsidian" | "graphite" | "slate" | "nord" | "evergreen" | "espresso" | "plum" | "porcelain"; transparency: boolean; opacity: number; roundness: number; shadow: boolean };
  statusClipboard: boolean;
  islandPosition:string;
  islandScale:number;
  islandExpandHover:boolean;
  islandAutoHide:boolean;
  statusBattery: boolean;
  statusVolume: boolean;
  statusMedia: boolean;
  statusWeather: boolean;
  weatherLatitude: number | null;
  weatherLongitude: number | null;
  position: "bottom" | "top" | "left" | "right";
  notifications: boolean;
  notificationPreview: boolean;
  notificationSeconds: number;
  reducedMotion: boolean;
  version: number;
  pinned: string[];
  recent: string[];
  autoHide: boolean;
  iconSize: number;
  magnification: boolean;
  magnifiedSize: number;
  genie: boolean;
  showMinimized: boolean;
  menuBar: boolean;
  menuBarAutoHide: boolean;
  aiUsage: boolean;
  showIndicators: boolean;
  showRecents: boolean;
  bounceOnOpen: boolean;
  checkUpdates: boolean;
  language: Language;
  /** Look of the Settings window; missing means "system" (follow Windows). */
  settingsTheme?: SettingsTheme;
  edgeGap: number;
  dockPadding: number;
  clickThrough: boolean;
  fullBar: boolean;
  theme: string;
  style: DockStyle;
  /** Owned by the App Icons commands; `set_config` keeps the saved copy. */
  iconOverrides: Record<string, string>;
  deskClock: DeskClock;
  windowsTaskbar: WindowsTaskbar;
  /** The dock itself; on by default. Off leaves the Windows taskbar. */
  dockEnabled: boolean;
  /** The Dynamic Island as a whole; on by default. */
  islandEnabled: boolean;
  /** Live Wi-Fi signal beside the clock in the collapsed island; off by default. */
  islandWifi: boolean;
  /** Live battery level beside the clock in the collapsed island; off by default. */
  islandPillBattery: boolean;
  /** Live download and upload speed in the collapsed island; off by default. */
  islandNetSpeed: boolean;
  secondDock: SecondDock;
  /** The system tray section; every item on by default. */
  systemTray: SystemTray;
  brightnessIcon: "auto" | "on" | "off";
  /** The Start button at the beginning of the dock; on by default. */
  showStart: boolean;
  /** Live window previews while the pointer rests on an app; on by default. */
  /** Clicking an app with two or more windows shows them side by side. */
  clickShowsWindows: boolean;
  windowPreviews: boolean;
  /** Weather beside the clock in the collapsed island (with Weather on). */
  islandPillWeather: boolean;
  /** The Hardware Monitor page of the expanded island; off by default. */
  islandHardware: boolean;
  /** The wide Performance pill (FPS, CPU, RAM, GPU, disk); off by default. */
  islandPerformance: boolean;
  /** The FPS card of the Performance pill. */
  islandPerformanceFps: boolean;
  /** New notifications show as banners on the Dynamic Island; on by default. */
  islandNotifications: boolean;
  /** No banners while Focus or Do not disturb is on; on by default. */
  notificationFocus: boolean;
  /** Banners show the notification's text; on by default. */
  notificationContents: boolean;
  notificationStyle: "match" | "dark" | "light";
  /** A slow, soft glow pulses around the island while a notification shows; on by default. */
  islandNotificationFlash: boolean;
  /** The dock icon of an app with unread notifications pulses with a slow glow; on by default. */
  dockNotificationFlash: boolean;
  /** Windows' own pop-up banners are turned off while the island shows notifications; off by default. */
  hideWindowsBanners?: boolean;
  /** Dock animation speed in percent, 50–200; 100 is the macOS feel. */
  animationSpeed?: number;
}

export const ICON_SIZE = { min: 24, max: 128 } as const;
export const EDGE_GAP = { min: 0, max: 48 } as const;
export const DOCK_PADDING = { min: 2, max: 32 } as const;
export const ICON_GAP = { min: 0, max: 32 } as const;
export const BORDER_WIDTH = { min: 1, max: 4 } as const;
export const MAX_MAGNIFIED_SIZE = 160;

export const loadConfig = () => invoke<Config>("get_config");
/** Runs `read` now and then while this window is visible behind another one, so
 * a change made in the dock or the island shows here before the next click. */
export const whileInBackground = (read: () => void) => {
  const timer = window.setInterval(() => {
    if (!document.hidden && !document.hasFocus()) read();
  }, 1500);
  return () => window.clearInterval(timer);
};
export const defaultConfig = () => invoke<Config>("default_config");
let saves: Promise<unknown> = Promise.resolve();
export const saveConfig = (config: Config) => {
  const next = saves.catch(() => {}).then(() => invoke<Config>("set_config", { config }));
  saves = next;
  return next;
};
export const flushConfigSaves = () => saves;
export const resetClockPosition = () => invoke<void>("reset_clock_position");
export const listDockApps = () => invoke<DockApp[]>("list_dock_apps");
export const setAppIcon = (id: string, data: string) => invoke<DockApp>("set_app_icon", { id, data });
export const listDockPins = () => invoke<DockPins>("list_dock_pins");
export const moveApp = (id: string, side: boolean) => invoke<void>("move_app", { id, side });
export const resetAppIcon = (id: string) => invoke<DockApp>("reset_app_icon", { id });
export const taskbarSizeState = () => invoke<[boolean, number | null]>("taskbar_size_state");
export const getAutostart = () => invoke<boolean>("get_autostart");
export const setAutostart = (enabled: boolean) => invoke<void>("set_autostart", { enabled });
