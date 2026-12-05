import { create } from "zustand";

import { api } from "@/utils/api";
import type { Collection, ImportProgress, Wallpaper, WallpaperKind } from "@/utils/types";

export type LibraryView =
  | { type: "all" }
  | { type: "favorites" }
  | { type: "recent" }
  | { type: "category"; value: string }
  | { type: "collection"; id: string };

export type SortKey = "added" | "title" | "used" | "popular" | "size";

const PREFS_KEY = "livewall.library";

interface Prefs {
  sort: SortKey;
  cardSize: number;
}

function loadPrefs(): Prefs {
  try {
    const raw = JSON.parse(localStorage.getItem(PREFS_KEY) ?? "{}") as Partial<Prefs>;
    return { sort: raw.sort ?? "added", cardSize: raw.cardSize ?? 220 };
  } catch {
    return { sort: "added", cardSize: 220 };
  }
}

interface LibraryState {
  wallpapers: Wallpaper[];
  collections: Collection[];
  loaded: boolean;
  view: LibraryView;
  search: string;
  kind: WallpaperKind | "all";
  tag: string | null;
  sort: SortKey;
  cardSize: number;
  selection: string[];
  /** Anchor for shift-click range selection. */
  anchor: string | null;
  focusedId: string | null;
  importProgress: ImportProgress | null;
  refresh: () => Promise<void>;
  setView: (view: LibraryView) => void;
  setSearch: (search: string) => void;
  setKind: (kind: WallpaperKind | "all") => void;
  setTag: (tag: string | null) => void;
  setSort: (sort: SortKey) => void;
  setCardSize: (size: number) => void;
  select: (id: string, mode: "single" | "toggle" | "range", ordered: string[]) => void;
  setSelection: (ids: string[]) => void;
  setFocused: (id: string | null) => void;
  setImportProgress: (progress: ImportProgress | null) => void;
  patchLocal: (wallpaper: Wallpaper) => void;
}

function savePrefs(state: Prefs) {
  localStorage.setItem(PREFS_KEY, JSON.stringify({ sort: state.sort, cardSize: state.cardSize }));
}

export const useLibraryStore = create<LibraryState>((set, get) => ({
  wallpapers: [],
  collections: [],
  loaded: false,
  view: { type: "all" },
  search: "",
  kind: "all",
  tag: null,
  ...loadPrefs(),
  selection: [],
  anchor: null,
  focusedId: null,
  importProgress: null,

  refresh: async () => {
    const [wallpapers, collections] = await Promise.all([api.listWallpapers(), api.listCollections()]);
    const ids = new Set(wallpapers.map((w) => w.id));
    const { view, selection, focusedId } = get();
    set({
      wallpapers,
      collections,
      loaded: true,
      selection: selection.filter((id) => ids.has(id)),
      focusedId: focusedId && ids.has(focusedId) ? focusedId : null,
      view: view.type === "collection" && !collections.some((c) => c.id === view.id) ? { type: "all" } : view,
    });
  },

  setView: (view) => set({ view, selection: [], anchor: null }),
  setSearch: (search) => set({ search }),
  setKind: (kind) => set({ kind }),
  setTag: (tag) => set({ tag }),
  setSort: (sort) => {
    set({ sort });
    savePrefs(get());
  },
  setCardSize: (cardSize) => {
    set({ cardSize });
    savePrefs(get());
  },

  select: (id, mode, ordered) => {
    const { selection, anchor } = get();
    if (mode === "toggle") {
      const next = selection.includes(id) ? selection.filter((s) => s !== id) : [...selection, id];
      set({ selection: next, anchor: id, focusedId: id });
    } else if (mode === "range" && anchor) {
      const a = ordered.indexOf(anchor);
      const b = ordered.indexOf(id);
      if (a < 0 || b < 0) {
        set({ selection: [id], anchor: id, focusedId: id });
        return;
      }
      const range = ordered.slice(Math.min(a, b), Math.max(a, b) + 1);
      set({ selection: Array.from(new Set([...selection, ...range])), focusedId: id });
    } else {
      set({ selection: [id], anchor: id, focusedId: id });
    }
  },
  setSelection: (selection) => set({ selection, anchor: selection[0] ?? null }),
  setFocused: (focusedId) => set({ focusedId }),
  setImportProgress: (importProgress) => set({ importProgress }),
  patchLocal: (wallpaper) =>
    set({ wallpapers: get().wallpapers.map((w) => (w.id === wallpaper.id ? wallpaper : w)) }),
}));

/** Applies the current view, filters and sort order. */
export function filterWallpapers(
  wallpapers: Wallpaper[],
  collections: Collection[],
  options: { view: LibraryView; search: string; kind: WallpaperKind | "all"; tag: string | null; sort: SortKey },
): Wallpaper[] {
  const { view, kind, tag, sort } = options;
  const terms = options.search.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const members =
    view.type === "collection" ? new Set(collections.find((c) => c.id === view.id)?.wallpaperIds ?? []) : null;

  const result = wallpapers.filter((w) => {
    if (view.type === "favorites" && !w.favorite) return false;
    if (view.type === "recent" && !w.lastUsedAt) return false;
    if (view.type === "category" && w.category !== view.value) return false;
    if (members && !members.has(w.id)) return false;
    if (kind !== "all" && w.kind !== kind) return false;
    if (tag && !w.tags.includes(tag)) return false;
    if (terms.length) {
      const haystack = `${w.title} ${w.category} ${w.tags.join(" ")} ${w.author} ${w.description}`.toLowerCase();
      if (!terms.every((term) => haystack.includes(term))) return false;
    }
    return true;
  });

  const byTitle = (a: Wallpaper, b: Wallpaper) => a.title.localeCompare(b.title, undefined, { sensitivity: "base" });
  const effectiveSort = view.type === "recent" ? "used" : sort;
  result.sort((a, b) => {
    switch (effectiveSort) {
      case "title":
        return byTitle(a, b);
      case "used":
        return (b.lastUsedAt ?? 0) - (a.lastUsedAt ?? 0) || byTitle(a, b);
      case "popular":
        return b.useCount - a.useCount || byTitle(a, b);
      case "size":
        return b.fileSize - a.fileSize || byTitle(a, b);
      default:
        return b.importedAt - a.importedAt || byTitle(a, b);
    }
  });
  return result;
}
