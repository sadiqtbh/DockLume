import { type ReactNode, createContext, useContext } from "react";
import type { Config } from "./config";
import { Icon } from "./layered-icons";
import { iconFor } from "./row-icons";

/** Factory defaults, for the per-setting "Default" buttons. Null until loaded. */
export const DefaultsContext = createContext<Config | null>(null);
export const useDefaults = () => useContext(DefaultsContext);

interface CardProps {
  /** Heading above the group, as macOS System Settings labels its groups. */
  title?: string;
  children: ReactNode;
}

export function Card({ title, children }: CardProps) {
  if (!title) return <section className="card">{children}</section>;
  return (
    <section className="card-group" aria-label={title}>
      <h2 className="card-title">{title}</h2>
      <div className="card">{children}</div>
    </section>
  );
}

interface RowProps {
  label: string;
  hint?: string;
  children: ReactNode;
}

export function Row({ label, hint, children }: RowProps) {
  return (
    <div className="row">
      <Icon className="row-icon" name={iconFor(label)} size={28} />
      <div className="row-text">
        <span className="row-label">{label}</span>
        {hint ? <span className="row-hint">{hint}</span> : null}
      </div>
      <div className="row-control">{children}</div>
    </div>
  );
}

interface SubRowProps extends RowProps {
  /** Whether the option it depends on is on; the row folds away while it is off. */
  open: boolean;
}

/**
 * An option that only makes sense while the row above it is on. It stays
 * mounted so it can fold open and shut, and is `inert` while folded so the
 * keyboard and screen readers skip it.
 */
export function SubRow({ open, ...row }: SubRowProps) {
  return (
    <div className="row-sub" data-open={open} inert={!open}>
      <div className="row-sub-clip">
        <Row {...row} />
      </div>
    </div>
  );
}

interface ToggleProps {
  checked: boolean;
  label: string;
  onChange: (checked: boolean) => void;
}

export function Toggle({ checked, label, onChange }: ToggleProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      className="toggle"
      onClick={() => onChange(!checked)}
    >
      <span className="toggle-knob" />
    </button>
  );
}

interface SliderProps {
  value: number;
  min: number;
  max: number;
  label: string;
  before?: string;
  after?: string;
  disabled?: boolean;
  /** The factory value: marked on the track, with a button to go back to it. */
  defaultValue?: number;
  step?: number;
  /** What the number counts, written after it: %, px or s. */
  unit?: "%" | "px" | "s";
  /** Without the number, where it is already shown beside the slider. */
  bare?: boolean;
  onChange: (value: number) => void;
}

export function Slider({ value, min, max, label, before, after, disabled, defaultValue, step, unit, bare, onChange }: SliderProps) {
  const shown = (number: number) => (unit === "%" ? `${number}%` : unit ? `${number} ${unit}` : String(number));
  const span = max - min || 1;
  const filled = ((value - min) / span) * 100;
  const hasDefault = defaultValue !== undefined && defaultValue >= min && defaultValue <= max;
  const changed = hasDefault && value !== defaultValue;
  return (
    <div className="slider">
      {before ? <span className="slider-edge">{before}</span> : null}
      <span className="slider-track">
        <input
          type="range"
          aria-label={label}
          min={min}
          max={max}
          step={step}
          value={value}
          aria-valuetext={shown(value)}
          disabled={disabled}
          style={{ "--filled": `${filled}%` } as React.CSSProperties}
          onChange={(event) => onChange(Number(event.target.value))}
        />
        {hasDefault ? (
          <span
            className="slider-default-mark"
            aria-hidden="true"
            title={`Default: ${shown(defaultValue)}`}
            style={{ "--at": `${((defaultValue - min) / span) * 100}%` } as React.CSSProperties}
          />
        ) : null}
      </span>
      {after ? <span className="slider-edge">{after}</span> : null}
      {bare ? null : <output aria-label={`${label} value`}>{shown(value)}</output>}
      {defaultValue !== undefined ? (
        <button
          type="button"
          className="slider-reset"
          data-shown={changed}
          disabled={!changed || disabled}
          aria-label={`Set ${label} back to its default (${shown(defaultValue)})`}
          title={`Default (${shown(defaultValue)})`}
          onClick={() => onChange(defaultValue)}
        >
          ↺
        </button>
      ) : null}
    </div>
  );
}

interface SegmentedProps<T extends string> {
  value: T;
  label: string;
  options: readonly { value: T; label: string }[];
  onChange: (value: T) => void;
}

export function Segmented<T extends string>({ value, label, options, onChange }: SegmentedProps<T>) {
  return (
    <div className="segmented" role="radiogroup" aria-label={label}>
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          role="radio"
          aria-checked={option.value === value}
          className="segment"
          onClick={() => onChange(option.value)}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}
