/** Visual pickers: a Fluent flyout list and picture tiles, instead of the
 * browser's plain lists and text-only choices. */

import { type KeyboardEvent, type ReactNode, useEffect, useId, useLayoutEffect, useRef, useState } from "react";

export interface Choice<T extends string> {
  value: T;
  label: string;
  art?: ReactNode;
}

interface DropdownProps<T extends string> {
  label: string;
  value: T;
  options: readonly Choice<T>[];
  /** Tiles per row in the opened list; 1 is a plain list. */
  columns?: number;
  onChange: (value: T) => void;
}

export function Dropdown<T extends string>({ label, value, options, columns = 1, onChange }: DropdownProps<T>) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const flyout = useRef<HTMLDivElement>(null);
  const current = options.find((option) => option.value === value);

  const close = () => {
    button.current?.focus();
    const list = flyout.current;
    if (!list?.animate || window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setOpen(false);
      return;
    }
    list.style.pointerEvents = "none";
    list.animate([{ opacity: 1, transform: "none" }, { opacity: 0, transform: "translateY(-4px) scale(.97)" }], { duration: 130, easing: "ease-in", fill: "forwards" })
      .onfinish = () => setOpen(false);
  };

  // Under the button, or above it when there is not enough room; never off
  // the window.
  useLayoutEffect(() => {
    const list = flyout.current;
    const anchor = button.current?.getBoundingClientRect();
    if (!open || !list || !anchor) return;
    const width = Math.max(list.offsetWidth, anchor.width);
    const height = Math.min(list.scrollHeight + 2, window.innerHeight - 16);
    const below = anchor.bottom + 4;
    const top = below + height <= window.innerHeight - 8 ? below : Math.max(8, anchor.top - 4 - height);
    list.style.width = `${width}px`;
    list.style.maxHeight = `${height}px`;
    list.style.top = `${top}px`;
    list.style.left = `${Math.max(8, Math.min(anchor.right - width, window.innerWidth - width - 8))}px`;
    (list.querySelector<HTMLElement>('[aria-selected="true"]') ?? list.querySelector<HTMLElement>('[role="option"]'))?.focus();
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const outside = (event: Event) => {
      const target = event.target as Node;
      if (!flyout.current?.contains(target) && !button.current?.contains(target)) setOpen(false);
    };
    const resized = () => setOpen(false);
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("scroll", outside, true);
    window.addEventListener("resize", resized);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("scroll", outside, true);
      window.removeEventListener("resize", resized);
    };
  }, [open]);

  const keys = (event: KeyboardEvent) => {
    const items = Array.from(flyout.current?.querySelectorAll<HTMLElement>('[role="option"]') ?? []);
    const at = items.indexOf(document.activeElement as HTMLElement);
    const step: Record<string, number> = { ArrowDown: columns, ArrowUp: -columns, ArrowRight: 1, ArrowLeft: -1 };
    if (event.key === "Escape" || event.key === "Tab") {
      event.preventDefault();
      event.stopPropagation();
      close();
    } else if (event.key in step) {
      event.preventDefault();
      items[Math.max(0, Math.min(items.length - 1, at + step[event.key]))]?.focus();
    } else if (event.key === "Home" || event.key === "End") {
      event.preventDefault();
      items[event.key === "Home" ? 0 : items.length - 1]?.focus();
    }
  };

  return (
    <>
      <button
        ref={button}
        type="button"
        className="dropdown"
        aria-label={label}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {current?.art}
        <span>{current?.label ?? "Custom"}</span>
        <svg className="dropdown-chevron" viewBox="0 0 12 12" aria-hidden="true"><path d="M2.5 4.5 6 8l3.5-3.5" /></svg>
      </button>
      {open ? (
        <div
          ref={flyout}
          className="flyout"
          role="listbox"
          aria-label={label}
          data-columns={columns}
          style={{ gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`, width: columns > 1 ? columns * 124 : undefined }}
          onKeyDown={keys}
        >
          {options.map((option) => (
            <button
              key={option.value}
              type="button"
              role="option"
              className="flyout-item"
              aria-selected={option.value === value}
              onClick={() => {
                onChange(option.value);
                close();
              }}
            >
              {option.art}
              <span>{option.label}</span>
            </button>
          ))}
        </div>
      ) : null}
    </>
  );
}

/** Radio choices drawn as picture cards. */
export function Tiles<T extends string>({ label, value, options, onChange }: Omit<DropdownProps<T>, "columns">) {
  return (
    <div className="tiles" role="radiogroup" aria-label={label}>
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          role="radio"
          className="tile"
          aria-checked={option.value === value}
          onClick={() => onChange(option.value)}
        >
          {option.art}
          <span className="tile-name">
            <i aria-hidden="true" />
            {option.label}
          </span>
        </button>
      ))}
    </div>
  );
}

/** The picture inside every screen: an original soft wallpaper on a slim bezel. */
function Screen({ className, children }: { className: string; children: ReactNode }) {
  const id = useId().replace(/:/g, "");
  return (
    <svg className={`screen-art ${className}`} viewBox="0 0 160 100" aria-hidden="true">
      <defs>
        <linearGradient id={`${id}w`} x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#14245c" />
          <stop offset="0.55" stopColor="#2457c5" />
          <stop offset="1" stopColor="#8a63d2" />
        </linearGradient>
        <radialGradient id={`${id}a`}>
          <stop offset="0" stopColor="#6fe3ff" stopOpacity="0.85" />
          <stop offset="1" stopColor="#6fe3ff" stopOpacity="0" />
        </radialGradient>
        <radialGradient id={`${id}b`}>
          <stop offset="0" stopColor="#ff8fc7" stopOpacity="0.75" />
          <stop offset="1" stopColor="#ff8fc7" stopOpacity="0" />
        </radialGradient>
        <clipPath id={`${id}c`}><rect x="3" y="3" width="154" height="94" rx="7" /></clipPath>
      </defs>
      <rect width="160" height="100" rx="10" fill="#15171c" />
      <g clipPath={`url(#${id}c)`}>
        <rect width="160" height="100" fill={`url(#${id}w)`} />
        <ellipse cx="52" cy="76" rx="70" ry="48" fill={`url(#${id}a)`} />
        <ellipse cx="124" cy="24" rx="62" ry="46" fill={`url(#${id}b)`} />
        <path d="M3 3H118L3 62Z" fill="#fff" opacity="0.06" />
      </g>
      {children}
    </svg>
  );
}

/** A small screen with the Dynamic Island where the position puts it. */
export function IslandScreen({ at }: { at: string }) {
  const [edge, side] = at.split("-");
  const x = side === "left" ? 10 : side === "right" ? 90 : 50;
  const y = edge === "top" ? 9 : 75;
  return (
    <Screen className="island-art">
      <rect x={x} y={y + 2} width="60" height="17" rx="8.5" fill="#000" opacity="0.3" />
      <rect x={x} y={y} width="60" height="17" rx="8.5" fill="#08090b" stroke="#fff" strokeOpacity="0.18" />
      <circle cx={x + 10} cy={y + 8.5} r="4.5" fill="#ff5c93" />
      <rect x={x + 19} y={y + 6.5} width="17" height="4" rx="2" fill="#fff" opacity="0.85" />
      {[0, 1, 2].map((i) => (
        <rect key={i} x={x + 43 + i * 4} y={y + 6 - (i === 1 ? 1.5 : 0)} width="2" height={i === 1 ? 8 : 5} rx="1" fill="#4cd964" />
      ))}
    </Screen>
  );
}

const APP_COLORS = ["#2f9bf4", "#ffb11f", "#22c1a6", "#f0506e", "#8e67f0"];

/** A small screen with a frosted dock full of app icons along one edge. */
export function DockScreen({ edge }: { edge: "bottom" | "top" | "left" | "right" }) {
  const flat = edge === "bottom" || edge === "top";
  const box = flat
    ? { x: 33, y: edge === "bottom" ? 73 : 9, width: 94, height: 20 }
    : { x: edge === "left" ? 9 : 131, y: 7, width: 20, height: 86 };
  return (
    <Screen className="dock-art">
      <rect x="47" y="31" width="66" height="38" rx="5" fill="#fff" opacity="0.13" />
      <rect x="53" y="37" width="26" height="4" rx="2" fill="#fff" opacity="0.35" />
      <rect x={box.x} y={box.y + 2.5} width={box.width} height={box.height} rx="7" fill="#000" opacity="0.28" />
      <rect {...box} rx="7" fill="#fff" fillOpacity="0.3" stroke="#fff" strokeOpacity="0.55" />
      {APP_COLORS.map((color, i) => {
        const x = flat ? box.x + 5 + i * 17.5 : box.x + 3;
        const y = flat ? box.y + 3 : box.y + 4 + i * 16;
        return (
          <g key={color}>
            <rect x={x} y={y} width="14" height="14" rx="4" fill={color} />
            <rect x={x} y={y} width="14" height="7" rx="4" fill="#fff" opacity="0.22" />
            <rect x={x + 4} y={y + 5} width="6" height="5" rx="1.5" fill="#fff" opacity="0.92" />
          </g>
        );
      })}
    </Screen>
  );
}

/** A small desktop showing what a "Show on screen" choice puts there. */
export function ModeScreen({ mode }: { mode: "both" | "dock" | "island" | "windows" }) {
  const dock = mode === "both" || mode === "dock";
  const island = mode === "both" || mode === "island";
  return (
    <Screen className="dock-art mode-art">
      {island ? (
        <>
          <rect x="50" y="9" width="60" height="17" rx="8.5" fill="#08090b" stroke="#fff" strokeOpacity="0.2" />
          <circle cx="60" cy="17.5" r="4.5" fill="#ff5c93" />
          <rect x="69" y="15.5" width="17" height="4" rx="2" fill="#fff" opacity="0.85" />
          {[0, 1, 2].map((i) => (
            <rect key={i} x={93 + i * 4} y={i === 1 ? 13.5 : 15} width="2" height={i === 1 ? 8 : 5} rx="1" fill="#4cd964" />
          ))}
        </>
      ) : null}
      {dock ? (
        <>
          <rect x="33" y="75.5" width="94" height="20" rx="7" fill="#000" opacity="0.28" />
          <rect x="33" y="73" width="94" height="20" rx="7" fill="#fff" fillOpacity="0.3" stroke="#fff" strokeOpacity="0.55" />
          {APP_COLORS.map((color, i) => (
            <g key={color}>
              <rect x={38 + i * 17.5} y="76" width="14" height="14" rx="4" fill={color} />
              <rect x={38 + i * 17.5} y="76" width="14" height="7" rx="4" fill="#fff" opacity="0.22" />
            </g>
          ))}
        </>
      ) : null}
      {mode === "windows" ? (
        <>
          <rect x="3" y="80" width="154" height="17" fill="#f4f6fb" opacity="0.94" />
          <g fill="#0a78d4">
            <rect x="55" y="84" width="4" height="4" rx="0.6" /><rect x="60" y="84" width="4" height="4" rx="0.6" />
            <rect x="55" y="89" width="4" height="4" rx="0.6" /><rect x="60" y="89" width="4" height="4" rx="0.6" />
          </g>
          {APP_COLORS.slice(1).map((color, i) => (
            <rect key={color} x={70 + i * 12} y="84" width="9" height="9" rx="2.5" fill={color} />
          ))}
          <rect x="134" y="86.5" width="17" height="4" rx="2" fill="#6b7280" opacity="0.6" />
        </>
      ) : null}
    </Screen>
  );
}

/** A small Settings window in the light look, the dark look, or half of each. */
export function WindowArt({ look }: { look: "light" | "dark" | "system" }) {
  const window = (dark: boolean) => (
    <>
      <rect width="112" height="70" rx="7" fill={dark ? "#202020" : "#f3f3f3"} />
      <rect x="34" y="13" width="72" height="51" rx="4" fill={dark ? "#2b2b2b" : "#fdfdfd"} />
      {[0, 1, 2, 3].map((i) => (
        <rect key={i} x="6" y={16 + i * 9} width="22" height="4" rx="2" fill={dark ? "#4a4a4a" : "#d9d9d9"} />
      ))}
      {[0, 1, 2].map((i) => (
        <g key={i}>
          <rect x="40" y={19 + i * 14} width="60" height="11" rx="2.5" fill={dark ? "#383838" : "#f0f0f0"} />
          <rect x="44" y={22 + i * 14} width="5" height="5" rx="1.5" fill={["#2f9bf4", "#22c1a6", "#8e67f0"][i]} />
          <rect x="88" y={22.5 + i * 14} width="9" height="4" rx="2" fill={dark ? "#60cdff" : "#0067c0"} />
        </g>
      ))}
      <rect x="6" y="5" width="30" height="3.5" rx="1.75" fill={dark ? "#777" : "#9a9a9a"} />
      {[0, 1, 2].map((i) => (
        <circle key={i} cx={90 + i * 7} cy="6.5" r="1.6" fill={dark ? "#777" : "#9a9a9a"} />
      ))}
    </>
  );
  return (
    <svg className="window-art" viewBox="0 0 112 70" aria-hidden="true">
      {window(look === "dark")}
      {look === "system" ? (
        <svg x="56" width="56" height="70" viewBox="56 0 56 70">{window(true)}</svg>
      ) : null}
    </svg>
  );
}

/** A round sample of a dock colour. */
export function Swatch({ color }: { color: string }) {
  return <span className="swatch" style={{ background: color }} aria-hidden="true" />;
}
