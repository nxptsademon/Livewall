import { getCurrentWindow } from "@tauri-apps/api/window";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App";
import { useDisplayStore } from "./store/display";
import { useLibraryStore } from "./store/library";
import { useSettingsStore } from "./store/settings";
import "./index.css";

// Disable browser shortcuts that make no sense in a desktop app.
window.addEventListener("keydown", (event) => {
  const key = event.key.toLowerCase();
  if (key === "f5" || (event.ctrlKey && (key === "r" || key === "p" || key === "g" || key === "j" || key === "u"))) {
    event.preventDefault();
  }
});

async function bootstrap() {
  // Settings decide theme and language; load them before the first paint
  // so the window never flashes the wrong theme.
  await useSettingsStore
    .getState()
    .load()
    .catch((error) => console.error("settings", error));
  void useLibraryStore.getState().refresh();
  void useDisplayStore.getState().load();

  createRoot(document.getElementById("root")!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );

  // Show the (initially hidden) window once the first frame is painted.
  requestAnimationFrame(() =>
    requestAnimationFrame(() => {
      const window = getCurrentWindow();
      void window.show().then(() => window.setFocus());
    }),
  );
}

void bootstrap();
