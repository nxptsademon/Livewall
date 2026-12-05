import { motion } from "framer-motion";
import {
  Clock3,
  FolderHeart,
  Heart,
  LayoutGrid,
  Library,
  MonitorSmartphone,
  Plus,
  Settings,
  Tag,
} from "lucide-react";
import { useMemo, type ReactNode } from "react";

import { useT } from "@/i18n";
import { useLibraryStore, type LibraryView } from "@/store/library";
import { useUiStore, type Page } from "@/store/ui";
import { createCollection, deleteCollection, renameCollection } from "@/utils/actions";
import { cn } from "@/utils/format";

import { RendererStatusBadge } from "./RendererStatus";

function NavButton({
  active,
  icon,
  label,
  count,
  onClick,
  onContextMenu,
  layoutId,
}: {
  active: boolean;
  icon: ReactNode;
  label: string;
  count?: number;
  onClick: () => void;
  onContextMenu?: (event: React.MouseEvent) => void;
  layoutId: string;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      onContextMenu={onContextMenu}
      className={cn(
        "group relative flex h-9 w-full items-center gap-3 rounded-lg px-3 text-left text-[13px] transition-colors",
        active ? "bg-hover font-medium text-fg" : "text-muted hover:bg-hover hover:text-fg",
      )}
    >
      {active && (
        <motion.span
          layoutId={layoutId}
          className="absolute top-2 bottom-2 left-0 w-[3px] rounded-full bg-accent"
          transition={{ type: "spring", stiffness: 500, damping: 40 }}
        />
      )}
      <span className={cn("shrink-0", active ? "text-accent" : "text-muted group-hover:text-fg")}>{icon}</span>
      <span className="min-w-0 flex-1 truncate">{label}</span>
      {count !== undefined && <span className="text-[11px] text-subtle tabular-nums">{count}</span>}
    </button>
  );
}

function sameView(a: LibraryView, b: LibraryView): boolean {
  if (a.type !== b.type) return false;
  if (a.type === "category" && b.type === "category") return a.value === b.value;
  if (a.type === "collection" && b.type === "collection") return a.id === b.id;
  return true;
}

export function Sidebar() {
  const t = useT();
  const page = useUiStore((s) => s.page);
  const setPage = useUiStore((s) => s.setPage);
  const openMenu = useUiStore((s) => s.openMenu);
  const wallpapers = useLibraryStore((s) => s.wallpapers);
  const collections = useLibraryStore((s) => s.collections);
  const view = useLibraryStore((s) => s.view);
  const setView = useLibraryStore((s) => s.setView);

  const counts = useMemo(() => {
    const categories = new Map<string, number>();
    let favorites = 0;
    let recent = 0;
    for (const w of wallpapers) {
      if (w.favorite) favorites++;
      if (w.lastUsedAt) recent++;
      if (w.category) categories.set(w.category, (categories.get(w.category) ?? 0) + 1);
    }
    return {
      favorites,
      recent,
      categories: [...categories.entries()].sort((a, b) => a[0].localeCompare(b[0])),
    };
  }, [wallpapers]);

  const pages: { id: Page; label: string; icon: ReactNode }[] = [
    { id: "library", label: t("nav.library"), icon: <Library size={17} /> },
    { id: "display", label: t("nav.display"), icon: <MonitorSmartphone size={17} /> },
    { id: "settings", label: t("nav.settings"), icon: <Settings size={17} /> },
  ];

  const showView = (next: LibraryView) => {
    setView(next);
    setPage("library");
  };
  const viewActive = (candidate: LibraryView) => page === "library" && sameView(view, candidate);

  return (
    <aside className="flex w-60 shrink-0 flex-col px-3 pb-3">
      <nav className="space-y-0.5">
        {pages.map((p) => (
          <NavButton
            key={p.id}
            layoutId="nav-page"
            active={page === p.id}
            icon={p.icon}
            label={p.label}
            onClick={() => setPage(p.id)}
          />
        ))}
      </nav>

      <div className="mt-4 min-h-0 flex-1 space-y-0.5 overflow-y-auto border-t border-line pt-4">
        <NavButton
          layoutId="nav-view"
          active={viewActive({ type: "all" })}
          icon={<LayoutGrid size={16} />}
          label={t("sidebar.all")}
          count={wallpapers.length}
          onClick={() => showView({ type: "all" })}
        />
        <NavButton
          layoutId="nav-view"
          active={viewActive({ type: "favorites" })}
          icon={<Heart size={16} />}
          label={t("sidebar.favorites")}
          count={counts.favorites}
          onClick={() => showView({ type: "favorites" })}
        />
        <NavButton
          layoutId="nav-view"
          active={viewActive({ type: "recent" })}
          icon={<Clock3 size={16} />}
          label={t("sidebar.recent")}
          count={counts.recent}
          onClick={() => showView({ type: "recent" })}
        />

        {counts.categories.length > 0 && (
          <>
            <div className="px-3 pt-4 pb-1 text-[11px] font-semibold tracking-wider text-subtle uppercase">
              {t("sidebar.categories")}
            </div>
            {counts.categories.map(([name, count]) => (
              <NavButton
                key={name}
                layoutId="nav-view"
                active={viewActive({ type: "category", value: name })}
                icon={<Tag size={15} />}
                label={name}
                count={count}
                onClick={() => showView({ type: "category", value: name })}
              />
            ))}
          </>
        )}

        <div className="flex items-center justify-between px-3 pt-4 pb-1">
          <span className="text-[11px] font-semibold tracking-wider text-subtle uppercase">
            {t("sidebar.collections")}
          </span>
          <button
            type="button"
            title={t("sidebar.newCollection")}
            aria-label={t("sidebar.newCollection")}
            onClick={() => void createCollection()}
            className="rounded-md p-0.5 text-subtle transition-colors hover:bg-hover hover:text-fg"
          >
            <Plus size={14} />
          </button>
        </div>
        {collections.map((collection) => (
          <NavButton
            key={collection.id}
            layoutId="nav-view"
            active={viewActive({ type: "collection", id: collection.id })}
            icon={<FolderHeart size={15} />}
            label={collection.name}
            count={collection.wallpaperIds.length}
            onClick={() => showView({ type: "collection", id: collection.id })}
            onContextMenu={(event) => {
              event.preventDefault();
              openMenu(event.clientX, event.clientY, [
                { label: t("action.rename"), onSelect: () => void renameCollection(collection.id, collection.name) },
                { separator: true },
                { label: t("action.delete"), danger: true, onSelect: () => void deleteCollection(collection.id) },
              ]);
            }}
          />
        ))}
      </div>

      <RendererStatusBadge />
    </aside>
  );
}
