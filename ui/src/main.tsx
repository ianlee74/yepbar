import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { setBridge } from "./bridge";
import { Panel } from "./panel";
import { SettingsWindow } from "./settings";
import "./style.css";

async function start() {
  // Made-up data for working on the interface in a browser. Left out of real builds.
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) setBridge((await import("./mock")).mock());
  createRoot(document.getElementById("root")!).render(<StrictMode>{location.hash === "#settings" ? <SettingsWindow /> : <Panel />}</StrictMode>);
}
void start();
