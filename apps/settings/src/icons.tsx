/** The sidebar's layered icons, one per page. */

import { Icon, type IconName } from "./layered-icons";

export type SectionId = "dock" | "icons" | "themes" | "menubar" | "taskbar" | "clock" | "system";

const ICONS: Record<SectionId, IconName> = {
  dock: "dock",
  taskbar: "taskbar",
  icons: "apps",
  themes: "palette",
  menubar: "island",
  clock: "clock",
  system: "system",
};

export function SectionIcon({ section }: { section: SectionId }) {
  return <Icon className="nav-icon" name={ICONS[section]} size={22} />;
}
