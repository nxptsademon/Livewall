import { create } from "zustand";

import { api, errorMessage } from "@/utils/api";
import type { Settings, SystemInfo } from "@/utils/types";

import { useUiStore } from "./ui";

const SAVE_DELAY_MS = 250;

interface SettingsState {
  settings: Settings | null;
  system: SystemInfo | null;
  load: () => Promise<void>;
  refreshSystem: () => Promise<void>;
  /** Applies a change immediately and saves it shortly after. */
  update: (mutate: (draft: Settings) => void) => void;
}

let saveTimer: number | undefined;

export const useSettingsStore = create<SettingsState>((set, get) => ({
  settings: null,
  system: null,

  load: async () => {
    const [settings, system] = await Promise.all([api.getSettings(), api.getSystemInfo()]);
    set({ settings, system });
  },

  refreshSystem: async () => {
    set({ system: await api.getSystemInfo() });
  },

  update: (mutate) => {
    const current = get().settings;
    if (!current) return;
    const draft = structuredClone(current);
    mutate(draft);
    set({ settings: draft });
    window.clearTimeout(saveTimer);
    saveTimer = window.setTimeout(async () => {
      const pending = get().settings;
      if (!pending) return;
      try {
        const saved = await api.saveSettings(pending);
        // Keep newer local edits; they are saved by the next timer.
        if (get().settings === pending) set({ settings: saved });
      } catch (error) {
        useUiStore.getState().toast({ kind: "error", title: errorMessage(error) });
        set({ settings: await api.getSettings() });
      }
      void get().refreshSystem();
    }, SAVE_DELAY_MS);
  },
}));
