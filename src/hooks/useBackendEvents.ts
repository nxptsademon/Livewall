import { listen } from "@tauri-apps/api/event";
import { useEffect } from "react";

import { tr } from "@/i18n";
import { useDisplayStore } from "@/store/display";
import { useLibraryStore } from "@/store/library";
import { useUiStore } from "@/store/ui";
import type { DisplaySnapshot, ImportProgress } from "@/utils/types";

/** Subscribes to backend events for the lifetime of the window. */
export function useBackendEvents() {
  useEffect(() => {
    let refreshTimer: number | undefined;
    const subscriptions = [
      listen<DisplaySnapshot>("display-state", (event) => useDisplayStore.getState().set(event.payload)),
      listen("library-changed", () => {
        // Bursts (imports, maintenance) collapse into one refresh.
        window.clearTimeout(refreshTimer);
        refreshTimer = window.setTimeout(() => void useLibraryStore.getState().refresh(), 120);
      }),
      listen<ImportProgress>("import-progress", (event) =>
        useLibraryStore.getState().setImportProgress(event.payload),
      ),
      listen<string>("renderer-error", (event) =>
        useUiStore.getState().toast({ kind: "error", title: tr("common.error"), body: event.payload }),
      ),
    ];
    return () => {
      window.clearTimeout(refreshTimer);
      for (const subscription of subscriptions) void subscription.then((unlisten) => unlisten());
    };
  }, []);
}
