import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  type Config,
  DOCK_PADDING,
  EDGE_GAP,
  ICON_GAP,
  ICON_SIZE,
  MAX_MAGNIFIED_SIZE,
  defaultConfig,
  getAutostart,
  flushConfigSaves,
  loadConfig,
  saveConfig,
  whileInBackground,
  setAutostart,
} from "./config";
import { Card, DefaultsContext, Row, Slider, SubRow, Toggle } from "./controls";
import { type SectionId, SectionIcon } from "./icons";
import { Icon } from "./layered-icons";
import { AppIconsSection, SearchResults, SectionReset, SideDockSection, SystemTraySection, ThemesSection, ShowOnScreenSection, DeskClockSection, WindowsTaskbarSection } from "./sections";
import en from "./i18n/en.json";
import { applySettingsTheme } from "./theme";
import { MoreOptions, QuickSetup, SearchingContext } from "./quicksetup";
import { resetIslandLook } from "./island-look";
import { IslandPage } from "./island-page";
import { DockScreen, Tiles, WindowArt } from "./pickers";

type Texts = typeof en;
/** Dragging a slider saves at most this often; the dock redraws on each save. */
const SAVE_DELAY_MS = 60;
/** How long the reset button stays armed after the first click. */
const RESET_CONFIRM_MS = 4000;



export function App() {
  const [config, setConfig] = useState<Config | null>(null);
  const [autostart, setAutostartState] = useState(false);
  const [section, setSection] = useState<SectionId>("dock");
  const [failed, setFailed] = useState(false);
  const [version, setVersion] = useState("");
  const [confirmingReset, setConfirmingReset] = useState(false);
  const [query, setQuery] = useState("");
  const [defaults, setDefaults] = useState<Config | null>(null);
  const pending = useRef<Config | null>(null);
  const timer = useRef<number | undefined>(undefined);
  const resetTimer = useRef<number | undefined>(undefined);
  const nav = useRef<HTMLElement>(null);
  const searching = query.trim() !== "";

  useLayoutEffect(() => {
    const place = () => {
      const list = nav.current;
      const glide = list?.querySelector<HTMLElement>(".nav-glide");
      if (!list || !glide) return;
      const item = list.querySelector<HTMLElement>('.nav-item[aria-current="page"]');
      glide.style.opacity = item ? "1" : "0";
      if (!item) return;
      glide.style.height = `${item.offsetHeight}px`;
      glide.style.width = `${item.offsetWidth}px`;
      glide.style.transform = `translate(${item.offsetLeft}px, ${item.offsetTop}px)`;
      // Glide only after the first placement.
      requestAnimationFrame(() => { glide.dataset.ready = "true"; });
    };
    place();
    window.addEventListener("resize", place);
    return () => window.removeEventListener("resize", place);
  }, [section, searching, config === null]);

  useEffect(() => {
    let alive = true;
    Promise.all([loadConfig(), getAutostart()])
      .then(([loaded, starts]) => {
        if (!alive) return;
        setConfig(loaded);
        setAutostartState(starts);

      })
      .catch(() => alive && setFailed(true));
    defaultConfig()
      .then((factory) => alive && setDefaults(factory))
      .catch(() => {});
    getVersion()
      .then((current) => alive && setVersion(current))
      .catch(() => {});
    return () => {
      alive = false;
      window.clearTimeout(timer.current);
      window.clearTimeout(resetTimer.current);
    };
  }, []);

  useEffect(() => {
    const win = getCurrentWindow();
    let closing = false;
    const subscription = win.onCloseRequested(async event => {
      event.preventDefault();
      if (closing) return;
      closing = true;
      window.clearTimeout(timer.current);
      const latest = pending.current;
      pending.current = null;
      try { if (latest) await saveConfig(latest); await flushConfigSaves(); await win.destroy(); }
      catch { closing = false; setFailed(true); }
    });
    return () => { subscription.then(unlisten => unlisten()); };
  }, []);

  // The dock and the clock's own menu also change settings. Read them again
  // when this window comes forward, so a later save does not undo them.
  useEffect(() => {
    const read = () => {
      if (pending.current) return;
      flushConfigSaves()
        .then(loadConfig)
        .then((loaded) => {
          if (pending.current) return;
          setConfig((current) => (JSON.stringify(current) === JSON.stringify(loaded) ? current : loaded));
        })
        .catch(() => {});
    };
    const stop = whileInBackground(read);
    const subscription = getCurrentWindow().onFocusChanged(({ payload: focused }) => { if (focused) read(); });
    return () => { stop(); subscription.then((unlisten) => unlisten()).catch(() => {}); };
  }, []);

  const settingsTheme = config?.settingsTheme ?? "system";
  useEffect(() => {
    if (config) applySettingsTheme(settingsTheme);
  }, [settingsTheme, config === null]);

  // Shows the change at once and saves the latest value shortly after, so a
  // slider drag does not write the file on every pixel.
  const update = useCallback((patch: Partial<Config>) => {
    setConfig((current) => {
      if (!current) return current;
      const next = { ...current, ...patch };
      if (next.magnifiedSize < next.iconSize) next.magnifiedSize = next.iconSize;
      pending.current = next;
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => {
        const latest = pending.current;
        pending.current = null;
        if (latest) {
          saveConfig(latest)
            .then(() => setFailed(false))
            .catch(() => setFailed(true));
        }
      }, SAVE_DELAY_MS);
      return next;
    });
  }, []);

  const changeAutostart = useCallback((enabled: boolean) => {
    setAutostartState(enabled);
    setAutostart(enabled).catch(() => {
      setAutostartState(!enabled);
      setFailed(true);
    });
  }, []);



  // Two clicks: the first arms the button, the second resets. Pinned and
  // recent apps stay; they belong to the user, not to the settings.
  const reset = useCallback(() => {
    if (!confirmingReset) {
      setConfirmingReset(true);
      resetTimer.current = window.setTimeout(() => setConfirmingReset(false), RESET_CONFIRM_MS);
      return;
    }
    setConfirmingReset(false);
    defaultConfig()
      .then(({ pinned: _pinned, recent: _recent, ...defaults }) => { update(defaults); return resetIslandLook(); })
      .catch(() => setFailed(true));
  }, [confirmingReset, update]);

  if (!config) return <div className="window" role="status">{failed ? "Could not load settings. Close and reopen Docklume Settings." : "Loading Docklume…"}</div>;
  const t = en;
  const appWindow = getCurrentWindow();
  const renderSection = (s: SectionId) => (
    s === "dock" ? (
            <>
              <ShowOnScreenSection config={config} update={update} />
              {!config.dockEnabled && !searching && <p className="page-note">The dock is off. You can still set it up here; it uses these options when you turn it on.</p>}
              <QuickSetup config={config} update={update} />
              <Card title="Size and position">
                <Row label="Dock position" hint="Choose any screen edge. Size automatically fits the display.">
                  <Tiles<Config["position"]> label="Dock position" value={config.position}
                    options={(["bottom","top","left","right"] as const).map((edge)=>({value:edge,label:edge.charAt(0).toUpperCase()+edge.slice(1),art:<DockScreen edge={edge}/>}))}
                    onChange={(position)=>update({position})} />
                </Row>
                <Row label={t.size}>
                  <Slider
                    label={t.size}
                    unit="px" value={config.iconSize} defaultValue={defaults?.iconSize}
                    min={ICON_SIZE.min}
                    max={ICON_SIZE.max}
                    before={t.small}
                    after={t.large}
                    onChange={(iconSize) => update({ iconSize })}
                  />
                </Row>
                <Row label="Dock height" hint={`Space above and below the icons. Dock height: ${config.iconSize + 2 * config.dockPadding} px at 100% scaling.`}>
                  <Slider
                    label="Dock height"
                    unit="px" value={config.dockPadding} defaultValue={defaults?.dockPadding}
                    min={DOCK_PADDING.min}
                    max={DOCK_PADDING.max}
                    before="Slim"
                    after="Tall"
                    onChange={(dockPadding) => update({ dockPadding })}
                  />
                </Row>
                <Row label="Space between icons">
                  <Slider
                    label="Space between icons"
                    unit="px" value={config.style.iconGap} defaultValue={defaults?.style.iconGap}
                    min={ICON_GAP.min}
                    max={ICON_GAP.max}
                    before="Tight"
                    after="Wide"
                    onChange={(iconGap) => update({ style: { ...config.style, iconGap } })}
                  />
                </Row>
                <Row label="Gap from screen edge" hint="0 places the dock flush against the edge of the screen.">
                  <Slider
                    label="Gap from screen edge"
                    unit="px" value={config.edgeGap} defaultValue={defaults?.edgeGap}
                    min={EDGE_GAP.min}
                    max={EDGE_GAP.max}
                    before="Flush"
                    after="Floating"
                    onChange={(edgeGap) => update({ edgeGap })}
                  />
                </Row>
                <Row label={t.magnification} hint={t.magnificationHint}>
                  <Toggle
                    label={t.magnification}
                    checked={config.magnification}
                    onChange={(magnification) => update({ magnification })}
                  />
                </Row>
                <SubRow label={t.magnifiedSize} open={config.magnification}>
                  <Slider
                    label={t.magnifiedSize}
                    unit="px" value={config.magnifiedSize} defaultValue={defaults?.magnifiedSize}
                    min={config.iconSize}
                    max={MAX_MAGNIFIED_SIZE}
                    before={t.small}
                    after={t.large}
                    onChange={(magnifiedSize) => update({ magnifiedSize })}
                  />
                </SubRow>
              </Card>
              <Card title={t.groupBehavior}>
                <Row label={t.autoHide} hint={t.autoHideHint}>
                  <Toggle
                    label={t.autoHide}
                    checked={config.autoHide}
                    onChange={(autoHide) => update({ autoHide })}
                  />
                </Row>
                <Row label={t.showIndicators} hint="A small mark under each app that is open.">
                  <Toggle
                    label={t.showIndicators}
                    checked={config.showIndicators}
                    onChange={(showIndicators) => update({ showIndicators })}
                  />
                </Row>
                <Row label="Window previews on hover" hint="Rest the pointer on an app to see its open windows. Click a preview to switch to it.">
                  <Toggle
                    label="Window previews on hover"
                    checked={config.windowPreviews}
                    onChange={(windowPreviews) => update({ windowPreviews })}
                  />
                </Row>
                <Row label="Click shows all windows" hint="Clicking an app with two or more open windows shows them side by side to pick one.">
                  <Toggle
                    label="Click shows all windows"
                    checked={config.clickShowsWindows}
                    onChange={(clickShowsWindows) => update({ clickShowsWindows })}
                  />
                </Row>
                <Row label={t.showRecents} hint={t.showRecentsHint}>
                  <Toggle
                    label={t.showRecents}
                    checked={config.showRecents}
                    onChange={(showRecents) => update({ showRecents })}
                  />
                </Row>
                <Row label={t.showMinimized} hint={t.showMinimizedHint}>
                  <Toggle
                    label={t.showMinimized}
                    checked={config.showMinimized}
                    onChange={(showMinimized) => update({ showMinimized })}
                  />
                </Row>
                <Row label="Show the Start button" hint="The Windows button at the beginning of the dock. Turn off to hide it.">
                  <Toggle
                    label="Show the Start button"
                    checked={config.showStart}
                    onChange={(showStart) => update({ showStart })}
                  />
                </Row>
                <Row label={t.genie} hint={t.genieHint}>
                  <Toggle
                    label={t.genie}
                    checked={config.genie}
                    onChange={(on) => update({ genie: on, bounceOnOpen: on })}
                  />
                </Row>
                <Row label="Animation speed" hint="How fast the dock magnifies, hides and draws windows in. 100 feels like the Mac.">
                  <Slider
                    label="Animation speed"
                    unit="%" value={config.animationSpeed ?? 100} defaultValue={defaults?.animationSpeed ?? 100}
                    min={50}
                    max={200}
                    before="Slower"
                    after="Faster"
                    disabled={config.reducedMotion}
                    onChange={(animationSpeed) => update({ animationSpeed })}
                  />
                </Row>
              </Card>
              <MoreOptions title="More options" summary="Reduce motion, click-through and the bar behind the dock">
                <Row label="Reduce motion" hint="Disables magnification, bounce and genie animations."><Toggle label="Reduce motion" checked={config.reducedMotion} onChange={(reducedMotion)=>update({reducedMotion})}/></Row>
                <Row label="Click-through empty areas" hint="Clicks on the dock's background and the gaps between icons go to the window underneath.">
                  <Toggle
                    label="Click-through empty areas"
                    checked={config.clickThrough}
                    onChange={(clickThrough) => update({ clickThrough })}
                  />
                </Row>
                <Row label="Bar behind the dock" hint="Fills the strip the dock reserves along the screen edge with the dock's colour, so the wallpaper does not show beside the dock.">
                  <Toggle
                    label="Bar behind the dock"
                    checked={config.fullBar}
                    onChange={(fullBar) => update({ fullBar })}
                  />
                </Row>
              </MoreOptions>
              <SystemTraySection config={config} update={update} />
              <SideDockSection config={config} update={update} />
            </>
          ) : s === "icons" ? (
            <AppIconsSection />
          ) : s === "taskbar" ? (
            <>
              <WindowsTaskbarSection config={config} update={update} />
              {/* Also on the Dock page: a search shows it once. */}
              {searching ? null : <SideDockSection config={config} update={update} />}
            </>
          ) : s === "clock" ? (
            <DeskClockSection config={config} update={update} />
          ) : s === "themes" ? (
            <ThemesSection config={config} update={update} />
          ) : s === "menubar" ? (
            <IslandPage config={config} defaults={defaults} update={update} />
          ) : (
            <>
              <Card>
                <Row label="Appearance" hint="The look of this Settings window. Match Windows follows the Windows app theme and switches with it.">
                  <Tiles<"system" | "light" | "dark"> label="Appearance" value={config.settingsTheme ?? "system"}
                    options={[{ value: "light", label: "Light", art: <WindowArt look="light"/> }, { value: "dark", label: "Dark", art: <WindowArt look="dark"/> }, { value: "system", label: "Match Windows", art: <WindowArt look="system"/> }]}
                    onChange={(settingsTheme) => update({ settingsTheme })} />
                </Row>
                <Row label={t.autostart} hint="Starts quietly with Windows, with your settings and taskbar icons. This window stays closed.">
                  <Toggle label={t.autostart} checked={autostart} onChange={changeAutostart} />
                </Row>
              </Card>
              <section className="about" aria-labelledby="about-name">
                <header className="about-header">
                  <img className="about-logo" src="/docklume.png" alt="Docklume logo" width={64} height={64}/>
                  <div className="about-heading">
                    <div className="about-title">
                      <h2 id="about-name">Docklume</h2>
                      <span className="about-version">Version {version}</span>
                    </div>
                    <p className="about-tagline">A little elegance for your Windows desktop.</p>
                  </div>
                </header>
                <dl className="card about-details">
                  <div className="about-row"><Icon name="info" /><dt>Version</dt><dd>{version} (64-bit)</dd></div>
                  <div className="about-row"><Icon name="text" /><dt>Developer</dt><dd>Yeasin Arafat Sadiq</dd></div>
                  <div className="about-row"><Icon name="message" /><dt>Contact</dt><dd><a className="about-link" href="mailto:hello@docklume.click" onClick={(event)=>{event.preventDefault();invoke('open_contact',{kind:'email'}).catch(()=>setFailed(true));}}>hello@docklume.click</a></dd></div>
                  <div className="about-row"><Icon name="open" /><dt>Website</dt><dd><a className="about-link" href="https://www.docklume.click/" onClick={(event)=>{event.preventDefault();invoke('open_contact',{kind:'website'}).catch(()=>setFailed(true));}}>www.docklume.click</a></dd></div>
                  <div className="about-row"><Icon name="bell" /><dt>Feedback</dt><dd><a className="about-link" href="mailto:hello@docklume.click" onClick={(event)=>{event.preventDefault();invoke('open_contact',{kind:'feedback'}).catch(()=>setFailed(true));}}>Send feedback / Report a problem</a></dd></div>
                </dl>
              </section>
              <Card>
                <Row label={t.reset} hint={confirmingReset ? t.resetConfirmHint : t.resetHint}>
                  <button
                    type="button"
                    className={confirmingReset ? "push push-danger" : "push"}
                    onClick={reset}
                  >
                    {confirmingReset ? t.resetConfirm : t.resetButton}
                  </button>
                </Row>
              </Card>
            </>
          )
  );

  return (
    <DefaultsContext.Provider value={defaults}>
    <SearchingContext.Provider value={query.trim() !== ""}>
    <div className="window">
      <aside className="sidebar" data-tauri-drag-region>
        <div className="traffic" data-tauri-drag-region>
          <button type="button" className="light light-close" aria-label={t.close} title={t.close}
            onClick={async () => { window.clearTimeout(timer.current); const latest=pending.current; pending.current=null; try { if(latest) await saveConfig(latest); await appWindow.close(); } catch { setFailed(true); } }}>
            <svg className="light-glyph" viewBox="0 0 12 12" aria-hidden="true"><path d="M3.6 3.6l4.8 4.8M8.4 3.6l-4.8 4.8"/></svg>
          </button>
          <button type="button" className="light light-minimize" aria-label={t.minimize} title={t.minimize} onClick={() => appWindow.minimize()}>
            <svg className="light-glyph" viewBox="0 0 12 12" aria-hidden="true"><path d="M3 6h6"/></svg>
          </button>
          <button type="button" className="light light-zoom" aria-label={t.zoom} title={t.zoom} onClick={() => appWindow.toggleMaximize()}>
            <svg className="light-glyph" viewBox="0 0 12 12" aria-hidden="true"><path d="M3.5 8.5v-4l4 4zM8.5 3.5v4l-4-4z"/></svg>
          </button>
        </div>
        <div className="brand"><img src="/docklume.png" alt=""/><strong>Docklume</strong><small>Lightweight Dock for Windows</small></div>
        <label className="search">
          <svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="7" cy="7" r="4.6"/><path d="M10.4 10.4L14 14"/></svg>
          <input type="search" placeholder="Search settings" aria-label="Search settings" value={query} onChange={(event) => setQuery(event.target.value)} onKeyDown={(event) => { if (event.key === "Escape") setQuery(""); }} />
        </label>
        <nav ref={nav}>
          <i className="nav-glide" aria-hidden="true" />
          {SECTIONS.map((id) => (
            <NavItem
              key={id}
              section={id}
              active={!query.trim() && section === id}
              onSelect={() => { setQuery(""); setSection(id); }}
            >
              {sectionTitle(t, id)}
            </NavItem>
          ))}
        </nav>
      </aside>

      <main className="content">
        <header className="content-title" data-tauri-drag-region>
          <span key={searching ? "search" : section}>{searching ? "Search results" : sectionTitle(t, section)}</span>
          <small className="content-intro">{query.trim() ? `Settings matching “${query.trim()}”` : SECTION_INTRO[section]}</small>
        </header>
        <div className="content-body" key={query.trim() ? "search" : section}>
          {query.trim() ? (
            <SearchResults query={query} sections={SECTIONS.filter((id) => id !== "icons").map((id) => ({ id, title: sectionTitle(t, id) }))} render={renderSection} onPick={(id) => { setQuery(""); setSection(id); }} />
          ) : (
            <>
              {renderSection(section)}
              <SectionReset section={section} config={config} update={update} />
            </>
          )}
          {failed ? (
            <p className="error" role="alert">
              {t.saveError}
            </p>
          ) : null}
        </div>
      </main>
    </div>
    </SearchingContext.Provider>
    </DefaultsContext.Provider>
  );
}

const SECTIONS: readonly SectionId[] = ["dock", "taskbar", "icons", "themes", "menubar", "clock", "system"];

/** One line under each page title, saying what the page is for. */
const SECTION_INTRO: Record<SectionId, string> = {
  dock: "Size, position and how the dock behaves.",
  taskbar: "Docklume's icons and animation on Windows' own taskbar.",
  clock: "A clock on your desktop, in four styles.",
  icons: "Change the picture of any app in the dock or on the taskbar.",
  themes: "Colours, glass and the open-app indicator.",
  menubar: "The pill at the top of the screen: music, time, notifications and more.",
  system: "Start-up, appearance and information about Docklume.",
};

function sectionTitle(t: Texts, section: SectionId): string {
  switch (section) {
    case "dock":
      return t.dock;
    case "taskbar":
      return "Windows taskbar";
    case "clock":
      return "Desktop clock";
    case "icons":
      return "App Icons";
    case "themes":
      return "Themes";
    case "menubar":
      return "Dynamic Island";
    case "system":
      return t.system;
  }
}

interface NavItemProps {
  section: SectionId;
  active: boolean;
  onSelect: () => void;
  children: string;
}

function NavItem({ section, active, onSelect, children }: NavItemProps) {
  return (
    <button
      type="button"
      className="nav-item"
      aria-current={active ? "page" : undefined}
      onClick={onSelect}
    >
      <SectionIcon section={section} />
      {children}
    </button>
  );
}
