/**
 * Built-in dock themes. Each one is a set of Docklume settings (tint,
 * opacity, blur, corners, border, indicator, spacing and height) applied to
 * Docklume's own dock.
 *
 * Several looks are translated from the theme collection of a GPL-3.0
 * taskbar styling project; see THIRD-PARTY-NOTICES.txt for the original
 * copyright and licence.
 */
import type { Config, DockStyle } from "./config";

export interface DockTheme {
  id: string;
  name: string;
  description: string;
  /** Values written into the configuration when the theme is applied. */
  patch: Partial<Config>;
}

interface Look {
  palette?: Config["appearance"]["palette"];
  transparency?: boolean;
  opacity: number;
  roundness: number;
  shadow?: boolean;
  tint?: string | null;
  blur?: boolean;
  border?: DockStyle["border"];
  borderColor?: string;
  borderWidth?: number;
  sheen?: boolean;
  indicator?: DockStyle["indicator"];
  indicatorColor?: string | null;
  iconGap?: number;
  padding?: number;
  edgeGap?: number;
}

function theme(id: string, name: string, description: string, look: Look): DockTheme {
  const patch: Partial<Config> = {
    theme: id,
    appearance: {
      palette: look.palette ?? "system",
      transparency: look.transparency ?? true,
      opacity: look.opacity,
      roundness: look.roundness,
      shadow: look.shadow ?? true,
    },
    style: {
      tintColor: look.tint ?? null,
      blur: look.blur ?? true,
      border: look.border ?? "glass",
      borderColor: look.borderColor ?? "#FFFFFF40",
      borderWidth: look.borderWidth ?? 1,
      sheen: look.sheen ?? true,
      indicator: look.indicator ?? "dot",
      indicatorColor: look.indicatorColor ?? null,
      iconGap: look.iconGap ?? 12,
    },
    dockPadding: look.padding ?? 9,
    edgeGap: look.edgeGap ?? 0,
  };
  // The open-app indicator works on every theme: applying one never turns
  // it off (Settings → Dock → "Show indicators" stays the user's choice),
  // and its colour is kept readable by the dock itself.
  // Icon size stays the user's own choice (Settings → Dock); themes never change it.
  return { id, name, description, patch };
}

/**
 * Roundness is a percentage of the dock height (icon + 2 × padding, 66 px by
 * default), so a corner radius of r px is about r / 66 × 100.
 */
export const THEMES: readonly DockTheme[] = [
  theme("smoke-veil", "Smoke Veil", "Light smoky blur, square edges", { tint: "#323232", opacity: 15, roundness: 0, border: "none", sheen: false, shadow: false }),
  theme("night-glass", "Night Glass", "Deep blurred black glass", { tint: "#000000", opacity: 25, roundness: 36, border: "none" }),
  theme("shelf", "Shelf", "Frosted shelf, follows light and dark mode", { opacity: 80, roundness: 12, padding: 6 }),
  theme("bare", "Bare", "No background at all, icons only", { opacity: 0, roundness: 0, blur: false, border: "none", sheen: false, shadow: false }),
  theme("tiles", "Tiles", "Clear bar with dark rounded tiles", { tint: "#000000", opacity: 55, roundness: 8, border: "none", sheen: false }),
  theme("matte", "Matte", "Soft frosted bar with short line indicators", { opacity: 70, roundness: 12, indicator: "bar" }),
  theme("classic-blue", "Classic Blue", "Glossy solid blue bar", { transparency: false, tint: "#3A7BE0", opacity: 100, roundness: 0, border: "solid", borderColor: "#1941A5FF", sheen: true, shadow: false }),
  theme("classic-graphite", "Classic Graphite", "Glossy dark graphite bar", { transparency: false, tint: "#4D4D4D", opacity: 100, roundness: 0, border: "solid", borderColor: "#858585FF", sheen: true, shadow: false }),
  theme("bubble", "Bubble", "Solid bar with round, bubbly corners", { transparency: false, opacity: 100, roundness: 50 }),
  theme("dusk-rose", "Dusk Rose", "Deep violet with rose accents", { tint: "#191724", opacity: 85, roundness: 9, border: "solid", borderColor: "#302D47FF", indicatorColor: "#EBBCBAFF", sheen: false }),
  theme("pearl-glass", "Pearl Glass", "Dark glass with a pearly sheen", { tint: "#111111", opacity: 60, roundness: 3, border: "solid", borderColor: "#909296AA", sheen: true, indicator: "line" }),
  theme("slate-accent", "Slate Accent", "Blue-slate tinted frost", { tint: "#1F3A5F", opacity: 40, roundness: 0, border: "none" }),
  theme("lucent", "Lucent", "Fades to dark at the edge, no blur", { tint: "#000000", opacity: 45, roundness: 0, blur: false, border: "none", sheen: false }),
  theme("lucent-light", "Lucent Light", "Light frosted bar", { palette: "light", tint: "#EBEBEB", opacity: 70, roundness: 0, border: "none" }),
  theme("valley", "Valley", "Light frost with gentle corners", { opacity: 40, roundness: 6, edgeGap: 4 }),
  theme("valley-classic", "Valley Classic", "Flat frosted bar", { opacity: 30, roundness: 0, sheen: false }),
  theme("dense", "Dense", "Tight spacing, tiny dot indicators", { opacity: 0, roundness: 0, blur: false, border: "none", sheen: false, shadow: false, indicatorColor: "#8F8F8FFF", iconGap: 6, padding: 4 }),
  theme("dense-plain", "Dense Plain", "Tight spacing, plain gray dots", { opacity: 0, roundness: 0, blur: false, border: "none", sheen: false, shadow: false, iconGap: 6, padding: 4 }),
  theme("concept-twelve", "Concept Twelve", "Floating bar with small corners", { opacity: 45, roundness: 6, edgeGap: 6 }),
  theme("deep-dark", "Deep Dark", "Black with a golden line indicator", { palette: "obsidian", tint: "#000000", opacity: 90, roundness: 20, border: "none", indicator: "line", indicatorColor: "#FACC15FF" }),
  theme("crystal-glass", "Crystal Glass", "Glossy blue-tinted glass", { tint: "#2A5BA8", opacity: 30, roundness: 0, border: "solid", borderColor: "#FFFFFF59", sheen: true }),
  theme("airy", "Airy", "Clear frosted bar with a hairline border", { opacity: 30, roundness: 0, border: "solid", borderColor: "#FFFFFF0D", indicator: "line", indicatorColor: "#FFFFFFB3" }),
  theme("ion", "Ion", "Blurred bar with wide gray indicators", { opacity: 25, roundness: 0, indicator: "line", indicatorColor: "#808080B3" }),
  theme("pane-glass", "Pane Glass", "Glass with a soft gradient edge", { opacity: 70, roundness: 15, border: "solid", borderColor: "#80808050", edgeGap: 2 }),
  theme("pane-glass-split", "Pane Glass Split", "Glass, rounder and lifted", { opacity: 70, roundness: 38, border: "solid", borderColor: "#80808050", edgeGap: 2 }),
  theme("pane-glass-full", "Pane Glass Full", "Glass across the edge", { opacity: 70, roundness: 15, border: "solid", borderColor: "#80808050", edgeGap: 2 }),
  theme("floating-card", "Floating Card", "Lifted card with a light rim", { tint: "#FFFFFF", opacity: 7, roundness: 30, border: "solid", borderColor: "#FFFFFF40", edgeGap: 10 }),
  theme("plain-accent", "Plain Accent", "Plain frost with line indicators", { opacity: 60, roundness: 0, border: "none", indicator: "line" }),
  theme("lumen-dock", "Lumen Dock", "Bright frosted dock, hairline rim", { opacity: 50, roundness: 23, border: "solid", borderColor: "#FFFFFF20", edgeGap: 5, padding: 5 }),
  theme("lumen-classic", "Lumen Classic", "Bright frosted bar", { opacity: 50, roundness: 0, border: "solid", borderColor: "#FFFFFF20" }),
  theme("lumen-compact", "Lumen Compact", "Bright frosted bar, compact height", { opacity: 50, roundness: 15, border: "solid", borderColor: "#FFFFFF20", padding: 6 }),
  theme("layered", "Layered", "Layered frost with a quiet border", { opacity: 20, roundness: 15, border: "solid", borderColor: "#75757556", edgeGap: 3 }),
  theme("flow", "Flow", "Soft fills and frosted indicators", { opacity: 40, roundness: 6, indicator: "bar", indicatorColor: "#FFFFFFCC" }),
  theme("tinted-glass", "Tinted Glass", "Half-black blur with a glass rim", { tint: "#000000", opacity: 50, roundness: 0, border: "solid", borderColor: "#FFFFFF1A" }),
  theme("status-strip", "Status Strip", "Thin solid strip", { transparency: false, opacity: 100, roundness: 0, sheen: false, shadow: false, border: "none", padding: 2, iconGap: 8 }),
  theme("islands", "Islands", "Dark ghost bar with rounded islands", { tint: "#000000", opacity: 40, roundness: 20, padding: 3, edgeGap: 3 }),
  theme("molten-glass", "Molten Glass", "Nearly clear glass with a bright rim", { tint: "#090909", opacity: 8, roundness: 29, border: "glass", sheen: true, edgeGap: 4 }),
  theme("molten-glass-classic", "Molten Glass Classic", "Frosted glass with accent bars", { opacity: 20, roundness: 18, border: "solid", borderColor: "#80808050", indicator: "bar" }),
  theme("molten-glass-alt", "Molten Glass Alt", "Frosted glass, lifted with a margin", { opacity: 20, roundness: 18, border: "solid", borderColor: "#80808050", indicator: "bar", edgeGap: 3 }),
  theme("edgeless", "Edgeless", "Compact centered dock, no border", { opacity: 45, roundness: 9, border: "none" }),
  theme("control-deck", "Control Deck", "Frosted panel with bar indicators", { opacity: 70, roundness: 15, border: "solid", borderColor: "#80808060", indicator: "bar" }),
  theme("soft-glass", "Soft Glass", "Light glass, lifted, wide indicators", { opacity: 15, roundness: 12, border: "solid", borderColor: "#80808050", indicator: "line", edgeGap: 12 }),
  theme("clear-glass-dock", "Clear Glass Dock", "Clear glass dock with a bright rim", { tint: "#101010", opacity: 18, roundness: 30, border: "solid", borderColor: "#FFFFFF40", indicatorColor: "#FFFFFF90", edgeGap: 2 }),
  theme("clear-glass-dock-compact", "Clear Glass Dock Compact", "Clear glass dock, compact height", { tint: "#101010", opacity: 18, roundness: 30, border: "solid", borderColor: "#FFFFFF40", indicatorColor: "#FFFFFF90", edgeGap: 2, padding: 6 }),
  theme("clear-glass-bar", "Clear Glass Bar", "Clear glass bar, taller", { tint: "#101010", opacity: 18, roundness: 25, border: "solid", borderColor: "#FFFFFF40", indicatorColor: "#FFFFFF90", padding: 14, edgeGap: 2 }),
  theme("dark-glass-dock", "Dark Glass Dock", "Dark glass dock with a bright rim", { tint: "#101010", opacity: 45, roundness: 30, border: "solid", borderColor: "#FFFFFF40", indicatorColor: "#FFFFFF90", edgeGap: 2 }),
  theme("dark-glass-dock-compact", "Dark Glass Dock Compact", "Dark glass dock, compact height", { tint: "#101010", opacity: 45, roundness: 30, border: "solid", borderColor: "#FFFFFF40", indicatorColor: "#FFFFFF90", edgeGap: 2, padding: 6 }),
  theme("dark-glass-bar", "Dark Glass Bar", "Dark glass bar, taller", { tint: "#101010", opacity: 45, roundness: 25, border: "solid", borderColor: "#FFFFFF40", indicatorColor: "#FFFFFF90", padding: 14, edgeGap: 2 }),
  theme("frost", "Frost", "Frosted dark glass, lifted", { tint: "#1A1A1A", opacity: 15, roundness: 15, border: "solid", borderColor: "#80808050", edgeGap: 4 }),
  theme("frosted-veil", "Frosted Veil", "Bright frosted glass", { tint: "#FFFFFF", opacity: 20, roundness: 15, border: "solid", borderColor: "#80808050", edgeGap: 3 }),
  theme("capsules", "Capsules", "Capsule dock with a bold rim", { opacity: 20, roundness: 50, border: "solid", borderColor: "#B4B4B490", borderWidth: 2, iconGap: 6, padding: 6, edgeGap: 4 }),
  theme("droplet", "Droplet", "Deep navy droplet", { tint: "#09131E", opacity: 70, roundness: 50, border: "none", iconGap: 8, padding: 6, edgeGap: 4 }),
  theme("hotbar", "Hotbar", "Blocky gray slots with a dark frame", { tint: "#555555", opacity: 80, roundness: 0, border: "solid", borderColor: "#000000CC", borderWidth: 2, sheen: false, indicator: "bar", indicatorColor: "#FFFFFF90", edgeGap: 4 }),
  theme("soft-dock", "Soft Dock", "Smoky glass dock, fully rounded", { tint: "#101010", opacity: 18, roundness: 38, border: "solid", borderColor: "#FFFFFF40", indicatorColor: "#FFFFFFFF", edgeGap: 2 }),
  theme("soft-bar", "Soft Bar", "Smoky glass bar, taller", { tint: "#1E1E1E", opacity: 46, roundness: 12, border: "solid", borderColor: "#FFFFFF40", indicatorColor: "#FFFFFFFF", padding: 11, edgeGap: 2 }),
];

/** Background shown for a theme's preview tile. */
export function previewBackground(patch: Partial<Config>): string {
  const appearance = patch.appearance;
  const tint = patch.style?.tintColor ?? (appearance?.palette === "light" || appearance?.palette === "porcelain" ? "#F2F2F4" : "#2C2C2E");
  const opacity = appearance?.transparency === false ? 100 : Math.max(appearance?.opacity ?? 30, 6);
  const alpha = Math.round((opacity / 100) * 255).toString(16).padStart(2, "0");
  return `${tint.slice(0, 7)}${alpha}`;
}
