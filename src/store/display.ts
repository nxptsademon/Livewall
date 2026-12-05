import { create } from "zustand";

import { api } from "@/utils/api";
import type { DisplaySnapshot } from "@/utils/types";

interface DisplayState {
  snapshot: DisplaySnapshot | null;
  /** Monitor whose settings the Display page edits; null = all. */
  target: string | null;
  load: () => Promise<void>;
  set: (snapshot: DisplaySnapshot) => void;
  setTarget: (target: string | null) => void;
}

export const useDisplayStore = create<DisplayState>((set) => ({
  snapshot: null,
  target: null,
  load: async () => set({ snapshot: await api.getDisplayState() }),
  set: (snapshot) =>
    set((state) => ({
      snapshot,
      // Forget a target monitor that was unplugged.
      target: state.target && snapshot.monitors.some((m) => m.id === state.target) ? state.target : null,
    })),
  setTarget: (target) => set({ target }),
}));

/** Wallpaper ids currently on screen. */
export function activeWallpaperIds(snapshot: DisplaySnapshot | null): Set<string> {
  const ids = new Set<string>();
  if (!snapshot) return ids;
  for (const assignment of Object.values(snapshot.assignments)) ids.add(assignment.wallpaperId);
  if (snapshot.layout !== "per_monitor" && snapshot.shared) ids.add(snapshot.shared.wallpaperId);
  return ids;
}
