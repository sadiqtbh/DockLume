import { invoke } from "@tauri-apps/api/core";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { whileInBackground } from "./config";

/**
 * The island's clock styles as it draws them on the small pill: the same sizes,
 * colours and spacing as `Painter::Small` in apps/island/clock_styles.h.
 */

/** The time in the words the island uses, from Windows' own region settings. */
export interface IslandTime {
  time: string;
  day: string;
  weekday: string;
  /** The first day of the week; 0 is Monday. */
  firstDay: number;
}

export interface FaceTime {
  shown: string;
  hour: string;
  minute: string;
  day: string;
  weekday: string;
  firstDay: number;
  at: Date;
}

export interface PillLook {
  /** `#rrggbb` */
  pill: string;
  ink: string;
}

const MAIN = '"Segoe UI Variable Display", "Segoe UI", Inter, system-ui, sans-serif';
const NARROW = '"Bahnschrift SemiBold Condensed", Bahnschrift, "Segoe UI", Inter, sans-serif';
const SCRIPT = '"Segoe Script", cursive';

/** How far the baseline sits under the middle: of the digits, and of a line of text. */
const DIGITS = 0.355;
const LINE = 0.4;

export const PILL_HEIGHT = 36;

function split(clock: IslandTime | null, at: Date): FaceTime {
  const shown = clock?.time ?? at.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const digits = shown.match(/\d+/g) ?? [];
  return {
    shown,
    hour: digits[0] ?? String(at.getHours()),
    minute: (digits[1] ?? String(at.getMinutes())).padStart(2, "0"),
    day: clock?.day ?? at.toLocaleDateString([], { weekday: "short" }).toUpperCase(),
    weekday: clock?.weekday ?? at.toLocaleDateString([], { weekday: "long" }),
    firstDay: clock?.firstDay ?? 6,
    at,
  };
}

/** The time now. One reading for a whole page of previews. */
export function useFaceTime(): FaceTime {
  const [time, setTime] = useState(() => split(null, new Date()));
  useEffect(() => {
    let alive = true;
    const read = () => {
      invoke<IslandTime>("island_time")
        .catch(() => null)
        .then((clock) => {
          if (!alive) return;
          const next = split(clock, new Date());
          setTime((current) => (current.shown === next.shown && current.at.getMinutes() === next.at.getMinutes() ? current : next));
        });
    };
    read();
    const timer = window.setInterval(read, 5000);
    const stop = whileInBackground(read);
    return () => { alive = false; window.clearInterval(timer); stop(); };
  }, []);
  return time;
}

let pen: CanvasRenderingContext2D | null = null;
const widths = new Map<string, number>();

function measure(text: string, size: number, weight: number, family = MAIN): number {
  const key = `${weight} ${size} ${family} ${text}`;
  const known = widths.get(key);
  if (known !== undefined) return known;
  pen ??= document.createElement("canvas").getContext("2d");
  if (!pen) return text.length * size * 0.56;
  pen.font = `${weight} ${size}px ${family}`;
  const width = pen.measureText(text).width;
  widths.set(key, width);
  return width;
}

interface WordProps {
  x: number;
  /** The middle of the text. */
  y: number;
  size: number;
  weight?: number;
  family?: string;
  fill: string;
  opacity?: number;
  anchor?: "start" | "middle" | "end";
  /** Centre the digits themselves, not the line they stand on. */
  digits?: boolean;
  children: string;
}

function Word({ x, y, size, weight = 600, family = MAIN, fill, opacity, anchor = "middle", digits, children }: WordProps) {
  return (
    <text x={x} y={y + size * (digits ? DIGITS : LINE)} fontFamily={family} fontSize={size} fontWeight={weight}
      fill={fill} fillOpacity={opacity} textAnchor={anchor}>{children}</text>
  );
}

const isLight = (colour: string) => {
  const value = Number.parseInt(colour.slice(1), 16);
  return 0.299 * (value >> 16) + 0.587 * ((value >> 8) & 255) + 0.114 * (value & 255) > 140;
};

const DOTS = ["111101101101111", "010110010010111", "111001111100111", "111001111001111", "101101111001001",
  "111100111001111", "111100111101111", "111001001001001", "111101111101111", "111101111001111"];

const FLIP = { gap: 3, height: 25, radius: 5 };
const flipWidth = () => measure("00", 17, 600) + 7.5;

/** The width of what each style draws. */
function contentWidth(style: number, t: FaceTime): number {
  const time = `${t.hour}:00`;
  switch (style) {
    case 1: return measure(t.hour.padStart(2, "0"), 25, 700) + 4 + Math.max(measure("00", 12.5, 700), measure(t.day, 8.5, 400));
    case 2: return 17 + measure(time, 22, 600, NARROW);
    case 3: return 2 + Math.max(measure("00", 34, 700), measure(t.weekday, 9.5, 400, SCRIPT), measure("00:00", 15, 600));
    case 4: return 30 + measure(time, 13.5, 600);
    case 5: return Math.max(48, measure(t.shown, 10.5, 600));
    case 6: return ((t.hour.length + 2) * 4 + 1) * 4.2;
    case 7: return flipWidth() * 2 + FLIP.gap;
    case 8: return Math.max(47, measure(time, 16, 600));
    case 9: return measure(time, 21, 700);
    case 10: return measure(t.hour, 24, 700) + 3 + measure("00", 24, 700);
    case 11: return Math.max(50, measure(time, 15, 600));
    case 12: return measure(t.hour, 22, 300) + 10 + measure("00", 22, 700);
    default: return measure(t.shown, 13, 600);
  }
}

export const pillWidth = (style: number, t: FaceTime) => Math.max(72, Math.ceil(contentWidth(style, t)) + 28);

interface FaceProps { style: number; time: FaceTime; ink: string; motion?: Motion }

/** Hover motion of a clock preview: seconds of animation so far, and the real clock. */
interface Motion { t: number; seconds: number; ms: number }

/** Seconds of animation while "moving", 0 otherwise (and with reduced motion). */
function useMotion(moving: boolean): number {
  const [t, setT] = useState(0);
  useEffect(() => {
    if (!moving || window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setT(0);
      return;
    }
    let frame = 0;
    const start = performance.now();
    const step = (now: number) => {
      setT((now - start) / 1000);
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [moving]);
  return t;
}

/** A value that glides to its target, so numbers rolling over move instead of jumping. */
function useGlide(target: number, on: boolean): number {
  const [value, setValue] = useState(target);
  const current = useRef(target);
  useEffect(() => {
    if (!on) {
      current.current = target;
      setValue(target);
      return;
    }
    let frame = 0, last = performance.now();
    const step = (now: number) => {
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      current.current += (target - current.current) * (1 - Math.exp(-dt * 7));
      if (Math.abs(target - current.current) < 0.002) current.current = target;
      setValue(current.current);
      if (current.current !== target) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [target, on]);
  return on ? value : target;
}

/** What the style draws, from x = 0, around y = 0. */
function Face({ style, time: t, ink, motion }: FaceProps): ReactNode {
  const id = useId();
  const dark = isLight(ink);
  const pick = (onDark: string, onLight: string) => (dark ? onDark : onLight);
  const glideSun = useGlide(motion && style === 5 ? ((motion.seconds + motion.t) % 60) / 60 : 0, motion !== undefined && style === 5);
  const w = contentWidth(style, t);
  const mid = w / 2;
  const two = t.hour.padStart(2, "0");
  const time = `${t.hour}:${t.minute}`;
  const hours = t.at.getHours(), minutes = t.at.getMinutes();
  // Called for every style, so the hook order never changes.
  const glideRing = useGlide(motion && style === 4 ? ((motion.seconds + motion.t) % 60) / 60 : minutes / 60, motion !== undefined && style === 4);
  const ringPart = motion && style === 4 ? glideRing : minutes / 60;
  const word = { fill: ink } as const;
  const live = motion !== undefined;
  // Seconds run on while hovered: the real ones plus the time since.
  const secs = live ? (motion.seconds + motion.t) % 60 : 0;
  const wave = live ? 0.5 + 0.5 * Math.sin(motion.t * Math.PI * 1.6) : 1;

  switch (style) {
    case 1: {
      const x = measure(two, 25, 700) + 4;
      return <>
        <Word {...word} x={0} y={0} size={25} weight={700} anchor="start">{two}</Word>
        <Word {...word} x={x} y={-4.7} size={12.5} weight={700} anchor="start">{t.minute}</Word>
        {live ? <text x={x + measure(t.minute, 12.5, 700) + 3} y={-4.7 + 8.5 * LINE} fontFamily={MAIN} fontSize={8.5} fontWeight={600} fill={ink} fillOpacity={0.35 + 0.45 * wave}>{String(Math.floor(secs)).padStart(2, "0")}</text> : null}
        <Word {...word} x={x} y={7.6} size={8.5} weight={400} anchor="start" opacity={0.6}>{t.day}</Word>
      </>;
    }
    case 2:
      return <>
        <linearGradient id={id} gradientUnits="userSpaceOnUse" x1={-12} y1={0} x2={12} y2={0}>
          <stop stopColor={pick("#5ec8ff", "#0b7fc4")} /><stop offset={1} stopColor={pick("#d77cff", "#9a3fd0")} />
        </linearGradient>
        <g transform={`translate(6.5 ${live ? 2.5 * Math.sin(motion.t * 2.2) : 0}) rotate(-90)`}><Word x={0} y={0} size={9} weight={700} fill={`url(#${id})`}>{t.day}</Word></g>
        <Word {...word} x={17} y={0} size={22} family={NARROW} anchor="start" digits>{time}</Word>
      </>;
    case 3:
      return <>
        <Word {...word} x={mid} y={0} size={34} weight={700} opacity={live ? 0.14 + 0.22 * wave : 0.24} digits>{String(t.at.getDate())}</Word>
        <Word x={mid} y={-7.5} size={9.5} weight={400} family={SCRIPT} fill={pick("#f2b231", "#a86a00")}>{t.weekday}</Word>
        <Word {...word} x={mid} y={5.5} size={15}>{`${two}:${t.minute}`}</Word>
      </>;
    case 4: {
      const round = 2 * Math.PI * 11;
      const hand = (length: number, turn: number) => ({
        x1: 12, y1: 0, x2: 12 + length * Math.sin(turn * 2 * Math.PI), y2: -length * Math.cos(turn * 2 * Math.PI),
      });
      return <>
        <g fill="none" strokeWidth={11 * 0.17}>
          <circle cx={12} cy={0} r={11} stroke={ink} strokeOpacity={0.16} />
          <circle cx={12} cy={0} r={11} stroke="#ffb457" strokeLinecap="round" transform="rotate(-90 12 0)"
            strokeDasharray={`${Math.max(0.01, ringPart * round)} ${round}`} />
        </g>
        <g stroke={ink} strokeLinecap="round">
          <line {...hand(11 * 0.42, ((hours % 12) + minutes / 60) / 12)} strokeWidth={1.6} />
          <line {...hand(11 * 0.66, minutes / 60)} strokeWidth={1.05} strokeOpacity={0.85} />
          {live ? <line {...hand(11 * 0.8, secs / 60)} strokeWidth={0.8} stroke={pick("#ffb457", "#d9741a")} /> : null}
        </g>
        <Word {...word} x={30} y={0} size={13.5} anchor="start">{time}</Word>
      </>;
    }
    case 5: {
      const day = hours >= 6 && hours < 18;
      const along = Math.PI * (1 - (((hours + 18) % 12) + (minutes + (live ? glideSun : 0)) / 60) / 12);
      const bx = mid + 22 * Math.cos(along), by = -1 - 11 * Math.sin(along);
      const body = 2.8;
      return <>
        <path d={`M${mid - 22} -1 A22 11 0 0 1 ${mid + 22} -1`} fill="none" stroke={ink} strokeOpacity={0.55} strokeWidth={1.4}
          strokeLinecap="round" strokeDasharray="0 3.4" />
        {day ? <>
          <circle cx={bx} cy={by} r={body * 1.7} fill={pick("#ffc861", "#f0a020")} fillOpacity={0.22} />
          <circle cx={bx} cy={by} r={body} fill={pick("#ffc861", "#f0a020")} />
        </> : <>
          <mask id={id}><rect x={bx - 6} y={by - 6} width={12} height={12} fill="#fff" />
            <circle cx={bx + body * 0.75} cy={by - body * 0.5} r={body} fill="#000" /></mask>
          <circle cx={bx} cy={by} r={body * 1.15} fill={pick("#cfd8ff", "#5a6ac0")} mask={`url(#${id})`} />
        </>}
        <Word {...word} x={mid} y={8} size={10.5}>{t.shown}</Word>
      </>;
    }
    case 6: {
      const dots: ReactNode[] = [];
      const lit = pick("#ff5a4f", "#e03a30");
      const dot = (column: number, row: number, on: boolean) => dots.push(
        <circle key={`${column} ${row}`} cx={2.1 + column * 4.2} cy={-8.4 + row * 4.2} r={1.6} fill={lit} fillOpacity={on ? 1 : 0.14} />);
      let column = 0;
      for (const sign of time) {
        if (sign === ":") {
          const on = !live || secs % 1 < 0.6;
          dot(column, 1, on); dot(column, 3, on);
          column += 2;
          continue;
        }
        const map = DOTS[Number(sign)] ?? "";
        for (let i = 0; i < 15; i++) dot(column + (i % 3), Math.floor(i / 3), map[i] === "1");
        column += 4;
      }
      return dots;
    }
    case 7: {
      const card = flipWidth(), { gap, height, radius } = FLIP;
      return <>
        <linearGradient id={`${id}b`} x1={0} y1={0} x2={0} y2={1}>
          <stop stopColor={ink} stopOpacity={dark ? 0.25 : 0.07} /><stop offset={1} stopColor={ink} stopOpacity={dark ? 0.15 : 0.12} />
        </linearGradient>
        <linearGradient id={`${id}t`} x1={0} y1={0} x2={0} y2={1}>
          <stop stopColor="#fff" stopOpacity={dark ? 0.02 : 0.5} /><stop offset={1} stopColor="#fff" stopOpacity={dark ? 0.07 : 0.1} />
        </linearGradient>
        {[two, t.minute].map((digits, index) => {
          const x = index * (card + gap), top = -height / 2;
          // Hovering: the minute card flips over every two seconds.
          const phase = live && index === 1 ? (motion.t % 2) / 0.45 : 2;
          const flip = phase < 1 ? Math.cos(phase * Math.PI) : 1;
          const shownDigits = phase < 0.5 ? String((Number(digits) + 1) % 60).padStart(2, "0") : digits;
          return (
            <g key={index}>
              <rect x={x} y={top} width={card} height={height} rx={radius} fill={`url(#${id}b)`} />
              <path d={`M${x} 0 V${top + radius} a${radius} ${radius} 0 0 1 ${radius} ${-radius} H${x + card - radius} a${radius} ${radius} 0 0 1 ${radius} ${radius} V0Z`} fill={`url(#${id}t)`} />
              <g transform={`translate(${x + card / 2} 0) scale(1 ${Math.max(0.04, Math.abs(flip))}) translate(${-(x + card / 2)} 0)`}>
                <Word {...word} x={x + card / 2} y={0} size={17} digits>{shownDigits}</Word>
              </g>
              <rect x={x} y={-0.45} width={card} height={0.9} fill={dark ? "#000" : "#fff"} fillOpacity={dark ? 0.62 : 0.85} />
            </g>
          );
        })}
      </>;
    }
    case 8: {
      const today = (t.at.getDay() + 6 - t.firstDay + 7) % 7;
      let x = mid - 21.5;
      return <>
        <Word {...word} x={mid} y={-3.5} size={16} digits>{time}</Word>
        {Array.from({ length: 7 }, (_, day) => {
          const now = day === today, width = now ? 7.6 : 3;
          const left = x - width / 2;
          x += now || day + 1 === today ? 8.5 : 6.5;
          const tall = now && live ? 3 + 1.6 * wave : 3;
          return <rect key={day} x={left} y={9.5 - tall / 2} width={width} height={tall} rx={1.5}
            fill={now ? pick("#ff8a66", "#d9432a") : ink} fillOpacity={now ? 1 : day < today ? 0.5 : 0.24} />;
        })}
      </>;
    }
    case 9: {
      const part = hours >= 5 && hours < 9 ? 0 : hours >= 9 && hours < 17 ? 1 : hours >= 17 && hours < 20 ? 2 : 3;
      const sky = (dark
        ? [["#ff9aa2", "#ffb27a", "#ffdf91"], ["#62b6ff", "#74dcf2", "#a6f0d0"], ["#ffa06b", "#ff7fae", "#b48bff"], ["#8fa5ff", "#b9a0ff", "#7fe3ea"]]
        : [["#d63f63", "#db5f2c", "#b87400"], ["#1763cf", "#0a84b0", "#0b8a69"], ["#d4541c", "#c8327c", "#7440d6"], ["#3b4fd0", "#7544c8", "#0c8292"]])[part] ?? [];
      return <>
        <linearGradient id={id} gradientUnits="userSpaceOnUse" x1={0} y1={-8} x2={w} y2={8}
          gradientTransform={live ? `translate(${(w * 0.5 * Math.sin(motion.t * 1.1)).toFixed(2)} 0)` : undefined}>
          {sky.map((colour, index) => <stop key={colour} offset={index / 2} stopColor={colour} />)}
        </linearGradient>
        <Word x={mid} y={0} size={21} weight={700} fill={`url(#${id})`} digits>{time}</Word>
      </>;
    }
    case 10:
      return <>
        <text x={0} y={24 * DIGITS} fontFamily={MAIN} fontSize={24} fontWeight={700} fill="none" stroke={ink} strokeWidth={1.15}
          strokeOpacity={0.92} strokeLinejoin="round">{t.hour}</text>
        {live ? <text x={0} y={24 * DIGITS} fontFamily={MAIN} fontSize={24} fontWeight={700} fill="none" stroke={pick("#ffffff", "#1d1d1f")} strokeWidth={1.6}
          strokeLinejoin="round" pathLength={100} strokeDasharray="14 86" strokeDashoffset={-((motion.t * 40) % 100)} strokeOpacity={0.9}>{t.hour}</text> : null}
        <Word {...word} x={w} y={0} size={24} weight={700} anchor="end" digits>{t.minute}</Word>
      </>;
    case 11: {
      const ticks: ReactNode[] = [];
      // Hovering: the ruler slides with the seconds.
      const shift = live ? secs : 0;
      for (let m = minutes - 9; m <= minutes + 26; m++) {
        const x = (m - minutes - shift) * 3.4;
        const near = Math.max(0, 1 - Math.abs(x) / 24);
        if (near === 0) continue;
        const long = m % 5 === 0;
        ticks.push(<line key={m} x1={mid + x} x2={mid + x} y1={5} y2={5 + 6 * (long ? 0.8 : 0.45)} stroke={ink}
          strokeWidth={long ? 0.8 : 0.6} strokeOpacity={(long ? 0.75 : 0.32) * Math.min(1, near * 1.8)} />);
      }
      return <>
        <Word {...word} x={mid} y={-5} size={15} digits>{time}</Word>
        {ticks}
        <rect x={mid - 0.8} y={3.5} width={1.6} height={8.3} rx={0.8} fill={pick("#ff8a66", "#d9432a")} />
      </>;
    }
    case 12:
      return <>
        <linearGradient id={id} gradientUnits="userSpaceOnUse" x1={0} y1={-8} x2={0} y2={8}>
          <stop stopColor={pick("#7be0c8", "#0d9f86")} /><stop offset={1} stopColor={pick("#6aa8ff", "#2464d8")} />
        </linearGradient>
        <Word {...word} x={0} y={0} size={22} weight={300} anchor="start" digits>{t.hour}</Word>
        <rect x={measure(t.hour, 22, 300) + 4} y={-8 + (live ? 2 * Math.sin(motion.t * 2.4) : 0)} width={2} height={16} rx={1} fill={`url(#${id})`} fillOpacity={live ? 0.55 + 0.45 * wave : 1} />
        <Word {...word} x={w} y={0} size={22} weight={700} anchor="end" digits>{t.minute}</Word>
      </>;
    default: {
      if (!live || !t.shown.includes(":")) return <Word {...word} x={0} y={0} size={13} anchor="start">{t.shown}</Word>;
      // The colon breathes, and the seconds tick by beside the time.
      const [h = "", rest = ""] = t.shown.split(":");
      const m = rest.slice(0, 2), tail = rest.slice(2);
      const hw = measure(h, 13, 600), cw = measure(":", 13, 600), mw = measure(m + tail, 13, 600);
      const sw = measure("00", 8.5, 600);
      const total = hw + cw + mw + 4 + sw, x0 = -total / 2;
      return <>
        <Word {...word} x={x0} y={0} size={13} anchor="start" digits>{h}</Word>
        <Word {...word} x={x0 + hw} y={0} size={13} anchor="start" digits opacity={0.25 + 0.75 * wave}>:</Word>
        <Word {...word} x={x0 + hw + cw} y={0} size={13} anchor="start" digits>{m + tail}</Word>
        <Word {...word} x={x0 + hw + cw + mw + 4} y={3.2} size={8.5} anchor="start" digits opacity={0.6}>{String(Math.floor(secs)).padStart(2, "0")}</Word>
      </>;
    }
  }
}

interface ClockPillProps extends PillLook {
  style: number;
  time: FaceTime;
  /** 1 is the island at 100 %. */
  scale?: number;
  /** Comes to life: the gallery passes this while the card is pointed at or focused. */
  moving?: boolean;
}

/** The island as it rests on the screen, with this clock style. */
export function ClockPill({ style, time, pill, ink, scale = 1, moving = false }: ClockPillProps) {
  const t = useMotion(moving);
  const motion = moving && t > 0 ? { t, seconds: time.at.getSeconds(), ms: time.at.getMilliseconds() } : undefined;
  const width = pillWidth(style, time);
  return (
    <svg className="clock-pill" width={width * scale} height={PILL_HEIGHT * scale} viewBox={`0 0 ${width} ${PILL_HEIGHT}`} aria-hidden="true">
      <rect x={0.5} y={0.5} width={width - 1} height={PILL_HEIGHT - 1} rx={PILL_HEIGHT / 2 - 0.5} fill={pill}
        stroke={ink} strokeOpacity={isLight(ink) ? 0.17 : 0.12} />
      <g transform={`translate(${(width - contentWidth(style, time)) / 2} ${PILL_HEIGHT / 2})`}>
        <Face style={style} time={time} ink={ink} motion={motion} />
      </g>
    </svg>
  );
}
