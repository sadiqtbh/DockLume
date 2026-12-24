import { createContext, useContext, useState, type ReactNode } from "react";
import type { Config } from "./config";

/**
 * One-click starting points for the Dock page. Each preset sets only the
 * options it names; colours, the theme, pinned apps, the island and
 * everything else stay as they are. The last change can be undone.
 */
type Patch = Pick<
  Config,
  | "iconSize"
  | "dockPadding"
  | "edgeGap"
  | "magnification"
  | "magnifiedSize"
  | "autoHide"
  | "genie"
  | "bounceOnOpen"
  | "reducedMotion"
  | "showIndicators"
  | "showRecents"
  | "fullBar"
>;

interface Preset {
  id: string;
  name: string;
  description: string;
  patch: Patch;
}

export const PRESETS: readonly Preset[] = [
  {
    id: "balanced",
    name: "Balanced",
    description: "The recommended look: medium icons that grow under the pointer.",
    patch: {
      iconSize: 48, dockPadding: 9, edgeGap: 0, magnification: true, magnifiedSize: 77,
      autoHide: false, genie: true, bounceOnOpen: true, reducedMotion: false,
      showIndicators: true, showRecents: true, fullBar: true,
    },
  },
  {
    id: "compact",
    name: "Compact",
    description: "Smaller icons and a slim dock, so more of the screen is free.",
    patch: {
      iconSize: 36, dockPadding: 5, edgeGap: 0, magnification: true, magnifiedSize: 58,
      autoHide: false, genie: true, bounceOnOpen: true, reducedMotion: false,
      showIndicators: true, showRecents: false, fullBar: true,
    },
  },
  {
    id: "minimal",
    name: "Minimal",
    description: "Hides until you touch the screen edge. No animations or extras.",
    patch: {
      iconSize: 44, dockPadding: 8, edgeGap: 6, magnification: false, magnifiedSize: 44,
      autoHide: true, genie: false, bounceOnOpen: false, reducedMotion: false,
      showIndicators: true, showRecents: false, fullBar: false,
    },
  },
  {
    id: "large",
    name: "Large & clear",
    description: "Big icons that stay still. Easier to see and to click.",
    patch: {
      iconSize: 64, dockPadding: 12, edgeGap: 0, magnification: false, magnifiedSize: 64,
      autoHide: false, genie: false, bounceOnOpen: false, reducedMotion: true,
      showIndicators: true, showRecents: true, fullBar: true,
    },
  },
];

const KEYS = Object.keys(PRESETS[0].patch) as (keyof Patch)[];

/** The preset the current settings match exactly, if any. */
export function matchingPreset(config: Config): Preset | undefined {
  return PRESETS.find((preset) => KEYS.every((key) => config[key] === preset.patch[key]));
}

function snapshot(config: Config): Patch {
  return Object.fromEntries(KEYS.map((key) => [key, config[key]])) as Patch;
}

interface QuickSetupProps {
  config: Config;
  update: (patch: Partial<Config>) => void;
}

export function QuickSetup({ config, update }: QuickSetupProps) {
  const [undo, setUndo] = useState<{ name: string; before: Patch } | null>(null);
  const current = matchingPreset(config);
  const apply = (preset: Preset) => {
    if (current?.id === preset.id) return;
    setUndo({ name: preset.name, before: snapshot(config) });
    update(preset.patch);
  };
  return (
    <section className="card-group quick-setup" aria-label="Quick setup">
      <h2 className="card-title">Quick setup</h2>
      <div className="card">
        <p className="card-note">Pick a starting point, then fine-tune anything below. Your apps, theme and colours stay the same.</p>
        <div className="preset-gallery quick-setup-gallery" role="group" aria-label="Dock presets">
          {PRESETS.map((preset) => (
            <button
              key={preset.id}
              type="button"
              className="preset-option"
              aria-pressed={current?.id === preset.id}
              onClick={() => apply(preset)}
            >
              <MiniDock patch={preset.patch} />
              <strong>{preset.name}</strong>
              <small>{preset.description}</small>
            </button>
          ))}
        </div>
        {undo ? (
          <p className="card-note quick-setup-status" role="status">
            Applied “{undo.name}”.{" "}
            <button
              type="button"
              className="link-button"
              onClick={() => {
                update(undo.before);
                setUndo(null);
              }}
            >
              Undo
            </button>
          </p>
        ) : null}
      </div>
    </section>
  );
}

/** A tiny drawing of the dock the preset gives: icon size, padding, magnification. */
function MiniDock({ patch }: { patch: Patch }) {
  const icon = Math.round(patch.iconSize / 4);
  const big = patch.magnification ? Math.round(patch.magnifiedSize / 4) : icon;
  const pad = Math.max(2, Math.round(patch.dockPadding / 3));
  const sizes = [icon, Math.round((icon + big) / 2), big, Math.round((icon + big) / 2), icon];
  return (
    <span className="mini-dock" aria-hidden="true" data-hidden={patch.autoHide} style={{ padding: `${pad}px ${pad + 2}px` }}>
      {sizes.map((side, index) => (
        <span key={index} className="mini-dock-icon" style={{ width: side, height: side }} />
      ))}
    </span>
  );
}

/**
 * True while the search box has text. Folded groups open then, so a matching
 * option is never hidden inside a closed group.
 */
export const SearchingContext = createContext(false);

interface MoreOptionsProps {
  title: string;
  summary: string;
  children: ReactNode;
}

/** A group of rarely needed options, folded away until asked for. */
export function MoreOptions({ title, summary, children }: MoreOptionsProps) {
  const searching = useContext(SearchingContext);
  const [open, setOpen] = useState(false);
  const shown = open || searching;
  return (
    <section className="card-group more-options" aria-label={title}>
      <button
        type="button"
        className="more-options-toggle"
        aria-expanded={shown}
        onClick={() => setOpen(!open)}
        disabled={searching}
      >
        <span className="more-options-chevron" aria-hidden="true">›</span>
        <span className="more-options-title">{title}</span>
        <small>{summary}</small>
      </button>
      {shown ? <div className="card">{children}</div> : null}
    </section>
  );
}
