import { AnimatePresence, motion } from "framer-motion";
import { FilePlus2, FolderPlus, Globe, ImagePlus, Monitor, SearchX, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef } from "react";

import { InfoPanel } from "@/components/library/InfoPanel";
import { isTyping, LibraryToolbar } from "@/components/library/LibraryToolbar";
import { monitorLabel, wallpaperMenu } from "@/components/library/menu";
import { PreviewModal } from "@/components/library/PreviewModal";
import { WallpaperCard } from "@/components/library/WallpaperCard";
import { Button } from "@/components/ui/Button";
import { useT } from "@/i18n";
import { activeWallpaperIds, useDisplayStore } from "@/store/display";
import { filterWallpapers, useLibraryStore } from "@/store/library";
import { useUiStore } from "@/store/ui";
import { addUrl, applyWallpaper, deleteWallpapers, importFiles, importFolder, renameWallpaper } from "@/utils/actions";

function EmptyLibrary() {
  const t = useT();
  return (
    <div className="flex h-full flex-col items-center justify-center p-10 text-center">
      <motion.div
        initial={{ scale: 0.9, opacity: 0 }}
        animate={{ scale: 1, opacity: 1 }}
        className="flex size-20 items-center justify-center rounded-3xl bg-accent/12 text-accent"
      >
        <ImagePlus size={36} />
      </motion.div>
      <h2 className="mt-6 font-display text-xl font-semibold text-fg">{t("library.emptyTitle")}</h2>
      <p className="mt-2 max-w-sm text-sm leading-relaxed text-muted">{t("library.emptyBody")}</p>
      <div className="mt-6 flex gap-2">
        <Button variant="primary" icon={<FilePlus2 size={15} />} onClick={() => void importFiles()}>
          {t("library.importFiles")}
        </Button>
        <Button icon={<FolderPlus size={15} />} onClick={() => void importFolder()}>
          {t("library.importFolder")}
        </Button>
        <Button icon={<Globe size={15} />} onClick={() => void addUrl()}>
          {t("library.addUrl")}
        </Button>
      </div>
    </div>
  );
}

export function LibraryPage() {
  const t = useT();
  const wallpapers = useLibraryStore((s) => s.wallpapers);
  const collections = useLibraryStore((s) => s.collections);
  const loaded = useLibraryStore((s) => s.loaded);
  const view = useLibraryStore((s) => s.view);
  const search = useLibraryStore((s) => s.search);
  const kind = useLibraryStore((s) => s.kind);
  const tag = useLibraryStore((s) => s.tag);
  const sort = useLibraryStore((s) => s.sort);
  const cardSize = useLibraryStore((s) => s.cardSize);
  const selection = useLibraryStore((s) => s.selection);
  const focusedId = useLibraryStore((s) => s.focusedId);
  const select = useLibraryStore((s) => s.select);
  const setSelection = useLibraryStore((s) => s.setSelection);
  const setFocused = useLibraryStore((s) => s.setFocused);
  const snapshot = useDisplayStore((s) => s.snapshot);
  const openMenu = useUiStore((s) => s.openMenu);
  const setPreview = useUiStore((s) => s.setPreview);
  const pickingFor = useUiStore((s) => s.pickingFor);
  const pickFor = useUiStore((s) => s.pickFor);
  const gridRef = useRef<HTMLDivElement>(null);

  const list = useMemo(
    () => filterWallpapers(wallpapers, collections, { view, search, kind, tag, sort }),
    [wallpapers, collections, view, search, kind, tag, sort],
  );
  const ordered = useMemo(() => list.map((w) => w.id), [list]);
  const selected = useMemo(() => new Set(selection), [selection]);
  const active = useMemo(() => activeWallpaperIds(snapshot), [snapshot]);
  const tags = useMemo(() => [...new Set(wallpapers.flatMap((w) => w.tags))].sort(), [wallpapers]);
  const focused = wallpapers.find((w) => w.id === focusedId) ?? null;

  const title = useMemo(() => {
    switch (view.type) {
      case "favorites":
        return t("sidebar.favorites");
      case "recent":
        return t("sidebar.recent");
      case "category":
        return view.value;
      case "collection":
        return collections.find((c) => c.id === view.id)?.name ?? t("sidebar.collections");
      default:
        return t("sidebar.all");
    }
  }, [view, collections, t]);

  const onSelect = useCallback(
    (id: string, event: React.MouseEvent) => {
      select(id, event.shiftKey ? "range" : event.ctrlKey || event.metaKey ? "toggle" : "single", ordered);
    },
    [select, ordered],
  );
  const onOpen = useCallback((id: string) => void applyWallpaper(id), []);
  const onMenu = useCallback(
    (id: string, event: React.MouseEvent) => {
      const state = useLibraryStore.getState();
      let ids = state.selection;
      if (!ids.includes(id)) {
        state.select(id, "single", ordered);
        ids = [id];
      }
      const targets = state.wallpapers.filter((w) => ids.includes(w.id));
      openMenu(
        event.clientX,
        event.clientY,
        wallpaperMenu(targets, { snapshot: useDisplayStore.getState().snapshot, collections: state.collections, view: state.view }),
      );
    },
    [openMenu, ordered],
  );

  // Keyboard: arrows move, Enter applies, Space previews, F2 renames,
  // Delete removes, Ctrl+A selects all, Escape clears.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (isTyping(event) || useUiStore.getState().dialog || useUiStore.getState().previewId) return;
      const state = useLibraryStore.getState();
      const current = state.focusedId ? ordered.indexOf(state.focusedId) : -1;
      const columns = (() => {
        const grid = gridRef.current;
        if (!grid) return 1;
        return getComputedStyle(grid).gridTemplateColumns.split(" ").length || 1;
      })();
      const move = (delta: number) => {
        if (!ordered.length) return;
        const next = Math.max(0, Math.min(ordered.length - 1, current < 0 ? 0 : current + delta));
        state.select(ordered[next], event.shiftKey ? "range" : "single", ordered);
        gridRef.current?.querySelector(`[data-id="${ordered[next]}"]`)?.scrollIntoView({ block: "nearest" });
        event.preventDefault();
      };
      switch (event.key) {
        case "ArrowRight":
          return move(1);
        case "ArrowLeft":
          return move(-1);
        case "ArrowDown":
          return move(columns);
        case "ArrowUp":
          return move(-columns);
        case "Enter":
          if (state.focusedId) void applyWallpaper(state.focusedId);
          return;
        case " ":
          if (state.focusedId) {
            event.preventDefault();
            setPreview(state.focusedId);
          }
          return;
        case "F2": {
          const target = state.wallpapers.find((w) => w.id === state.focusedId);
          if (target) void renameWallpaper(target);
          return;
        }
        case "Delete":
          if (state.selection.length) void deleteWallpapers(state.selection);
          return;
        case "Escape":
          state.setSelection([]);
          state.setFocused(null);
          return;
        default:
          if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "a") {
            event.preventDefault();
            state.setSelection(ordered);
          }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [ordered, setPreview]);

  if (loaded && wallpapers.length === 0) return <EmptyLibrary />;

  return (
    <div className="flex h-full gap-4 p-5 pt-2">
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="mb-4 flex items-baseline gap-3">
          <h1 className="truncate font-display text-2xl font-semibold tracking-tight text-fg">{title}</h1>
          <span className="text-xs text-subtle">{t("library.count", { count: list.length })}</span>
        </div>

        <AnimatePresence>
          {pickingFor && snapshot && (
            <motion.div
              initial={{ opacity: 0, height: 0 }}
              animate={{ opacity: 1, height: "auto" }}
              exit={{ opacity: 0, height: 0 }}
              className="overflow-hidden"
            >
              <div className="mb-3 flex items-center gap-3 rounded-xl border border-accent/40 bg-accent/10 px-4 py-2.5 text-sm text-fg">
                <Monitor size={16} className="text-accent" />
                <span className="flex-1">
                  {t("display.choose")}: <b>{monitorLabel(snapshot, pickingFor)}</b>
                </span>
                <Button size="sm" variant="ghost" onClick={() => pickFor(null)}>
                  {t("action.cancel")}
                </Button>
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        <LibraryToolbar tags={tags} />

        <AnimatePresence>
          {selection.length > 1 && (
            <motion.div
              initial={{ opacity: 0, y: -6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -6 }}
              className="mt-3 flex items-center gap-2 rounded-xl border border-line bg-panel px-3 py-2 backdrop-blur-xl"
            >
              <span className="flex-1 text-[13px] font-medium text-fg">
                {t("library.selected", { count: selection.length })}
              </span>
              <Button
                size="sm"
                onClick={(event) => {
                  const state = useLibraryStore.getState();
                  const targets = state.wallpapers.filter((w) => state.selection.includes(w.id));
                  openMenu(event.clientX, event.clientY, wallpaperMenu(targets, { snapshot, collections, view }));
                }}
              >
                {t("action.edit")}
              </Button>
              <Button size="sm" variant="danger" icon={<Trash2 size={14} />} onClick={() => void deleteWallpapers(selection)}>
                {t("action.delete")}
              </Button>
              <Button size="sm" variant="ghost" icon={<X size={14} />} onClick={() => setSelection([])}>
                {t("library.clearSelection")}
              </Button>
            </motion.div>
          )}
        </AnimatePresence>

        <div
          className="-mx-2 mt-4 min-h-0 flex-1 overflow-y-auto px-2 pb-6"
          onClick={(event) => {
            if (event.target === event.currentTarget) {
              setSelection([]);
              setFocused(null);
            }
          }}
        >
          {list.length === 0 && loaded ? (
            <div className="flex h-full flex-col items-center justify-center text-center text-muted">
              <SearchX size={36} className="text-subtle" />
              <div className="mt-4 text-sm font-medium text-fg">{t("library.noResults")}</div>
              <div className="mt-1 text-xs">{t("library.noResultsBody")}</div>
            </div>
          ) : (
            <div
              ref={gridRef}
              role="listbox"
              aria-multiselectable="true"
              className="grid gap-x-4 gap-y-5"
              style={{ gridTemplateColumns: `repeat(auto-fill, minmax(${cardSize}px, 1fr))` }}
            >
              {list.map((wallpaper, index) => (
                <WallpaperCard
                  key={wallpaper.id}
                  wallpaper={wallpaper}
                  index={index}
                  selected={selected.has(wallpaper.id)}
                  active={active.has(wallpaper.id)}
                  onSelect={onSelect}
                  onOpen={onOpen}
                  onMenu={onMenu}
                />
              ))}
            </div>
          )}
        </div>
      </div>

      <AnimatePresence mode="popLayout">
        {focused && <InfoPanel key="info" wallpaper={focused} onClose={() => setFocused(null)} />}
      </AnimatePresence>

      <PreviewModal list={list} all={wallpapers} />
    </div>
  );
}
