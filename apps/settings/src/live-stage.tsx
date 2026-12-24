import { invoke } from "@tauri-apps/api/core";
import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { ClockPill, PILL_HEIGHT, type PillLook, pillWidth, useFaceTime } from "./clock-face";
import type { Config } from "./config";
import { Card } from "./controls";

/** Live previews: a piece of desktop with the island or the taskbar on it. */

const STILL = "(prefers-reduced-motion: reduce)";
const smooth = (t: number) => { const x = Math.min(1, Math.max(0, t)); return x * x * (3 - 2 * x); };

function Stage({ children, foot, height, label }: { children: ReactNode; foot: ReactNode; height: number; label: string }) {
  return (
    <Card title="Live preview">
      <div className="live">
        <div className="live-stage" style={{ height }} role="img" aria-label={label}>{children}</div>
        <div className="live-foot">{foot}</div>
      </div>
    </Card>
  );
}

/* ---- Notifications ---- */

/** The island's own numbers: see DrawNotification and s_noticeUntil in apps/island/island.cpp. */
const BANNER = { width: 332, wordsIn: 0.2, wordsTake: 0.52, wordsOut: 0.4, glow: 1.4, stiffness: 88 } as const;
/** Before the banner arrives, and the longest the preview keeps it up. */
const LEAD = 0.45, LONGEST = 6;

/** A spring that settles without swinging back, as the island's does for banners. */
const settle = (from: number, to: number, t: number) => {
  if (t <= 0) return from;
  const w = Math.sqrt(BANNER.stiffness);
  return to + (from - to) * (1 + w * t) * Math.exp(-w * t);
};

interface NoticeStageProps {
  config: Config;
  colours: PillLook;
  clock: number;
}

export function NoticeStage({ config, colours, clock }: NoticeStageProps) {
  const time = useFaceTime();
  const pill = useRef<HTMLDivElement>(null);
  const face = useRef<HTMLDivElement>(null);
  const words = useRef<HTMLDivElement>(null);
  const halo = useRef<HTMLDivElement>(null);
  const card = useRef<HTMLDivElement | null>(null);
  const toast = useRef<HTMLDivElement>(null);
  const [run, setRun] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [test, setTest] = useState<{ busy: boolean; note: string; failed?: boolean }>({ busy: false, note: "" });

  const contents = config.notificationContents;
  const shown = config.islandNotifications;
  const glows = config.islandNotificationFlash;
  const popup = !(shown && (config.hideWindowsBanners ?? true));
  const stay = Math.min(config.notificationSeconds, LONGEST);
  const rest = pillWidth(clock, time);
  const tall = contents ? 70 : 48;
  const scale = Math.min(1.3, Math.max(0.7, config.islandScale / 100));

  // Plays by the clock, so it runs at the island's own pace on any screen.
  useLayoutEffect(() => {
    const box = pill.current, idle = face.current, text = words.current, light = halo.current, windows = toast.current, note = card.current;
    if (!box || !idle || !text || !light || !windows || !note) return;
    const draw = (t: number) => {
      const gone = stay - t;  // seconds until it closes
      const open = (from: number, to: number) => (!shown ? from : gone > 0 ? settle(from, to, t) : settle(settle(from, to, stay), from, -gone));
      // The island keeps its own size; the notification card slides out below it.
      // Variant A: the island itself morphs into the notification capsule.
      const wide = contents ? 392 : BANNER.width;
      const high = contents ? 146 : tall + 44;
      box.style.width = `${open(rest, wide).toFixed(2)}px`;
      box.style.height = `${open(PILL_HEIGHT, high).toFixed(2)}px`;
      const morph = Math.min(1, Math.max(0, (parseFloat(box.style.height) - PILL_HEIGHT) / (high - PILL_HEIGHT)));
      box.style.borderRadius = `${((PILL_HEIGHT / 2) * (1 - morph) + 28 * morph).toFixed(2)}px`;
      note.style.opacity = "0";
      void note;
      const arrive = smooth((t - BANNER.wordsIn) / BANNER.wordsTake), leave = smooth(gone / BANNER.wordsOut);
      text.style.opacity = String(shown ? arrive * leave : 0);
      text.style.transform = `translate(-50%, calc(-50% + ${((1 - arrive) * 7).toFixed(2)}px))`;
      idle.style.opacity = String(!shown || t <= 0 ? 1 : gone > 0 ? 1 - smooth(t / 0.16) : smooth((-gone - 0.18) / 0.3));
      const beat = t > 0 && t < BANNER.glow ? 0.5 - 0.5 * Math.cos((t * 4 * Math.PI) / BANNER.glow) : 0;
      light.style.opacity = String(shown && glows ? beat : 0);
      const pop = popup ? smooth(t / 0.35) * smooth((gone + 0.3) / 0.3) : 0;
      windows.style.opacity = String(pop);
      windows.style.transform = `translateX(${((1 - pop) * 24).toFixed(1)}px)`;
    };
    if (window.matchMedia(STILL).matches || config.reducedMotion) { draw(Math.min(1.5, stay - 0.5)); return; }
    let frame = 0, start = 0;
    const step = (now: number) => {
      start ||= now;
      const t = (now - start) / 1000 - LEAD;
      draw(t);
      if (t < stay + 1.4) frame = requestAnimationFrame(step);
      else setPlaying(false);
    };
    draw(-LEAD);
    setPlaying(true);
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [run, shown, glows, popup, contents, stay, rest, tall, config.reducedMotion]);

  const again = useRef(0);
  useEffect(() => () => window.clearTimeout(again.current), []);
  const testOnIsland = () => {
    setTest({ busy: true, note: "Look at the island on your screen." });
    window.clearTimeout(again.current);
    invoke("test_island_notice", { contents, seconds: config.notificationSeconds })
      .then(() => { again.current = window.setTimeout(() => setTest({ busy: false, note: "" }), (config.notificationSeconds + 1) * 1000); })
      .catch((error) => setTest({ busy: false, note: String(error), failed: true }));
  };

  const note = test.note
    || (!config.islandEnabled ? "The island is off, so there is nothing to test on yet."
      : !shown ? "Banners are off, so the island stays as it is."
      : "A sample email, with your options below. The test shows it on the real island, even during Do not disturb.");
  return (
    <Stage height={164} label="A sample email opening on the Dynamic Island and closing again" foot={
      <>
        <span className="live-note" role="status" data-failed={test.failed}>{note}</span>
        <button type="button" className="push" onClick={() => setRun(run + 1)}>
          <svg className="live-replay" viewBox="0 0 16 16" aria-hidden="true"><path d="M12.9 8a4.9 4.9 0 1 1-1.5-3.5M11.6 1.9v2.8H8.8" /></svg>Replay
        </button>
        <button type="button" className="push push-primary" disabled={!config.islandEnabled || test.busy} onClick={testOnIsland}>Test on island</button>
      </>
    }>
      <div className="live-top" style={{ transform: `scale(${scale})` }}>
        <div ref={pill} className="live-pill live-pill-notice" data-playing={playing} style={{
            background: config.notificationStyle === "light" ? "rgba(248,250,255,.93)" : config.notificationStyle === "dark" ? "linear-gradient(180deg,#111217,#07080b)" : colours.pill,
            color: config.notificationStyle === "light" ? "#0f172a" : config.notificationStyle === "dark" ? "#fff" : colours.ink,
          }}>
          <div ref={halo} className="live-halo" />
          <div ref={face} className="live-face"><ClockPill style={clock} time={time} {...colours} /></div>
          <div className="live-clip live-morph">
            <div ref={words} className="live-capsule">
              <div className="live-mini"><span className="live-mini-dot" /><span>Now Playing · DockLume</span><small>{time.shown}</small></div>
              <div className="live-mbody">
                <MailIcon />
                <div>
                  <p className="live-head"><b>{contents ? "New message from Alex" : "New notification"}</b><small>now</small></p>
                  {contents && <p className="live-body">The designs for Monday look great. I left two small notes on the second page, have a look when you have a minute.</p>}
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
      <div ref={toast} className="live-toast"><MailIcon /><span><b>Mail</b><small>Windows pop-up</small></span></div>
    </Stage>
  );
}

/** The same picture the island draws for the sample (SampleMailIcon). */
function MailIcon() {
  return (
    <svg className="live-mail" viewBox="0 0 32 32" aria-hidden="true">
      <defs><linearGradient id="live-mail-back" x2="0" y2="1"><stop stopColor="#4ab0ff" /><stop offset="1" stopColor="#1266eb" /></linearGradient></defs>
      <rect width="32" height="32" rx="8.3" fill="url(#live-mail-back)" />
      <rect x="7" y="9.5" width="18" height="13" rx="2" fill="#fff" />
      <path d="M8 11.1l8 6.2 8-6.2" fill="none" stroke="#2f87f3" strokeWidth="1.5" strokeLinejoin="round" />
    </svg>
  );
}

/* ---- Content: what sits beside the clock ---- */

export function ContentStage({ config, colours, clock }: NoticeStageProps) {
  const time = useFaceTime();
  const weather = config.statusWeather && config.islandPillWeather;
  const status = config.islandWifi || config.islandNetSpeed || config.islandPillBattery;
  const pages = ["Time", "Calendar", config.statusWeather && "Weather", config.islandHardware && "Hardware"].filter(Boolean);
  const scale = Math.min(1.3, Math.max(0.7, config.islandScale / 100)) * (config.islandNetSpeed && status && weather ? 0.92 : 1);
  return (
    <Stage height={104} label="The island with the readings you turned on" foot={
      <span className="live-note">{config.islandPerformance
        ? "The Performance pill takes the clock's place on the island while it is on."
        : `Sample readings. Open, the island has these pages: ${pages.join(", ")}, and more when you play music.`}</span>
    }>
      <div className="live-top" style={{ transform: `scale(${scale})` }}>
        {config.islandPerformance ? (
          <div className="live-pill live-strip" style={{ background: colours.pill, color: colours.ink }}>
            {[config.islandPerformanceFps && ["FPS", "144"], ["CPU", "23%"], ["RAM", "48%"], ["GPU", "31%"], ["Disk", "62%"]]
              .filter((item) => Array.isArray(item)).map(([name, value]) => <span key={name} className="live-stat"><small>{name}</small>{value}</span>)}
          </div>
        ) : (
          <div className="live-pill live-strip" style={{ background: colours.pill, color: colours.ink }}>
            <span className="live-clock" style={{ width: pillWidth(clock, time) - 28 }}><ClockPill style={clock} time={time} {...colours} /></span>
            <Slot on={weather}><span className="live-weather">🌤️ 24°</span></Slot>
            <Slot on={status}>
              {config.islandWifi && <svg width="17" height="13" viewBox="0 0 17 13" aria-hidden="true"><g fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round"><path d="M1.5 4.6a10 10 0 0 1 14 0M4 7.4a6.4 6.4 0 0 1 9 0" /></g><circle cx="8.5" cy="10.6" r="1.5" fill="currentColor" /></svg>}
              {config.islandNetSpeed && <><span>↓ 4.2 MB/s</span><span>↑ 310 KB/s</span></>}
              {config.islandPillBattery && <span className="live-battery"><svg width="23" height="12" viewBox="0 0 23 12" aria-hidden="true"><rect x=".6" y=".6" width="19" height="10.8" rx="3.2" fill="none" stroke="currentColor" strokeOpacity=".5" strokeWidth="1.1" /><rect x="2.3" y="2.3" width="12.6" height="7.4" rx="1.9" fill="currentColor" /><path d="M21.2 4.2v3.6" stroke="currentColor" strokeOpacity=".5" strokeWidth="1.6" strokeLinecap="round" /></svg>82%</span>}
            </Slot>
          </div>
        )}
      </div>
    </Stage>
  );
}

/** Folds open and shut, as the island widens for a new reading. */
function Slot({ on, children }: { on: boolean; children: ReactNode }) {
  return <span className="live-slot" data-open={on}><span><i />{children}</span></span>;
}

/* ---- Windows taskbar ---- */

const APPS: [string, string, string][] = [
  ["#5ac8fa", "#0a6cf0", "M10 21V11h12v10zM10 15h12"], ["#ffd46b", "#f29b1d", "M8 12h6l2 2h8v9H8z"], ["#7ee2a8", "#1fa65a", "M9 17l5 5 9-11"],
  ["#c79bff", "#7a45e6", "M16 9v14M9 16h14"], ["#ff9f8a", "#e8453c", "M9 11h14v10H9zM9 12l7 5 7-5"], ["#9fb3c8", "#4a6078", "M16 12a4 4 0 1 0 .01 0M16 8v2M16 22v2M8 16h2M22 16h2"],
];
const TASK = { icon: 24, cell: 44, bar: 48 } as const;

export function TaskbarStage({ config }: { config: Config }) {
  const row = useRef<HTMLDivElement>(null);
  const pointer = useRef<number | null>(null);
  const { animation, zoom, icons } = config.windowsTaskbar;
  const on = !config.dockEnabled && animation;
  useEffect(() => {
    const items = row.current ? Array.from(row.current.children) as HTMLElement[] : [];
    const still = window.matchMedia(STILL).matches || config.reducedMotion;
    let frame = 0, amount = 0, at = TASK.cell * 2.5, last = performance.now(), idle = 0;
    const step = (now: number) => {
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      // By itself it strolls along the row now and then; your pointer takes over.
      idle = pointer.current === null ? idle + dt : 0;
      const stroll = (idle % 6) / 3.4;
      const goal = pointer.current ?? (stroll < 1 ? TASK.cell * (0.5 + (APPS.length - 1) * smooth(stroll)) : null);
      const want = on && !still && goal !== null ? 1 : 0;
      amount += (want - amount) * (1 - Math.exp(-dt * 11));
      if (goal !== null) at += (goal - at) * (1 - Math.exp(-dt * 22));
      const grow = items.map((_, i) => {
        const away = Math.abs(at - (i + 0.5) * TASK.cell) / (TASK.cell * 2.2);
        return away < 1 ? amount * (zoom / 100 - 1) * (0.5 + 0.5 * Math.cos(Math.PI * away)) : 0;
      });
      // Neighbours make room, evenly to both sides of the pointer.
      const total = grow.reduce((sum, g) => sum + g, 0) * TASK.icon;
      let moved = -total / 2;
      items.forEach((item, i) => {
        const g = grow[i] ?? 0;
        item.style.transform = `translateX(${(moved + (g * TASK.icon) / 2).toFixed(2)}px) scale(${(1 + g).toFixed(4)})`;
        moved += g * TASK.icon;
      });
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [on, zoom, config.reducedMotion]);
  return (
    <Stage height={132} label="Icons on the taskbar growing under the pointer" foot={
      <span className="live-note">{config.dockEnabled
        ? "The dock is on, so the taskbar keeps Windows' own look. Turn on an option below to switch."
        : on ? `Move your pointer over the icons. They grow to ${zoom}%.` : "Icons stay their usual size. Turn on Magnify on hover to see them grow."}</span>
    }>
      <div className="live-taskbar">
        <div ref={row} className="live-apps"
          onPointerMove={(event) => { pointer.current = event.clientX - event.currentTarget.getBoundingClientRect().left; }}
          onPointerLeave={() => { pointer.current = null; }}>
          {APPS.map(([light, deep, path], i) => (
            <span key={deep} className="live-app">
              <svg viewBox="0 0 32 32" aria-hidden="true">
                <defs><linearGradient id={`live-app-${i}`} x2="0" y2="1"><stop stopColor={light} /><stop offset="1" stopColor={deep} /></linearGradient></defs>
                <rect x="2" y="2" width="28" height="28" rx={!config.dockEnabled && icons ? 9 : 5} fill={`url(#live-app-${i})`} />
                <path d={path} fill="none" stroke="#fff" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" />
              </svg>
            </span>
          ))}
        </div>
      </div>
    </Stage>
  );
}
