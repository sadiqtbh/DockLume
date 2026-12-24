import { invoke } from "@tauri-apps/api/core";
import { type ClipboardEvent, type ReactNode, useContext, useEffect, useState } from "react";
import type { Config } from "./config";
import { Card, Row, Segmented, Slider, SubRow, Toggle } from "./controls";
import { ClockStyles, MusicOptions, lookColours, useIslandLook } from "./island-look";
import { IslandSize } from "./island-size";
import { ContentStage, NoticeStage } from "./live-stage";
import { Dropdown, IslandScreen } from "./pickers";
import { SearchingContext } from "./quicksetup";

const TABS = [
  { id: "look", label: "Look" },
  { id: "content", label: "Content" },
  { id: "music", label: "Music and lyrics" },
  { id: "notices", label: "Notifications" },
] as const;
type Tab = (typeof TABS)[number]["id"];

/** The tab last looked at, kept while Settings is open. */
let lastTab: Tab = "look";

type Switches = { [K in keyof Config]-?: NonNullable<Config[K]> extends boolean ? K : never }[keyof Config];

interface IslandPageProps {
  config: Config;
  defaults: Config | null;
  update: (patch: Partial<Config>) => void;
}

export function IslandPage({ config, defaults, update }: IslandPageProps) {
  const searching = useContext(SearchingContext);
  const [tab, setTab] = useState<Tab>(lastTab);
  const { look, set } = useIslandLook();
  const on = config.islandEnabled;

  const option = (key: Switches, label: string, hint: string, fallback = false) => (
    <Row key={key} label={label} hint={hint}>
      <Toggle label={label} checked={config[key] ?? fallback} onChange={(value) => update({ [key]: value })} />
    </Row>
  );
  /** Options that only the island uses: resting while it is off. */
  const island = (children: ReactNode) => <div className="page-part" data-off={!on} inert={!on}>{children}</div>;

  const pages: Record<Tab, ReactNode> = {
    look: island(
      <>
        {look && <IslandSize value={config.islandScale} defaultValue={defaults?.islandScale} clock={look.clockStyle}
          colours={lookColours(look)} onChange={(islandScale) => update({ islandScale })} />}
        {look && <ClockStyles look={look} set={set} />}
        <Card title="Place and behavior">
          <Row label="Position" hint="Where the island sits on the screen.">
            <Dropdown<string> label="Island position" columns={3} value={config.islandPosition}
              options={[["top-left", "Top Left"], ["top-center", "Top Center"], ["top-right", "Top Right"], ["bottom-left", "Bottom Left"], ["bottom-center", "Bottom Center"], ["bottom-right", "Bottom Right"]].map(([value = "", label = ""]) => ({ value, label, art: <IslandScreen at={value} /> }))}
              onChange={(islandPosition) => update({ islandPosition })} />
          </Row>
          {option("islandExpandHover", "Expand on hover", "Rest the pointer on the island to open it; move away to close it. Off: click it instead.")}
          {option("islandAutoHide", "Hide when idle", "The island leaves after 2 seconds without activity. With the dock off it always stays.")}
        </Card>
      </>,
    ),
    content: island(
      <>
        {look && !searching && <ContentStage config={config} colours={lookColours(look)} clock={look.clockStyle} />}
        <Card title="Beside the clock">
          {option("islandWifi", "Wi-Fi signal", "Live signal bars. Shows a cable icon on a wired connection.")}
          {option("islandNetSpeed", "Live network speed", "Download and upload speed, updated every second.")}
          {option("islandPillBattery", "Battery beside the clock", "Battery icon and percent, with a bolt while charging. Only on a PC with a battery.")}
          <SubRow label="Weather beside the clock" hint="Temperature and sky, once Weather below has a place." open={config.statusWeather}>
            <Toggle label="Weather beside the clock" checked={config.islandPillWeather} onChange={(islandPillWeather) => update({ islandPillWeather })} />
          </SubRow>
        </Card>
        <Card title="What the island shows">
          {option("statusMedia", "Music and media", "Album art, title and play/pause for the app that is playing. The time stays visible beside it.")}
          {option("statusVolume", "Volume", "Shows the level for a moment when you change the volume.")}
          {option("statusBattery", "Battery alerts", "A notice when charging starts or stops, and when the battery is low.")}
          {option("statusClipboard", "Clipboard notices", "A small note under the island when you copy something. It never leaves this PC.")}
          {option("statusWeather", "Weather", "Current conditions for the place you enter below.")}
          {config.statusWeather && <WeatherPlace config={config} update={update} />}
        </Card>
        <Card title="Extra pages">
          {option("islandHardware", "Hardware monitor", "CPU, memory, GPU, network and disk use on a page of their own. Scroll on the open island to reach it.")}
          {option("islandPerformance", "Performance pill", "A wide pill with FPS, CPU, RAM, GPU and disk in place of the clock. Handy while gaming.")}
          <SubRow label="Show FPS" hint="Frames the screen showed in the last second, up to the display's refresh rate." open={config.islandPerformance}>
            <Toggle label="Show FPS" checked={config.islandPerformanceFps} onChange={(islandPerformanceFps) => update({ islandPerformanceFps })} />
          </SubRow>
        </Card>
      </>,
    ),
    music: island(look && <MusicOptions look={look} set={set} media={config.statusMedia} />),
    notices: (
      <>
        {look && !searching && <NoticeStage config={config} colours={lookColours(look)} clock={look.clockStyle} />}
        <Notices config={config} defaults={defaults} update={update} option={option} island={island} />
      </>
    ),
  };

  return (
    <>
      <Card>
        <Row label="Dynamic Island" hint={on ? "Turn off to stop the island and everything it shows." : "The island is off. Turn it on to use the options below."}>
          <Toggle label="Dynamic Island" checked={on} onChange={(islandEnabled) => update(
            // Something of Docklume has to stay on the screen.
            islandEnabled || config.dockEnabled || config.windowsTaskbar.icons || config.windowsTaskbar.animation || config.deskClock.enabled
              ? { islandEnabled } : { islandEnabled, dockEnabled: true })} />
        </Row>
      </Card>
      {searching ? TABS.map(({ id }) => <div key={id}>{pages[id]}</div>) : (
        <>
          <div className="segmented page-tabs" role="tablist" aria-label="Dynamic Island options">
            {TABS.map(({ id, label }) => (
              <button key={id} type="button" role="tab" id={`tab-${id}`} className="segment" aria-selected={tab === id}
                aria-controls="island-tab" onClick={() => { lastTab = id; setTab(id); }}>{label}</button>
            ))}
          </div>
          <div key={tab} id="island-tab" role="tabpanel" aria-labelledby={`tab-${tab}`} className="page-tab">{pages[tab]}</div>
        </>
      )}
    </>
  );
}

const inRange = (value: number, limit: number) => Number.isFinite(value) && Math.abs(value) <= limit;

/** Latitude and longitude, or both at once from a pasted "23.81, 90.41". */
function WeatherPlace({ config, update }: Pick<IslandPageProps, "config" | "update">) {
  const paste = (event: ClipboardEvent) => {
    const pair = /^\s*\(?(-?\d+(?:\.\d+)?)°?\s*[,;\s]\s*(-?\d+(?:\.\d+)?)°?\)?\s*$/.exec(event.clipboardData.getData("text"));
    const latitude = Number(pair?.[1]), longitude = Number(pair?.[2]);
    if (!inRange(latitude, 90) || !inRange(longitude, 180)) return;
    event.preventDefault();
    update({ weatherLatitude: Math.round(latitude * 1000), weatherLongitude: Math.round(longitude * 1000) });
  };
  const field = (key: "weatherLatitude" | "weatherLongitude", label: string, limit: number) => (
    <input aria-label={label} type="number" min={-limit} max={limit} step="0.001" placeholder={label === "Latitude" ? "23.810" : "90.412"}
      value={config[key] === null ? "" : config[key] / 1000} onPaste={paste}
      onChange={(event) => {
        const value = Number(event.target.value);
        if (event.target.value === "") update({ [key]: null });
        else if (inRange(value, limit)) update({ [key]: Math.round(value * 1000) });
      }} />
  );
  return (
    <>
      {(config.weatherLatitude === null || config.weatherLongitude === null) && (
        <p className="card-note card-note-ask" role="status">Weather needs a place. In Google Maps, right-click it, click the two numbers to copy them, and paste them here.</p>
      )}
      <Row label="Latitude" hint="From −90 to 90. Only these numbers are sent to the weather service; your location is never looked up.">{field("weatherLatitude", "Latitude", 90)}</Row>
      <Row label="Longitude" hint="From −180 to 180. Paste both numbers into either box.">{field("weatherLongitude", "Longitude", 180)}</Row>
    </>
  );
}

interface NoticesProps extends IslandPageProps {
  option: (key: Switches, label: string, hint: string, fallback?: boolean) => ReactNode;
  island: (children: ReactNode) => ReactNode;
}

/** Whether Windows shares its notifications now, looked at while the tab is open. */
function useNotificationState() {
  const [state, setState] = useState<{ allowed: boolean; quiet: boolean } | null>(null);
  useEffect(() => {
    const look = () => void invoke<{ allowed: boolean; quiet: boolean } | null>("notification_state").then(setState).catch(() => setState(null));
    look();
    const timer = setInterval(look, 2000);
    return () => clearInterval(timer);
  }, []);
  return state;
}

function Notices({ config, defaults, update, option, island }: NoticesProps) {
  const [access, setAccess] = useState("");
  const windows = useNotificationState();
  const checkAccess = () => invoke<string>("notification_access").then(setAccess).catch((error) => setAccess(String(error)));
  // What keeps banners off the island although they are turned on here.
  const held = !config.islandNotifications || !windows ? null
    : !windows.allowed ? "access"
    : windows.quiet && config.notificationFocus ? "quiet" : null;
  return (
    <>
      {island(
        <Card title="Banners on the island">
          {held === "quiet" && (
            <Row label="Do not disturb is on in Windows" hint="Notifications stay quiet, so none show on the island. Turn it off in Windows, or show them here anyway.">
              <button type="button" className="push push-primary" onClick={() => update({ notificationFocus: false })}>Show anyway</button>
            </Row>
          )}
          {held === "access" && (
            <Row label="Windows is not sharing notifications" hint={access || "Docklume needs Windows' permission to read them before any can show on the island."}>
              <button type="button" className="push push-primary" onClick={checkAccess}>Allow access</button>
            </Row>
          )}
          <Row label="Show on the Dynamic Island" hint="App icon, title and up to two lines of text, from every app. Click the banner to open the app.">
            <Toggle label="Show on the Dynamic Island" checked={config.islandNotifications} onChange={(islandNotifications) => update(islandNotifications ? { islandNotifications, hideWindowsBanners: true } : { islandNotifications })} />
          </Row>
          <SubRow label="Hide Windows pop-ups" hint="Each notification shows once, the Docklume way. They still collect in Windows' notification center, and Windows security and system alerts always appear. Windows pop-ups come back by themselves when you turn this off or close Docklume." open={config.islandNotifications && config.islandEnabled}>
            <Toggle label="Hide Windows pop-ups" checked={config.hideWindowsBanners ?? true} onChange={(hideWindowsBanners) => update({ hideWindowsBanners })} />
          </SubRow>
          {option("islandNotificationFlash", "Glow on the Dynamic Island", "A short, soft glow around the island when a notification arrives.", true)}
          <Row label="Display time" hint="How long each banner stays.">
            <Slider label="Display time" unit="s" value={config.notificationSeconds} defaultValue={defaults?.notificationSeconds} min={3} max={15} before="Short" after="Long" onChange={(notificationSeconds) => update({ notificationSeconds })} />
          </Row>
        </Card>,
      )}
      <Card title="Bell and privacy">
        <p className="card-note">Notifications stay in the list behind the dock's bell until you clear them.</p>
        {option("dockNotificationFlash", "Glow notification bell", "The bell in the dock glows softly for a moment. Never during Do not disturb or full-screen apps.", true)}
        <Row label="Notification style" hint="The look of the notification card under the island.">
          <Segmented label="Notification style" value={config.notificationStyle ?? "match"} options={[{ value: "match", label: "Match island" }, { value: "dark", label: "Dark" }, { value: "light", label: "Light" }]} onChange={(notificationStyle: Config["notificationStyle"]) => update({ notificationStyle })} />
        </Row>
        {option("notificationContents", "Show message contents", "Off, only the app and “New notification” are shown.")}
        {option("notificationFocus", "Pause during Do not disturb", "No banners on the island while Do not disturb or Focus is on in Windows. They still go to the list.")}
        <Row label="Windows access" hint={access || "Windows asks once whether Docklume may read your notifications."}>
          <button type="button" className="push" onClick={checkAccess}>Check access</button>
        </Row>
      </Card>
    </>
  );
}
