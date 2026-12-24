import { Card, Slider } from "./controls";
import { ClockPill, type PillLook, useFaceTime } from "./clock-face";

export const ISLAND_SIZE = { min: 70, max: 160, step: 5 } as const;

/** The same sizes as in the island's right-click menu. */
const SIZES = [
  { size: 85, name: "Compact" },
  { size: 100, name: "Normal" },
  { size: 130, name: "Large" },
  { size: 160, name: "Extra large" },
] as const;

interface IslandSizeProps {
  value: number;
  defaultValue?: number;
  clock: number;
  colours: PillLook;
  onChange: (value: number) => void;
}

/** The island at its real size, with ready-made sizes and a slider under it. */
export function IslandSize({ value, defaultValue, clock, colours, onChange }: IslandSizeProps) {
  const time = useFaceTime();
  const named = SIZES.find(({ size }) => size === value)?.name;
  const nudge = (by: number) => {
    const next = by > 0 ? Math.floor(value / ISLAND_SIZE.step + 1) : Math.ceil(value / ISLAND_SIZE.step - 1);
    onChange(Math.min(ISLAND_SIZE.max, Math.max(ISLAND_SIZE.min, next * ISLAND_SIZE.step)));
  };
  return (
    <Card title="Size">
      <div className="row size-row">
        <div className="size-stage" aria-hidden="true">
          <ClockPill style={clock} time={time} {...colours} scale={value / 100} />
        </div>
        <div className="size-head">
          <span className="row-text">
            <span className="row-label">Island size</span>
            <span className="row-hint">Shown above as large as it is on your screen. Also in the island's right-click menu.</span>
          </span>
          <span className="size-value">
            <button type="button" className="size-nudge" aria-label="Smaller" disabled={value <= ISLAND_SIZE.min} onClick={() => nudge(-1)}>−</button>
            <output aria-label="Island size now"><b>{value}%</b><small>{named ?? "Custom"}</small></output>
            <button type="button" className="size-nudge" aria-label="Larger" disabled={value >= ISLAND_SIZE.max} onClick={() => nudge(1)}>+</button>
          </span>
        </div>
        <div className="size-names" role="radiogroup" aria-label="Ready-made sizes">
          {SIZES.map(({ size, name }) => (
            <button key={size} type="button" role="radio" aria-checked={size === value} onClick={() => onChange(size)}>
              {name}<small>{size}%</small>
            </button>
          ))}
        </div>
        <Slider label="Island size" value={value} defaultValue={defaultValue} {...ISLAND_SIZE} unit="%" bare onChange={onChange} />
      </div>
    </Card>
  );
}
