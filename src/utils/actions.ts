// User actions shared by menus, buttons and keyboard shortcuts. Each one
// talks to the backend, refreshes local state and reports the outcome.

import { open, save } from "@tauri-apps/plugin-dialog";

import { tr, type MessageKey } from "@/i18n";
import { useLibraryStore } from "@/store/library";
import { useUiStore } from "@/store/ui";

import { api, errorMessage } from "./api";
import type { Wallpaper } from "./types";

export const SUPPORTED_EXTENSIONS = [
  "mp4", "webm", "avi", "mov", "mkv", "m4v", "wmv",
  "gif", "png", "jpg", "jpeg", "webp", "bmp",
  "html", "htm", "hlsl",
];

const ui = () => useUiStore.getState();
const library = () => useLibraryStore.getState();

function fail(error: unknown) {
  ui().toast({ kind: "error", title: tr("common.error"), body: errorMessage(error) });
}

function done(key: MessageKey, values?: Record<string, string | number>) {
  ui().toast({ kind: "success", title: tr(key, values) });
}

async function attempt<T>(job: () => Promise<T>): Promise<T | undefined> {
  try {
    return await job();
  } catch (error) {
    fail(error);
    return undefined;
  }
}

function baseName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

// ------------------------------------------------------------------ import

export async function importPaths(paths: string[]) {
  if (!paths.length) return;
  const report = await attempt(() => api.importPaths(paths));
  library().setImportProgress(null);
  if (!report) return;
  await library().refresh();
  const imported = report.imported.length;
  if (imported > 0 || report.duplicates.length > 0) {
    ui().toast({
      kind: "success",
      title: tr("import.done"),
      body: tr("import.summary", {
        imported,
        duplicates: report.duplicates.length,
        failed: report.failures.length,
      }),
    });
  }
  if (report.failures.length > 0) {
    const first = report.failures[0];
    const more = report.failures.length > 1 ? ` (+${report.failures.length - 1})` : "";
    ui().toast({ kind: "error", title: tr("import.failures"), body: `${baseName(first.path)}: ${first.reason}${more}` });
  }
  const focus = report.imported[0] ?? report.duplicates[0];
  if (focus && imported + report.duplicates.length === 1) {
    library().setSelection([focus]);
    library().setFocused(focus);
  }
}

export async function importFiles() {
  const selected = await attempt(() =>
    open({
      multiple: true,
      directory: false,
      filters: [
        { name: tr("library.supported"), extensions: [...SUPPORTED_EXTENSIONS, "livewall"] },
        { name: tr("library.package"), extensions: ["livewall"] },
      ],
    }),
  );
  if (selected) await importPaths(Array.isArray(selected) ? selected : [selected]);
}

export async function importFolder() {
  const selected = await attempt(() => open({ multiple: true, directory: true }));
  if (selected) await importPaths(Array.isArray(selected) ? selected : [selected]);
}

export async function addUrl() {
  const values = await ui().prompt({
    title: tr("dialog.urlTitle"),
    fields: [
      { label: tr("dialog.urlLabel"), placeholder: "https://", required: true },
      { label: tr("dialog.urlName") },
    ],
    confirm: tr("action.add"),
  });
  if (!values) return;
  const [url, title] = values;
  const normalized = /^https?:\/\//i.test(url.trim()) ? url.trim() : `https://${url.trim()}`;
  const id = await attempt(() => api.addUrl(normalized, title));
  if (!id) return;
  await library().refresh();
  library().setSelection([id]);
  library().setFocused(id);
  done("toast.added");
}

// ------------------------------------------------------------------ display

export async function applyWallpaper(id: string, monitorId: string | null = null) {
  const target = monitorId ?? ui().pickingFor;
  const ok = await attempt(() => api.applyWallpaper(id, target).then(() => true));
  if (!ok) return;
  if (ui().pickingFor) {
    ui().pickFor(null);
    ui().setPage("display");
  }
  done("toast.applied");
  void library().refresh();
}

// ------------------------------------------------------------------ library

export async function renameWallpaper(wallpaper: Wallpaper) {
  const values = await ui().prompt({
    title: tr("dialog.renameTitle"),
    fields: [{ label: tr("dialog.name"), value: wallpaper.title, required: true }],
    confirm: tr("action.save"),
  });
  const title = values?.[0]?.trim();
  if (!title || title === wallpaper.title) return;
  await updateWallpaper(wallpaper.id, { title });
}

export async function updateWallpaper(id: string, patch: Parameters<typeof api.updateWallpaper>[1]) {
  const updated = await attempt(() => api.updateWallpaper(id, patch));
  if (updated) library().patchLocal(updated);
  return updated;
}

export async function setFavorite(ids: string[], favorite: boolean) {
  await attempt(async () => {
    for (const id of ids) {
      const updated = await api.updateWallpaper(id, { favorite });
      library().patchLocal(updated);
    }
  });
}

export async function deleteWallpapers(ids: string[]) {
  if (!ids.length) return;
  const ok = await ui().confirm({
    title: tr("dialog.deleteTitle"),
    body: tr("dialog.deleteBody", { count: ids.length }),
    confirm: tr("action.delete"),
    danger: true,
  });
  if (!ok) return;
  await attempt(() => api.deleteWallpapers(ids));
  await library().refresh();
  done("toast.deleted");
}

export async function duplicateWallpaper(id: string) {
  const newId = await attempt(() => api.duplicateWallpaper(id));
  if (!newId) return;
  await library().refresh();
  library().setSelection([newId]);
  library().setFocused(newId);
  done("toast.duplicated");
}

export async function exportWallpaper(wallpaper: Wallpaper) {
  const destination = await attempt(() =>
    save({
      defaultPath: `${wallpaper.title.replace(/[\\/:*?"<>|]/g, "_")}.livewall`,
      filters: [{ name: tr("library.package"), extensions: ["livewall"] }],
    }),
  );
  if (!destination) return;
  const ok = await attempt(() => api.exportWallpaper(wallpaper.id, destination).then(() => true));
  if (ok) done("toast.exported");
}

export async function revealWallpaper(id: string) {
  await attempt(() => api.revealWallpaper(id));
}

export async function regenerateThumbnail(id: string) {
  const updated = await attempt(() => api.regenerateThumbnail(id));
  if (updated) library().patchLocal(updated);
}

// ------------------------------------------------------------------ collections

export async function createCollection(wallpaperIds: string[] = []) {
  const values = await ui().prompt({
    title: tr("dialog.collectionTitle"),
    fields: [{ label: tr("dialog.name"), required: true }],
    confirm: tr("action.create"),
  });
  const name = values?.[0]?.trim();
  if (!name) return;
  const collection = await attempt(() => api.createCollection(name));
  if (!collection) return;
  if (wallpaperIds.length) await attempt(() => api.addToCollection(collection.id, wallpaperIds));
  await library().refresh();
}

export async function renameCollection(id: string, current: string) {
  const values = await ui().prompt({
    title: tr("dialog.renameCollection"),
    fields: [{ label: tr("dialog.name"), value: current, required: true }],
    confirm: tr("action.save"),
  });
  const name = values?.[0]?.trim();
  if (!name || name === current) return;
  await attempt(() => api.renameCollection(id, name));
  await library().refresh();
}

export async function deleteCollection(id: string) {
  const ok = await ui().confirm({
    title: tr("dialog.deleteCollectionTitle"),
    body: tr("dialog.deleteCollectionBody"),
    confirm: tr("action.delete"),
    danger: true,
  });
  if (!ok) return;
  await attempt(() => api.deleteCollection(id));
  await library().refresh();
}

export async function addToCollection(id: string, name: string, wallpaperIds: string[]) {
  const ok = await attempt(() => api.addToCollection(id, wallpaperIds).then(() => true));
  if (!ok) return;
  await library().refresh();
  done("toast.addedToCollection", { name });
}

export async function removeFromCollection(id: string, wallpaperIds: string[]) {
  await attempt(() => api.removeFromCollection(id, wallpaperIds));
  await library().refresh();
}
