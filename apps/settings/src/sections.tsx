import { type ReactNode, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  BORDER_WIDTH,
  EDGE_GAP,
  MAX_MAGNIFIED_SIZE,
  DOCK_PADDING,
  ICON_GAP,
  ICON_SIZE,
  type Config,
  type DockApp,
  type DockPins,
  type DockStyle,
  type SecondDock,
  defaultConfig,
  listDockApps,
  listDockPins,
  moveApp,
  resetAppIcon,
  resetClockPosition,
  taskbarSizeState,
  setAppIcon,
} from "./config";
import { Card, Row, Segmented, Slider, SubRow, Toggle, useDefaults } from "./controls";
import { resetIslandLook } from "./island-look";
import { TaskbarStage } from "./live-stage";
import { THEMES, previewBackground } from "./themes";
import { DockScreen, Dropdown, ModeScreen, Swatch, Tiles } from "./pickers";
import type { SectionId } from "./icons";

type Update = (patch: Partial<Config>) => void;

/** Largest file the dock accepts (see `custom_icons::MAX_FILE_BYTES`). */
const MAX_ICON_BYTES = 16 * 1024 * 1024;

function readAsBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error);
    reader.onload = () => {
      const url = String(reader.result);
      resolve(url.slice(url.indexOf(",") + 1));
    };
    reader.readAsDataURL(file);
  });
}

/** The optional Side Dock: on/off, its edge, and which pinned apps it holds. */
export function SideDockSection({ config, update }: { config: Config; update: Update }) {
  const [pins, setPins] = useState<DockPins | null>(null);
  const [status, setStatus] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const side = config.secondDock;
  const reload = useCallback(() => {
    listDockPins()
      .then(setPins)
      .catch((error) => setStatus(`Could not list pinned apps: ${String(error)}`));
  }, []);
  useEffect(reload, [reload]);
  const move = async (app: DockApp, toSide: boolean) => {
    setBusy(app.id);
    try {
      await moveApp(app.id, toSide);
      setStatus(`${app.name} moved to the ${toSide ? "Side Dock" : "main dock"}.`);
      reload();
    } catch (error) {
      setStatus(`Could not move ${app.name}: ${String(error)}`);
    } finally {
      setBusy(null);
    }
  };
  const list = (apps: DockApp[] | undefined, toSide: boolean, empty: string) => (
    <>
      {apps?.length === 0 ? <p>{empty}</p> : null}
      <ul className="app-icons">
        {apps?.map((app) => (
          <li key={app.id} className="app-icon-row">
            {app.icon ? <img src={app.icon} alt="" width={32} height={32} /> : <span className="app-icon-blank" />}
            <span className="app-icon-name" title={app.id}>{app.name}</span>
            <button type="button" className="push" disabled={busy === app.id} onClick={() => void move(app, toSide)}>
              {toSide ? "Move to Side Dock" : "Move to main dock"}
            </button>
          </li>
        ))}
      </ul>
    </>
  );
  return (
    <Card title="Side Dock">
      <Row label="Side Dock" hint="Extra room for more apps along a screen edge, beside the dock or the Windows taskbar. Shows only on the desktop.">
        <Toggle label="Side Dock" checked={side.enabled} onChange={(enabled) => update({ secondDock: { ...side, enabled } })} />
      </Row>
      {side.enabled ? (
        <>
          <Row label="Side Dock edge" hint={config.dockEnabled ? "Any screen edge. If the main dock is already there, the Side Dock uses the opposite edge." : "Any screen edge, above the Windows taskbar when it is at the bottom."}>
            <Tiles<Config["secondDock"]["side"]>
              label="Side Dock edge"
              value={side.side}
              options={(["bottom", "top", "left", "right"] as const).map((edge) => ({ value: edge, label: edge.charAt(0).toUpperCase() + edge.slice(1), art: <DockScreen edge={edge} /> }))}
              onChange={(edge) => update({ secondDock: { ...side, side: edge } })}
            />
          </Row>
          <SideDockSize config={config} update={update} />
          <SideDockBehavior config={config} update={update} />
          <SideDockLook config={config} update={update} />
          <h3 className="card-subtitle">On the Side Dock</h3>
          {list(pins?.side, false, config.dockEnabled ? "No apps yet. Move pinned apps here from the list below." : "Showing your dock apps. Move apps here to choose your own.")}
          <h3 className="card-subtitle">In the main dock</h3>
          {list(pins?.main, true, "No other pinned apps.")}
          <p role="status">{status}</p>
        </>
      ) : null}
    </Card>
  );
}

/** Size and spacing of the Side Dock, its own or the main dock's. */
function SideDockSize({ config, update }: { config: Config; update: Update }) {
  const defaults = useDefaults();
  const side = config.secondDock;
  const set = (patch: Partial<SecondDock>) => update({ secondDock: { ...side, ...patch } });
  const own = !side.followMain || side.ownSize;
  const iconSize = own ? side.iconSize : config.iconSize;
  const dockPadding = own ? side.dockPadding : config.dockPadding;
  const iconGap = own ? side.style.iconGap : config.style.iconGap;
  const edgeGap = side.edgeGap ?? config.edgeGap;
  const magnification = side.magnification ?? config.magnification;
  const magnifiedSize = Math.max(iconSize, side.magnifiedSize ?? Math.round((iconSize * config.magnifiedSize) / Math.max(1, config.iconSize)));
  const vertical = side.side === "left" || side.side === "right";
  // The first change of a size keeps the other sizes as they are shown now.
  const ownNow = { ownSize: true, iconSize, dockPadding, style: { ...side.style, iconGap } };
  return (
    <>
      <h3 className="card-subtitle">Side Dock size</h3>
      {side.followMain ? (
        <Row label="Own size" hint="Off uses the main dock's icon size, padding and spacing. On lets you set them for the Side Dock alone.">
          <Toggle label="Own size" checked={side.ownSize} onChange={(on) => set(on ? ownNow : { ownSize: false })} />
        </Row>
      ) : null}
      {own ? (
        <>
          <Row label="Side Dock icon size">
            <Slider label="Side Dock icon size" unit="px" value={iconSize} defaultValue={defaults?.secondDock.iconSize} min={ICON_SIZE.min} max={ICON_SIZE.max} before="Small" after="Large"
              onChange={(size) => set({ ...ownNow, iconSize: size })} />
          </Row>
          <Row label={vertical ? "Side Dock width" : "Side Dock height"} hint="Space on both sides of the icons.">
            <Slider label="Side Dock padding" unit="px" value={dockPadding} defaultValue={defaults?.secondDock.dockPadding} min={DOCK_PADDING.min} max={DOCK_PADDING.max} before="Slim" after={vertical ? "Wide" : "Tall"}
              onChange={(padding) => set({ ...ownNow, dockPadding: padding })} />
          </Row>
          <Row label="Side Dock icon spacing">
            <Slider label="Side Dock icon spacing" unit="px" value={iconGap} defaultValue={defaults?.secondDock.style.iconGap} min={ICON_GAP.min} max={ICON_GAP.max} before="Tight" after="Roomy"
              onChange={(gap) => set({ ...ownNow, style: { ...side.style, iconGap: gap } })} />
          </Row>
        </>
      ) : null}
      <Row label="Side Dock gap from screen edge" hint="0 places it flush against the edge of the screen.">
        <Slider label="Side Dock gap from screen edge" unit="px" value={edgeGap} defaultValue={defaults?.edgeGap} min={EDGE_GAP.min} max={EDGE_GAP.max} before="Flush" after="Floating"
          onChange={(gap) => set({ edgeGap: gap })} />
      </Row>
      <Row label="Side Dock magnification" hint="Icons grow under the pointer.">
        <Toggle label="Side Dock magnification" checked={magnification} onChange={(on) => set({ magnification: on })} />
      </Row>
      <SubRow label="Side Dock magnified size" open={magnification}>
        <Slider label="Side Dock magnified size" unit="px" value={magnifiedSize} min={iconSize} max={Math.max(MAX_MAGNIFIED_SIZE, iconSize)} before="Small" after="Large"
          onChange={(size) => set({ magnifiedSize: size })} />
      </SubRow>
    </>
  );
}

/** How the Side Dock behaves: hiding, running marks, bounce and speed. */
function SideDockBehavior({ config, update }: { config: Config; update: Update }) {
  const defaults = useDefaults();
  const side = config.secondDock;
  const set = (patch: Partial<SecondDock>) => update({ secondDock: { ...side, ...patch } });
  return (
    <>
      <h3 className="card-subtitle">Side Dock behavior</h3>
      <Row label="Auto-hide the Side Dock" hint="Slides it away to its edge. Move the pointer to the edge to bring it back.">
        <Toggle label="Auto-hide the Side Dock" checked={side.autoHide} onChange={(autoHide) => set({ autoHide })} />
      </Row>
      <Row label="Side Dock running indicators" hint="A small mark beside each app that is open.">
        <Toggle label="Side Dock running indicators" checked={side.showIndicators ?? config.showIndicators} onChange={(showIndicators) => set({ showIndicators })} />
      </Row>
      <Row label="Side Dock bounce on open" hint="An icon bounces while its app opens.">
        <Toggle label="Side Dock bounce on open" checked={side.bounceOnOpen ?? config.bounceOnOpen} onChange={(bounceOnOpen) => set({ bounceOnOpen })} />
      </Row>
      <Row label="Side Dock animation speed" hint="How fast it magnifies and hides. 100 feels like the Mac.">
        <Slider label="Side Dock animation speed" unit="%" value={side.animationSpeed ?? config.animationSpeed ?? 100} defaultValue={defaults?.animationSpeed ?? 100} min={50} max={200} before="Slower" after="Faster"
          disabled={config.reducedMotion} onChange={(animationSpeed) => set({ animationSpeed })} />
      </Row>
    </>
  );
}

/** The Side Dock's own look: the main dock's, a gallery theme, or a custom style. */
function SideDockLook({ config, update }: { config: Config; update: Update }) {
  const defaults = useDefaults();
  const side = config.secondDock;
  const set = (patch: Partial<SecondDock>) => update({ secondDock: { ...side, ...patch } });
  // Editing any value by hand turns the look into a custom one.
  const setStyle = (patch: Partial<DockStyle>) => set({ style: { ...side.style, ...patch }, theme: "" });
  const setAppearance = (patch: Partial<Config["appearance"]>) => set({ appearance: { ...side.appearance, ...patch }, theme: "" });
  const follow = (followMain: boolean) =>
    followMain
      ? set({ followMain })
      : // Starts from the main dock's current look, so nothing jumps.
        set({ followMain, theme: config.theme, appearance: { ...config.appearance }, style: { ...config.style }, iconSize: config.iconSize, dockPadding: config.dockPadding });
  const style = side.style;
  const current = THEMES.find((item) => item.id === side.theme);
  return (
    <>
      <h3 className="card-subtitle">Side Dock theme</h3>
      <Row label="Follow main dock theme" hint="Off gives the Side Dock its own theme or custom style.">
        <Toggle label="Follow main dock theme" checked={side.followMain} onChange={follow} />
      </Row>
      {side.followMain ? null : (
        <>
          <Row label="Side Dock theme" hint="A look from the Themes gallery. Changing a value below makes it Custom.">
            <span style={{ display: "inline-flex", alignItems: "center", gap: 10 }}>
              {current ? (
                <span
                  aria-hidden="true"
                  style={{
                    display: "inline-flex",
                    gap: 3,
                    padding: "5px 7px",
                    background: previewBackground(current.patch),
                    borderRadius: Math.round(((current.patch.appearance?.roundness ?? 36) / 100) * 16),
                    border: current.patch.style?.border === "solid" ? `${current.patch.style.borderWidth}px solid ${current.patch.style.borderColor}` : current.patch.style?.border === "none" ? "none" : "1px solid #ffffff40",
                  }}
                >
                  {[0, 1, 2, 3].map((i) => (
                    <span key={i} style={{ width: 10, height: 10, borderRadius: 3, background: ["#62a8ef", "#f5b35c", "#91c688", "#d48cbb"][i] }} />
                  ))}
                </span>
              ) : null}
              <Dropdown<string>
                label="Side Dock theme"
                value={current ? current.id : ""}
                options={[{ value: "", label: "Custom" }, ...THEMES.map((item) => ({ value: item.id, label: item.name }))]}
                onChange={(id) => {
                  const item = THEMES.find((theme) => theme.id === id);
                  if (!item) return set({ theme: "" });
                  set({
                    theme: item.id,
                    appearance: { ...side.appearance, ...item.patch.appearance },
                    style: { ...side.style, ...item.patch.style },
                    dockPadding: item.patch.dockPadding ?? side.dockPadding,
                  });
                }}
              />
            </span>
          </Row>
          <Row label="Side Dock palette">
            <Dropdown<Config["appearance"]["palette"]> label="Side Dock palette" columns={3} value={side.appearance.palette}
              options={PALETTE_CHOICES} onChange={(palette) => setAppearance({ palette })} />
          </Row>
          <Row label="Side Dock tint color" hint="Replaces the palette's background color.">
            <Toggle label="Side Dock tint color" checked={style.tintColor !== null} onChange={(on) => setStyle({ tintColor: on ? "#2C2C2E" : null })} />
          </Row>
          {style.tintColor !== null ? (
            <Row label="Tint color">
              <input type="color" aria-label="Side Dock tint" value={style.tintColor.slice(0, 7).toLowerCase()} onChange={(event) => setStyle({ tintColor: event.target.value.toUpperCase() })} />
            </Row>
          ) : null}
          <Row label="Side Dock opacity">
            <Slider label="Side Dock opacity" unit="%" value={side.appearance.opacity} defaultValue={defaults?.secondDock.appearance.opacity} min={0} max={100} before="Clear" after="Solid" onChange={(opacity) => setAppearance({ opacity })} />
          </Row>
          <Row label="Side Dock blur">
            <Toggle label="Side Dock blur" checked={style.blur} onChange={(blur) => setStyle({ blur })} />
          </Row>
          <Row label="Side Dock corners">
            <Slider label="Side Dock corners" value={side.appearance.roundness} defaultValue={defaults?.secondDock.appearance.roundness} min={0} max={50} before="Square" after="Round" onChange={(roundness) => setAppearance({ roundness })} />
          </Row>
          <Row label="Side Dock border">
            <Segmented<DockStyle["border"]> label="Side Dock border" value={style.border} options={[{ value: "glass", label: "Glass" }, { value: "solid", label: "Solid" }, { value: "none", label: "None" }]} onChange={(border) => setStyle({ border })} />
          </Row>
          {style.border === "solid" ? (
            <>
              <Row label="Border color">
                <input type="color" aria-label="Side Dock border color" value={style.borderColor.slice(0, 7).toLowerCase()} onChange={(event) => setStyle({ borderColor: withAlpha(event.target.value, hexAlpha(style.borderColor)) })} />
              </Row>
              <Row label="Border width">
                <Slider label="Side Dock border width" unit="px" value={style.borderWidth} defaultValue={defaults?.secondDock.style.borderWidth} min={BORDER_WIDTH.min} max={BORDER_WIDTH.max} before="Thin" after="Thick" onChange={(borderWidth) => setStyle({ borderWidth })} />
              </Row>
            </>
          ) : null}
          <Row label="Side Dock open-app indicator">
            <Segmented<DockStyle["indicator"]> label="Side Dock open-app indicator" value={style.indicator} options={[{ value: "dot", label: "Dot" }, { value: "bar", label: "Bar" }, { value: "line", label: "Line" }]} onChange={(indicator) => setStyle({ indicator })} />
          </Row>
          <Row label="Side Dock indicator color" hint="Off: black or white, whichever stands out on this dock.">
            <Toggle label="Side Dock indicator color" checked={style.indicatorColor !== null} onChange={(on) => setStyle({ indicatorColor: on ? "#FFFFFFD7" : null })} />
          </Row>
          {style.indicatorColor !== null ? (
            <Row label="Indicator color">
              <input type="color" aria-label="Side Dock indicator color" value={style.indicatorColor.slice(0, 7).toLowerCase()} onChange={(event) => setStyle({ indicatorColor: withAlpha(event.target.value, hexAlpha(style.indicatorColor ?? "#FFFFFF")) })} />
            </Row>
          ) : null}
          <Row label="Side Dock indicator opacity">
            <Slider label="Side Dock indicator opacity" unit="%" value={style.indicatorOpacity ?? 100} defaultValue={100} min={10} max={100} before="Faint" after="Solid" onChange={(indicatorOpacity) => setStyle({ indicatorOpacity })} />
          </Row>
        </>
      )}
    </>
  );
}

type ScreenMode = "both" | "dock" | "island" | "windows";

/** The settings that turn the dock off and leave the Windows taskbar. Without
 * the island, `enabled` keeps this choice. Settings open from the Start menu. */
function withoutDock(config: Config, islandEnabled: boolean): Partial<Config> {
  const taskbar = config.windowsTaskbar;
  return {
    dockEnabled: false,
    islandEnabled,
    windowsTaskbar: { ...taskbar, enabled: !islandEnabled },
  };
}

/** Which parts of Docklume are on screen. */
export function ShowOnScreenSection({ config, update }: { config: Config; update: (patch: Partial<Config>) => void }) {
  const mode: ScreenMode = config.dockEnabled
    ? config.islandEnabled ? "both" : "dock"
    : config.islandEnabled ? "island" : "windows";
  const hint = {
    both: "Use the dock, the Dynamic Island, or both.",
    dock: "Use the dock, the Dynamic Island, or both.",
    island: "Only the Dynamic Island. The Windows taskbar comes back. To close Docklume, right-click the island and choose Quit Docklume.",
    windows: "The Windows taskbar, with the options on the Windows taskbar page. To change this later, open Docklume from the Start menu.",
  }[mode];
  return (
    <Card title="Show on screen">
      <Row label="Use" hint={hint}>
        <Tiles<ScreenMode> label="Show on screen" value={mode}
          options={(([["both", "Dock + Island"], ["dock", "Dock only"], ["island", "Island only"], ["windows", "Windows taskbar"]] as const).map(([value, label]) => ({ value, label, art: <ModeScreen mode={value} /> })))}
          onChange={(next) => update(
            next === "both" || next === "dock"
              ? { dockEnabled: true, islandEnabled: next === "both" }
              : withoutDock(config, next === "island"))} />
      </Row>
    </Card>
  );
}

/** Docklume's icons and animation with the Windows taskbar. */
export function WindowsTaskbarSection({ config, update }: { config: Config; update: Update }) {
  const taskbar = config.windowsTaskbar;
  const set = (patch: Partial<Config["windowsTaskbar"]>) => update({ windowsTaskbar: { ...taskbar, ...patch } });
  const active = !config.dockEnabled;
  const on = (key: "icons" | "animation") => active && taskbar[key];
  // Turning an option on while the dock is on switches to the Windows taskbar
  // with just that option, so nothing the user cannot see comes on with it.
  const choose = (key: "icons" | "animation", value: boolean) => {
    if (active) set({ [key]: value });
    else if (value) {
      const only = { ...taskbar, icons: false, animation: false, [key]: true };
      const next = withoutDock({ ...config, windowsTaskbar: only }, config.islandEnabled);
      update(next);
    }
  };
  return (
    <>
      <Card title="Windows taskbar">
        <Row label="Use the Windows taskbar" hint="Turns the Docklume dock off and keeps Windows' own taskbar as it is. Turning on any option below does this too.">
          <Toggle label="Use the Windows taskbar" checked={active}
            onChange={(next) => update(next ? withoutDock(config, config.islandEnabled) : { dockEnabled: true })} />
        </Row>
      </Card>
      <TaskbarStage config={config} />
      <Card title="Icons">
        <Row label="Custom icons on the taskbar" hint="Apps pinned to the taskbar show the pictures you choose on the App Icons page. Turning this off puts the original icons back.">
          <Toggle label="Custom icons on the taskbar" checked={on("icons")} onChange={(value) => choose("icons", value)} />
        </Row>
        <p className="card-note">Your pictures stay on the taskbar while Docklume is running, Microsoft Store apps included. Main screen only.</p>
      </Card>
      <TaskbarHeight config={config} update={update} />
      <Card title="Animation">
        <Row label="Magnify on hover" hint="Icons grow under the pointer, as on the Docklume dock. Main screen only. Off while Reduce motion is on.">
          <Toggle label="Magnify on hover" checked={on("animation")} onChange={(value) => choose("animation", value)} />
        </Row>
        <Row label="Magnified size" hint="Size of the icon under the pointer, in percent.">
          <Slider label="Magnified size on the taskbar" unit="%" value={taskbar.zoom} defaultValue={170} min={105} max={220}
            before="Small" after="Large" disabled={!on("animation")} onChange={(zoom) => set({ zoom })} />
        </Row>
      </Card>
    </>
  );
}

/** Windows 11 taskbar height, through Windows' own TaskbarSi setting. */
function TaskbarHeight({ config, update }: { config: Config; update: Update }) {
  const [state, setState] = useState<[boolean, number | null] | null>(null);
  const height = config.windowsTaskbar.height ?? "windows";
  useEffect(() => {
    taskbarSizeState().then(setState).catch(() => setState([false, null]));
  }, [height]);
  const supported = state?.[0] ?? true;
  const now = state?.[1] ?? 1;
  const wanted = { windows: null, small: 0, normal: 1, large: 2 }[height];
  const pending = supported && wanted !== null && now !== wanted;
  const hint = !supported
    ? "Needs Windows 11 22H2 or later. This Windows keeps its own taskbar size."
    : pending
      ? "Saved. If the taskbar has not changed yet, Windows applies the new height when it refreshes: sign out and in, or restart Windows Explorer."
      : height === "windows"
        ? "Windows' own size. Choosing another height changes Windows' taskbar size setting; Windows default puts back what it was."
        : "Windows' taskbar size setting. Windows default puts back the size it had before.";
  return (
    <Card title="Taskbar height">
      <Row label="Taskbar height" hint={hint}>
        <Segmented<Config["windowsTaskbar"]["height"]>
          label="Taskbar height"
          value={height}
          options={[{ value: "windows", label: "Windows default" }, { value: "small", label: "Small" }, { value: "normal", label: "Normal" }, { value: "large", label: "Large" }]}
          onChange={(next) => update({ windowsTaskbar: { ...config.windowsTaskbar, height: next } })}
        />
      </Row>
    </Card>
  );
}

/** The clock widget on the desktop. */
export function DeskClockSection({ config, update }: { config: Config; update: Update }) {
  const clock = config.deskClock;
  const set = (patch: Partial<Config["deskClock"]>) => update({ deskClock: { ...clock, ...patch } });
  const option = (key: "hour24" | "seconds" | "light" | "locked", label: string, hint: string) => (
    <Row label={label} hint={hint}>
      <Toggle label={label} checked={clock[key]} onChange={(on) => set({ [key]: on })} />
    </Row>
  );
  return (
    <>
      <Card title="Desktop clock">
        <Row label="Show the clock" hint="A clock on the desktop, behind your windows. Drag it to move it; right-click it for options.">
          <Toggle label="Show the clock" checked={clock.enabled} onChange={(enabled) => set({ enabled })} />
        </Row>
      </Card>
      {clock.enabled ? (
        <Card title="Look">
          <Row label="Style">
            <Segmented<Config["deskClock"]["style"]> label="Clock style" value={clock.style}
              options={[{ value: "digital", label: "Digital" }, { value: "tiles", label: "Flip tiles" }, { value: "analog", label: "Analog" }, { value: "rings", label: "Rings" }]}
              onChange={(style) => set({ style })} />
          </Row>
          <Row label="Clock size">
            <Slider label="Clock size" unit="%" value={clock.scale} defaultValue={100} min={50} max={250} before="Small" after="Large" onChange={(scale) => set({ scale })} />
          </Row>
          <Row label="Opacity">
            <Slider label="Clock opacity" unit="%" value={clock.opacity} defaultValue={100} min={20} max={100} before="Faint" after="Solid" onChange={(opacity) => set({ opacity })} />
          </Row>
          {option("light", "Light text", "On for dark wallpapers, off for light ones.")}
          <Row label="Accent color" hint="Seconds, rings and the AM/PM mark.">
            <input type="color" aria-label="Clock accent color" value={clock.accent.slice(0, 7).toLowerCase()} onChange={(event) => set({ accent: event.target.value.toUpperCase() })} />
          </Row>
          {option("hour24", "24-hour time", "17:05 instead of 05:05 PM.")}
          {option("seconds", "Show seconds", "The clock then redraws every second.")}
          {option("locked", "Lock in place", "Clicks go through the clock to the desktop.")}
          <Row label="Position" hint="Back to the top right corner of the main screen.">
            <button type="button" className="push" onClick={() => { resetClockPosition().catch(() => {}); }}>Reset position</button>
          </Row>
        </Card>
      ) : null}
    </>
  );
}

/** The tray section at the end of the dock: hidden icons, network, volume, notifications and Quick Settings. */
export function SystemTraySection({ config, update }: { config: Config; update: (patch: Partial<Config>) => void }) {
  const tray = config.systemTray;
  const item = (key: keyof Config["systemTray"], label: string, hint: string) => (
    <Row label={label} hint={hint}>
      <Toggle label={label} checked={tray[key]} onChange={(on) => update({ systemTray: { ...tray, [key]: on } })} />
    </Row>
  );
  return (
    <Card title="System tray">
      {item("overflow", "Hidden icons", "A ^ button that opens the notification area's hidden icons.")}
      {item("network", "Network", "Shows the connection. Click to open the network panel.")}
      {item("volume", "Volume", "Shows mute and level. Click to open the sound panel, scroll to change the volume.")}
      {item("battery", "Battery", "Live charge level, with a bolt while charging. Only on a PC with a battery. Click to open Quick Settings.")}
      {item("notifications", "Notifications", "A bell next to the volume. Click to see your recent notifications grouped by app; a red dot marks new ones.")}
      {item("quickSettings", "Quick Settings", "Wi-Fi, Bluetooth, airplane mode, Focus, night light, brightness, volume and battery in one panel.")}
    </Card>
  );
}

/** Every app in the dock, with its icon and a way to change or reset it. */
export function AppIconsSection() {
  const [apps, setApps] = useState<DockApp[] | null>(null);
  const [status, setStatus] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const picker = useRef<HTMLInputElement>(null);
  const target = useRef<string | null>(null);

  const reload = useCallback(() => {
    listDockApps()
      .then(setApps)
      .catch((error) => {
        setApps([]);
        setStatus(`Could not list the dock's apps: ${String(error)}`);
      });
  }, []);
  useEffect(reload, [reload]);

  const replace = (app: DockApp) =>
    setApps((current) => current?.map((item) => (item.id === app.id ? app : item)) ?? current);

  const choose = (id: string) => {
    target.current = id;
    picker.current?.click();
  };

  const picked = async (file: File | undefined) => {
    const id = target.current;
    if (picker.current) picker.current.value = "";
    if (!file || !id) return;
    const name = file.name.toLowerCase();
    if (!name.endsWith(".png") && !name.endsWith(".icns")) {
      setStatus("Choose a PNG (.png) or ICNS (.icns) file.");
      return;
    }
    if (file.size > MAX_ICON_BYTES) {
      setStatus("That file is too large (the limit is 16 MB).");
      return;
    }
    setBusy(id);
    try {
      const app = await setAppIcon(id, await readAsBase64(file));
      replace(app);
      setStatus(`New icon set for ${app.name}.`);
    } catch (error) {
      setStatus(`Could not use that file: ${String(error)}`);
    } finally {
      setBusy(null);
    }
  };

  const reset = async (id: string) => {
    setBusy(id);
    try {
      const app = await resetAppIcon(id);
      replace(app);
      setStatus(`${app.name} uses its own icon again.`);
    } catch (error) {
      setStatus(`Could not reset the icon: ${String(error)}`);
    } finally {
      setBusy(null);
    }
  };

  return (
    <>
      <Card title="App icons">
        <p>
          Give any app in the dock a custom icon from a PNG or ICNS (.icns) file. Docklume keeps a copy,
          picks the sharpest size in the file for your icon size and display scaling, and the dock updates
          right away.
        </p>
        <input
          ref={picker}
          type="file"
          accept=".png,.icns,image/png"
          hidden
          onChange={(event) => void picked(event.target.files?.[0])}
        />
        {apps === null ? <p role="status">Loading apps…</p> : null}
        {apps?.length === 0 ? <p>No apps found in the dock.</p> : null}
        <ul className="app-icons">
          {apps?.map((app) => (
            <li key={app.id} className="app-icon-row">
              {app.icon ? <img src={app.icon} alt="" width={32} height={32} /> : <span className="app-icon-blank" />}
              <span className="app-icon-name" title={app.id}>
                {app.name}
                {app.custom ? <small>Custom icon</small> : null}
              </span>
              <button type="button" className="push" disabled={busy === app.id} onClick={() => choose(app.id)}>
                Change…
              </button>
              <button type="button" className="push" disabled={!app.custom || busy === app.id} onClick={() => void reset(app.id)}>
                Reset to default
              </button>
            </li>
          ))}
        </ul>
        <p role="status">{status}</p>
        <Row label="Refresh list" hint="Apps you opened since this page loaded appear after a refresh.">
          <button type="button" className="push" onClick={reload}>Refresh</button>
        </Row>
      </Card>
    </>
  );
}

const PALETTES: Config["appearance"]["palette"][] = ["system", "light", "dark", "midnight", "obsidian", "graphite", "slate", "nord", "evergreen", "espresso", "plum", "porcelain"];
const label = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);
/** The colour each palette draws; "system", "light", "dark" and "midnight"
 * follow Windows or a fixed tint. */
const PALETTE_COLORS: Record<Config["appearance"]["palette"], string> = {
  system: "linear-gradient(135deg, #f3f3f3 50%, #2b2b2b 50%)", light: "#f3f3f3", dark: "#2b2b2b", midnight: "rgb(18,27,48)",
  obsidian: "rgb(8,8,10)", graphite: "rgb(28,28,30)", slate: "rgb(17,23,33)", nord: "rgb(46,52,64)",
  evergreen: "rgb(12,21,18)", espresso: "rgb(26,21,18)", plum: "rgb(22,17,28)", porcelain: "rgb(245,246,248)",
};
const PALETTE_CHOICES = PALETTES.map((value) => ({ value, label: label(value), art: <Swatch color={PALETTE_COLORS[value]} /> }));

function hexAlpha(color: string): number {
  return color.length === 9 ? Math.round((parseInt(color.slice(7, 9), 16) / 255) * 100) : 100;
}
function withAlpha(rgb: string, percent: number): string {
  const alpha = Math.round((percent / 100) * 255).toString(16).padStart(2, "0").toUpperCase();
  return `${rgb.slice(0, 7).toUpperCase()}${alpha}`;
}

/** Built-in themes and the custom style editor. */
export function ThemesSection({ config, update }: { config: Config; update: Update }) {
  const defaults = useDefaults();
  const style = config.style;
  // Editing any value by hand turns the look into a custom one.
  const setStyle = (patch: Partial<DockStyle>) => update({ style: { ...style, ...patch }, theme: "" });
  const setAppearance = (patch: Partial<Config["appearance"]>) =>
    update({ appearance: { ...config.appearance, ...patch }, theme: "" });
  const current = THEMES.find((item) => item.id === config.theme);

  return (
    <>
      <Card title="Themes">
        <p>Pick a look for the dock. Every theme only changes Docklume's own dock and can be fine-tuned below.</p>
        <p role="status">Current theme: {current ? current.name : "Custom"}</p>
        <div className="preset-gallery">
          {THEMES.map((item) => {
            const s = item.patch.style;
            const a = item.patch.appearance;
            return (
              <button
                key={item.id}
                type="button"
                className="preset-option"
                aria-pressed={config.theme === item.id}
                onClick={() => update(item.patch)}
              >
                <span
                  className="preset-preview"
                  style={{
                    background: previewBackground(item.patch),
                    borderRadius: Math.round(((a?.roundness ?? 36) / 100) * 30),
                    border: s?.border === "solid" ? `${s.borderWidth}px solid ${s.borderColor}` : s?.border === "none" ? "none" : "1px solid #ffffff40",
                    boxShadow: a?.shadow ? "0 5px 12px #0004" : "none",
                  }}
                >
                  {[0, 1, 2, 3, 4].map((i) => (
                    <span key={i} style={{ width: 14, height: 14, background: ["#62a8ef", "#f5b35c", "#91c688", "#d48cbb", "#b3a4ef"][i] }} />
                  ))}
                </span>
                <strong>{item.name}</strong>
                <small>{item.description}</small>
              </button>
            );
          })}
        </div>
      </Card>
      <Card title="Custom style">
        <Row label="Palette">
          <Dropdown<Config["appearance"]["palette"]> label="Palette" columns={3} value={config.appearance.palette}
              options={PALETTE_CHOICES} onChange={(palette) => setAppearance({ palette })} />
        </Row>
        <Row label="Custom tint color" hint="Replaces the palette's background color.">
          <Toggle label="Custom tint color" checked={style.tintColor !== null} onChange={(on) => setStyle({ tintColor: on ? "#2C2C2E" : null })} />
        </Row>
        {style.tintColor !== null ? (
          <Row label="Tint color">
            <input type="color" aria-label="Tint color" value={style.tintColor.slice(0, 7).toLowerCase()} onChange={(event) => setStyle({ tintColor: event.target.value.toUpperCase() })} />
          </Row>
        ) : null}
        <Row label="Glass transparency" hint="Respects Windows transparency and energy saver settings.">
          <Toggle label="Glass transparency" checked={config.appearance.transparency} onChange={(transparency) => setAppearance({ transparency })} />
        </Row>
        <Row label="Blur behind the dock" hint="Off shows the desktop through a transparent dock without blur.">
          <Toggle label="Blur behind the dock" checked={style.blur} onChange={(blur) => setStyle({ blur })} />
        </Row>
        <Row label="Tint opacity">
          <Slider label="Tint opacity" unit="%" value={config.appearance.opacity} defaultValue={defaults?.appearance.opacity} min={0} max={100} before="Clear" after="Solid" onChange={(opacity) => setAppearance({ opacity })} />
        </Row>
        <Row label="Corner roundness">
          <Slider label="Corner roundness" value={config.appearance.roundness} defaultValue={defaults?.appearance.roundness} min={0} max={50} before="Square" after="Round" onChange={(roundness) => setAppearance({ roundness })} />
        </Row>
        <Row label="Shadow">
          <Toggle label="Shadow" checked={config.appearance.shadow} onChange={(shadow) => setAppearance({ shadow })} />
        </Row>
        <Row label="Top highlight" hint="The soft sheen across the top of the dock.">
          <Toggle label="Top highlight" checked={style.sheen} onChange={(sheen) => setStyle({ sheen })} />
        </Row>
        <Row label="Border">
          <Segmented<DockStyle["border"]> label="Border" value={style.border} options={[{ value: "glass", label: "Glass" }, { value: "solid", label: "Solid" }, { value: "none", label: "None" }]} onChange={(border) => setStyle({ border })} />
        </Row>
        {style.border === "solid" ? (
          <>
            <Row label="Border color">
              <input type="color" aria-label="Border color" value={style.borderColor.slice(0, 7).toLowerCase()} onChange={(event) => setStyle({ borderColor: withAlpha(event.target.value, hexAlpha(style.borderColor)) })} />
            </Row>
            <Row label="Border opacity">
              <Slider label="Border opacity" unit="%" value={hexAlpha(style.borderColor)} defaultValue={defaults ? hexAlpha(defaults.style.borderColor) : undefined} min={0} max={100} before="Clear" after="Solid" onChange={(percent) => setStyle({ borderColor: withAlpha(style.borderColor, percent) })} />
            </Row>
            <Row label="Border width">
              <Slider label="Border width" unit="px" value={style.borderWidth} defaultValue={defaults?.style.borderWidth} min={BORDER_WIDTH.min} max={BORDER_WIDTH.max} before="Thin" after="Thick" onChange={(borderWidth) => setStyle({ borderWidth })} />
            </Row>
          </>
        ) : null}
        <Row label="Open-app indicator">
          <Segmented<DockStyle["indicator"]> label="Open-app indicator" value={style.indicator} options={[{ value: "dot", label: "Dot" }, { value: "bar", label: "Bar" }, { value: "line", label: "Line" }]} onChange={(indicator) => setStyle({ indicator })} />
        </Row>
        <Row label="Custom indicator color" hint="Off: black or white, whichever stands out on the dock. Any color stays visible on every theme.">
          <Toggle label="Custom indicator color" checked={style.indicatorColor !== null} onChange={(on) => setStyle({ indicatorColor: on ? "#FFFFFFD7" : null })} />
        </Row>
        {style.indicatorColor !== null ? (
          <Row label="Indicator color">
            <input type="color" aria-label="Indicator color" value={style.indicatorColor.slice(0, 7).toLowerCase()} onChange={(event) => setStyle({ indicatorColor: withAlpha(event.target.value, hexAlpha(style.indicatorColor ?? "#FFFFFF")) })} />
          </Row>
        ) : null}
        <Row label="Indicator opacity" hint="One solid colour, from faint to fully opaque.">
          <Slider label="Indicator opacity" unit="%" value={style.indicatorOpacity ?? 100} defaultValue={100} min={10} max={100} before="Faint" after="Solid" onChange={(indicatorOpacity) => setStyle({ indicatorOpacity })} />
        </Row>
      </Card>
    </>
  );
}

/** Settings each page's "Reset" puts back. Pins, custom icons, the Side Dock
 * and weather coordinates are the user's own and are never reset here. */
const SECTION_KEYS: Partial<Record<SectionId, (keyof Config)[]>> = {
  dock: ["dockEnabled", "position", "iconSize", "dockPadding", "edgeGap", "magnification", "magnifiedSize", "autoHide", "showIndicators",
    "windowPreviews", "clickShowsWindows", "showRecents", "showStart", "genie", "bounceOnOpen", "reducedMotion",
    "clickThrough", "fullBar", "systemTray", "showMinimized", "animationSpeed"],
  themes: ["theme", "appearance", "style"],
  menubar: ["islandEnabled", "islandAutoHide", "islandExpandHover", "islandPosition", "islandScale", "statusMedia", "statusVolume",
    "statusBattery", "statusClipboard", "statusWeather", "islandPillWeather", "islandWifi", "islandNetSpeed", "islandPillBattery", "islandHardware", "islandPerformance",
    "islandPerformanceFps", "islandNotifications", "islandNotificationFlash", "dockNotificationFlash", "notificationContents",
    "notificationFocus", "notificationSeconds", "hideWindowsBanners"],
  taskbar: ["windowsTaskbar"],
  clock: ["deskClock"],
};

/** "Reset this page to defaults", armed by the first click and done by the second. */
export function SectionReset({ section, config, update }: { section: SectionId; config: Config; update: Update }) {
  const [armed, setArmed] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  useEffect(() => setArmed(false), [section]);
  const keys = SECTION_KEYS[section];
  if (!keys) return null;
  const click = () => {
    if (!armed) {
      setArmed(true);
      timer.current = window.setTimeout(() => setArmed(false), 4000);
      return;
    }
    window.clearTimeout(timer.current);
    setArmed(false);
    defaultConfig()
      .then((defaults) => {
        const patch: Partial<Config> = {};
        for (const key of keys) (patch as Record<string, unknown>)[key] = defaults[key];
        if (section === "dock") patch.style = { ...config.style, iconGap: defaults.style.iconGap };
        if (section === "themes") patch.style = { ...defaults.style, iconGap: config.style.iconGap };
        // The Side Dock's look and behavior go back too; its apps stay.
        if (section === "dock" || section === "taskbar") patch.secondDock = { ...defaults.secondDock, pinned: config.secondDock.pinned };
        update(patch);
        if (section === "menubar") return resetIslandLook();
      })
      .catch(() => {});
  };
  return (
    <div className="section-reset">
      <span>{armed ? section === "menubar" ? "Click again to put every tab of this page, and the island's right-click menu, back to how they were when Docklume was installed." : "Click again to put this page back to how it was when Docklume was installed." : "Only this page changes. Your pinned apps and icons stay."}</span>
      <button type="button" className={armed ? "push push-danger" : "push"} onClick={click}>
        {armed ? "Confirm reset" : "Reset this page to defaults"}
      </button>
    </div>
  );
}

interface SearchResultsProps {
  query: string;
  sections: { id: SectionId; title: string }[];
  render: (id: SectionId) => ReactNode;
  onPick: (id: SectionId) => void;
}

/** Every page at once, with only the options that match the search showing. */
export function SearchResults({ query, sections, render, onPick }: SearchResultsProps) {
  const root = useRef<HTMLDivElement>(null);
  const [found, setFound] = useState(true);
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);
    const matches = (text: string) => words.every((word) => text.toLowerCase().includes(word));
    const apply = () => {
      let any = false;
      el.querySelectorAll<HTMLElement>(".search-group").forEach((group) => {
        let groupHit = false;
        group.querySelectorAll<HTMLElement>(".row").forEach((row) => {
          const hit = matches(row.textContent ?? "") || matches(row.querySelector("[aria-label]")?.getAttribute("aria-label") ?? "");
          row.hidden = !hit;
          const sub = row.closest<HTMLElement>(".row-sub");
          if (sub) sub.hidden = !hit;
          groupHit ||= hit;
        });
        group.querySelectorAll<HTMLElement>(".card-group, section.card, dl.card").forEach((card) => {
          card.hidden = !Array.from(card.querySelectorAll<HTMLElement>(".row")).some((row) => !row.hidden);
        });
        group.hidden = !groupHit;
        any ||= groupHit;
      });
      setFound(any);
    };
    apply();
    const observer = new MutationObserver(apply);
    observer.observe(el, { childList: true, subtree: true });
    return () => observer.disconnect();
  }, [query]);
  return (
    <div className="search-results" ref={root}>
      {sections.map(({ id, title }) => (
        <div className="search-group" key={id}>
          <button type="button" className="search-group-title" onClick={() => onPick(id)}>{title} ›</button>
          {render(id)}
        </div>
      ))}
      {found ? null : (
        <p className="search-empty">No settings match “{query.trim()}”. App icons are changed on the App Icons page.</p>
      )}
    </div>
  );
}
