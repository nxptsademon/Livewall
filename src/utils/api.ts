// Typed wrappers around the backend commands (src-tauri/src/commands).

import { invoke } from "@tauri-apps/api/core";

import type {
  CacheUsage,
  Collection,
  DisplaySnapshot,
  Facets,
  ImportReport,
  LayoutMode,
  PlaybackAction,
  RenderSettings,
  Settings,
  SystemInfo,
  Wallpaper,
  WallpaperPatch,
} from "./types";

export const api = {
  // Library
  listWallpapers: () => invoke<Wallpaper[]>("list_wallpapers"),
  getWallpaper: (id: string) => invoke<Wallpaper>("get_wallpaper", { id }),
  libraryFacets: () => invoke<Facets>("library_facets"),
  importPaths: (paths: string[]) => invoke<ImportReport>("import_paths", { paths }),
  cancelImport: () => invoke<void>("cancel_import"),
  addUrl: (url: string, title?: string) => invoke<string>("add_url", { url, title: title ?? null }),
  updateWallpaper: (id: string, patch: WallpaperPatch) => invoke<Wallpaper>("update_wallpaper", { id, patch }),
  deleteWallpapers: (ids: string[]) => invoke<void>("delete_wallpapers", { ids }),
  duplicateWallpaper: (id: string) => invoke<string>("duplicate_wallpaper", { id }),
  exportWallpaper: (id: string, destination: string) => invoke<void>("export_wallpaper", { id, destination }),
  regenerateThumbnail: (id: string) => invoke<Wallpaper>("regenerate_thumbnail", { id }),
  revealWallpaper: (id: string) => invoke<void>("reveal_wallpaper", { id }),

  // Collections
  listCollections: () => invoke<Collection[]>("list_collections"),
  createCollection: (name: string) => invoke<Collection>("create_collection", { name }),
  renameCollection: (id: string, name: string) => invoke<void>("rename_collection", { id, name }),
  deleteCollection: (id: string) => invoke<void>("delete_collection", { id }),
  addToCollection: (id: string, wallpaperIds: string[]) => invoke<void>("add_to_collection", { id, wallpaperIds }),
  removeFromCollection: (id: string, wallpaperIds: string[]) =>
    invoke<void>("remove_from_collection", { id, wallpaperIds }),

  // Display
  getDisplayState: () => invoke<DisplaySnapshot>("get_display_state"),
  applyWallpaper: (id: string, monitorId: string | null = null) => invoke<void>("apply_wallpaper", { id, monitorId }),
  clearWallpaper: (monitorId: string | null = null) => invoke<void>("clear_wallpaper", { monitorId }),
  setLayout: (layout: LayoutMode) => invoke<void>("set_layout", { layout }),
  playback: (action: PlaybackAction, monitorId: string | null = null) =>
    invoke<void>("playback", { action, monitorId }),
  updateRenderSettings: (monitorId: string | null, settings: RenderSettings) =>
    invoke<void>("update_render_settings", { monitorId, settings }),
  setPaused: (paused: boolean) => invoke<void>("set_paused", { paused }),
  toggleMute: () => invoke<void>("toggle_mute"),
  nextWallpaper: () => invoke<void>("next_wallpaper"),
  restartRenderer: () => invoke<void>("restart_renderer"),

  // Settings & system
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<Settings>("save_settings", { settings }),
  getSystemInfo: () => invoke<SystemInfo>("get_system_info"),
  getCacheUsage: () => invoke<CacheUsage>("get_cache_usage"),
  clearCache: (kind: "thumbnails" | "webview" | "logs") => invoke<number>("clear_cache", { kind }),
  openFolder: (kind: "logs" | "data" | "storage") => invoke<void>("open_folder", { kind }),
  exitApp: () => invoke<void>("exit_app"),
};

/** Error message from a rejected command. */
export function errorMessage(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}
