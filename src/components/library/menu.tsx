import {
  Copy,
  Download,
  Eye,
  FolderOpen,
  FolderPlus,
  Globe,
  Heart,
  HeartOff,
  ImagePlay,
  Monitor,
  Pencil,
  RefreshCw,
  Trash2,
} from "lucide-react";

import { tr } from "@/i18n";
import type { LibraryView } from "@/store/library";
import { useUiStore, type MenuItem } from "@/store/ui";
import {
  addToCollection,
  applyWallpaper,
  createCollection,
  deleteWallpapers,
  duplicateWallpaper,
  exportWallpaper,
  regenerateThumbnail,
  removeFromCollection,
  renameWallpaper,
  revealWallpaper,
  setFavorite,
} from "@/utils/actions";
import type { Collection, DisplaySnapshot, Wallpaper } from "@/utils/types";

export function monitorLabel(snapshot: DisplaySnapshot, monitorId: string): string {
  const index = snapshot.monitors.findIndex((m) => m.id === monitorId);
  const monitor = snapshot.monitors[index];
  const base = tr("display.monitor", { index: index + 1 });
  return monitor?.name ? `${base} · ${monitor.name}` : base;
}

/** Context menu for one or more wallpapers. */
export function wallpaperMenu(
  targets: Wallpaper[],
  context: { snapshot: DisplaySnapshot | null; collections: Collection[]; view: LibraryView },
): MenuItem[] {
  const ids = targets.map((w) => w.id);
  const first = targets[0];
  const single = targets.length === 1;
  const { snapshot, collections, view } = context;
  const allFavorite = targets.every((w) => w.favorite);
  const items: MenuItem[] = [];

  if (single) {
    items.push({ label: tr("action.apply"), icon: <ImagePlay size={15} />, onSelect: () => void applyWallpaper(first.id) });
    if (snapshot && snapshot.layout === "per_monitor" && snapshot.monitors.length > 1) {
      items.push({
        label: tr("action.applyTo"),
        icon: <Monitor size={15} />,
        submenu: snapshot.monitors.map((m) => ({
          label: monitorLabel(snapshot, m.id),
          onSelect: () => void applyWallpaper(first.id, m.id),
        })),
      });
    }
    items.push({
      label: tr("action.preview"),
      icon: <Eye size={15} />,
      shortcut: "Space",
      onSelect: () => useUiStore.getState().setPreview(first.id),
    });
    items.push({ separator: true });
  }

  items.push({
    label: allFavorite ? tr("action.unfavorite") : tr("action.favorite"),
    icon: allFavorite ? <HeartOff size={15} /> : <Heart size={15} />,
    onSelect: () => void setFavorite(ids, !allFavorite),
  });
  items.push({
    label: tr("action.addToCollection"),
    icon: <FolderPlus size={15} />,
    submenu: [
      ...collections.map((c) => ({
        label: c.name,
        checked: ids.every((id) => c.wallpaperIds.includes(id)),
        onSelect: () => void addToCollection(c.id, c.name, ids),
      })),
      ...(collections.length ? [{ separator: true }] : []),
      { label: `${tr("sidebar.newCollection")}…`, onSelect: () => void createCollection(ids) },
    ],
  });
  if (view.type === "collection") {
    items.push({
      label: tr("action.removeFromCollection"),
      onSelect: () => void removeFromCollection(view.id, ids),
    });
  }

  if (single) {
    items.push({ separator: true });
    items.push({
      label: tr("action.rename"),
      icon: <Pencil size={15} />,
      shortcut: "F2",
      onSelect: () => void renameWallpaper(first),
    });
    items.push({ label: tr("action.duplicate"), icon: <Copy size={15} />, onSelect: () => void duplicateWallpaper(first.id) });
    items.push({ label: tr("action.export"), icon: <Download size={15} />, onSelect: () => void exportWallpaper(first) });
    items.push(
      first.kind === "url"
        ? { label: tr("action.openSite"), icon: <Globe size={15} />, onSelect: () => void revealWallpaper(first.id) }
        : { label: tr("action.reveal"), icon: <FolderOpen size={15} />, onSelect: () => void revealWallpaper(first.id) },
    );
    if (first.kind !== "url") {
      items.push({
        label: tr("action.regenerate"),
        icon: <RefreshCw size={15} />,
        onSelect: () => void regenerateThumbnail(first.id),
      });
    }
  }

  items.push({ separator: true });
  items.push({
    label: tr("action.delete"),
    icon: <Trash2 size={15} />,
    shortcut: "Del",
    danger: true,
    onSelect: () => void deleteWallpapers(ids),
  });
  return items;
}
