import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { App } from "./App";
import "./styles.css";
import { applySettingsTheme, cachedSettingsTheme } from "./theme";

applySettingsTheme(cachedSettingsTheme());

// Behave like an app, not a web page: no browser menu, reload, print, zoom or
// dragging pictures around. Text fields keep their own menu.
window.addEventListener("contextmenu", (event) => {
  if (!(event.target as HTMLElement).closest('input[type="search"], input[type="number"], input[type="text"]')) event.preventDefault();
});
window.addEventListener("dragstart", (event) => event.preventDefault());
window.addEventListener("keydown", (event) => {
  const key = event.key.toLowerCase();
  if (key === "f5" || key === "f7" || (event.ctrlKey && ["r", "p", "s", "u", "g", "+", "-", "=", "0"].includes(key))) event.preventDefault();
});
window.addEventListener("wheel", (event) => { if (event.ctrlKey) event.preventDefault(); }, { passive: false });

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);

// Show the window after the first paint: no white flash while the page loads.
requestAnimationFrame(() =>
  requestAnimationFrame(() => {
    getCurrentWindow().show().catch(() => {});
  }),
);
