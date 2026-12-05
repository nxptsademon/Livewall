import { motion } from "framer-motion";
import { ChevronDown, Eye, FolderOpen, Globe, Heart, ImagePlay, MoreHorizontal, Pencil, X } from "lucide-react";
import { useEffect, useMemo, useState, type ReactNode } from "react";

import { useLanguage, useT } from "@/i18n";
import { useDisplayStore } from "@/store/display";
import { useLibraryStore } from "@/store/library";
import { useUiStore } from "@/store/ui";
import { applyWallpaper, renameWallpaper, revealWallpaper, setFavorite, updateWallpaper } from "@/utils/actions";
import { cn, formatBytes, formatDate, formatDuration, formatResolution } from "@/utils/format";
import type { Wallpaper } from "@/utils/types";

import { Button, IconButton } from "../ui/Button";
import { KIND_LABEL } from "./kinds";
import { monitorLabel, wallpaperMenu } from "./menu";
import { Thumbnail } from "./Thumbnail";

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex justify-between gap-4 py-1.5 text-xs">
      <span className="shrink-0 text-muted">{label}</span>
      <span className="min-w-0 truncate text-right text-fg">{children}</span>
    </div>
  );
}

function TagEditor({ wallpaper }: { wallpaper: Wallpaper }) {
  const t = useT();
  const [draft, setDraft] = useState("");
  const add = () => {
    const value = draft.trim().replace(/^#/, "");
    setDraft("");
    if (!value || wallpaper.tags.includes(value)) return;
    void updateWallpaper(wallpaper.id, { tags: [...wallpaper.tags, value] });
  };
  return (
    <div className="flex flex-wrap gap-1.5">
      {wallpaper.tags.map((tag) => (
        <span
          key={tag}
          className="group flex h-6 items-center gap-1 rounded-full border border-line bg-panel pr-1 pl-2.5 text-[11px] text-fg"
        >
          #{tag}
          <button
            type="button"
            aria-label={t("action.remove")}
            onClick={() => void updateWallpaper(wallpaper.id, { tags: wallpaper.tags.filter((x) => x !== tag) })}
            className="rounded-full p-0.5 text-subtle hover:bg-hover hover:text-fg"
          >
            <X size={10} />
          </button>
        </span>
      ))}
      <input
        value={draft}
        onChange={(event) => setDraft(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Enter" || event.key === ",") {
            event.preventDefault();
            add();
          }
        }}
        onBlur={add}
        placeholder={`+ ${t("info.addTag")}`}
        className="h-6 w-24 rounded-full bg-transparent px-2 text-[11px] text-fg outline-none placeholder:text-subtle focus:bg-panel"
      />
    </div>
  );
}

/** Text field saved when it loses focus. */
function InlineField({
  value,
  placeholder,
  multiline,
  list,
  onSave,
}: {
  value: string;
  placeholder: string;
  multiline?: boolean;
  list?: string;
  onSave: (value: string) => void;
}) {
  const [draft, setDraft] = useState(value);
  useEffect(() => setDraft(value), [value]);
  const commit = () => draft.trim() !== value && onSave(draft.trim());
  const className =
    "w-full rounded-lg border border-transparent bg-transparent px-2 py-1.5 text-xs text-fg outline-none placeholder:text-subtle transition-colors hover:border-line focus:border-accent focus:bg-panel-solid";
  return multiline ? (
    <textarea
      value={draft}
      rows={3}
      placeholder={placeholder}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={commit}
      className={cn(className, "resize-none leading-relaxed")}
    />
  ) : (
    <input
      value={draft}
      list={list}
      placeholder={placeholder}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={commit}
      onKeyDown={(event) => event.key === "Enter" && (event.target as HTMLInputElement).blur()}
      className={className}
    />
  );
}

export function InfoPanel({ wallpaper, onClose }: { wallpaper: Wallpaper; onClose: () => void }) {
  const t = useT();
  const language = useLanguage();
  const snapshot = useDisplayStore((s) => s.snapshot);
  const wallpapers = useLibraryStore((s) => s.wallpapers);
  const collections = useLibraryStore((s) => s.collections);
  const view = useLibraryStore((s) => s.view);
  const openMenu = useUiStore((s) => s.openMenu);
  const setPreview = useUiStore((s) => s.setPreview);
  const [hovered, setHovered] = useState(false);

  const categories = useMemo(
    () => [...new Set(wallpapers.map((w) => w.category).filter(Boolean))].sort(),
    [wallpapers],
  );
  const multiMonitor = !!snapshot && snapshot.layout === "per_monitor" && snapshot.monitors.length > 1;

  return (
    <motion.aside
      initial={{ opacity: 0, x: 24 }}
      animate={{ opacity: 1, x: 0 }}
      exit={{ opacity: 0, x: 24 }}
      transition={{ type: "spring", stiffness: 380, damping: 36 }}
      className="flex w-[320px] shrink-0 flex-col overflow-hidden rounded-2xl border border-line bg-panel backdrop-blur-xl"
    >
      <div
        className="relative aspect-video shrink-0 cursor-zoom-in overflow-hidden"
        onMouseEnter={() => setHovered(true)}
        onMouseLeave={() => setHovered(false)}
        onClick={() => setPreview(wallpaper.id)}
      >
        <Thumbnail key={wallpaper.id} wallpaper={wallpaper} live={hovered} iconSize={36} />
        <IconButton
          label={t("action.close")}
          size="sm"
          onClick={(event) => {
            event.stopPropagation();
            onClose();
          }}
          className="absolute top-2 right-2 bg-black/40 text-white/90 backdrop-blur-md hover:bg-black/60 hover:text-white"
        >
          <X size={15} />
        </IconButton>
      </div>

      <div key={wallpaper.id} className="min-h-0 flex-1 overflow-y-auto p-4">
        <div className="flex items-start gap-2">
          <h2 className="min-w-0 flex-1 font-display text-base leading-snug font-semibold break-words text-fg">
            {wallpaper.title}
          </h2>
          <IconButton label={t("action.rename")} size="sm" onClick={() => void renameWallpaper(wallpaper)}>
            <Pencil size={14} />
          </IconButton>
        </div>
        <div className="mt-0.5 text-xs text-muted">{t(KIND_LABEL[wallpaper.kind])}</div>

        <div className="mt-4 flex gap-1.5">
          <Button
            variant="primary"
            className="flex-1"
            icon={<ImagePlay size={15} />}
            onClick={() => void applyWallpaper(wallpaper.id)}
          >
            {t("action.apply")}
          </Button>
          {multiMonitor && snapshot && (
            <Button
              aria-label={t("action.applyTo")}
              title={t("action.applyTo")}
              className="px-2"
              onClick={(event) => {
                const rect = event.currentTarget.getBoundingClientRect();
                openMenu(
                  rect.left,
                  rect.bottom + 6,
                  snapshot.monitors.map((m) => ({
                    label: monitorLabel(snapshot, m.id),
                    onSelect: () => void applyWallpaper(wallpaper.id, m.id),
                  })),
                );
              }}
            >
              <ChevronDown size={15} />
            </Button>
          )}
        </div>
        <div className="mt-2 flex gap-1">
          <IconButton
            label={wallpaper.favorite ? t("action.unfavorite") : t("action.favorite")}
            active={wallpaper.favorite}
            onClick={() => void setFavorite([wallpaper.id], !wallpaper.favorite)}
          >
            <Heart size={16} fill={wallpaper.favorite ? "currentColor" : "none"} />
          </IconButton>
          <IconButton label={t("action.preview")} onClick={() => setPreview(wallpaper.id)}>
            <Eye size={16} />
          </IconButton>
          <IconButton
            label={wallpaper.kind === "url" ? t("action.openSite") : t("action.reveal")}
            onClick={() => void revealWallpaper(wallpaper.id)}
          >
            {wallpaper.kind === "url" ? <Globe size={16} /> : <FolderOpen size={16} />}
          </IconButton>
          <div className="flex-1" />
          <IconButton
            label={t("action.edit")}
            onClick={(event) => {
              const rect = event.currentTarget.getBoundingClientRect();
              openMenu(rect.right - 236, rect.bottom + 6, wallpaperMenu([wallpaper], { snapshot, collections, view }));
            }}
          >
            <MoreHorizontal size={16} />
          </IconButton>
        </div>

        <section className="mt-5">
          <h3 className="mb-1 text-[11px] font-semibold tracking-wider text-subtle uppercase">{t("info.details")}</h3>
          <div className="divide-y divide-line">
            {formatResolution(wallpaper) && <Row label={t("info.resolution")}>{formatResolution(wallpaper)}</Row>}
            {wallpaper.fps && <Row label={t("info.frameRate")}>{t("info.fps", { fps: Math.round(wallpaper.fps) })}</Row>}
            {formatDuration(wallpaper.durationMs) && (
              <Row label={t("info.duration")}>{formatDuration(wallpaper.durationMs)}</Row>
            )}
            {wallpaper.codec && <Row label={t("info.codec")}>{wallpaper.codec}</Row>}
            {wallpaper.kind !== "url" && <Row label={t("info.size")}>{formatBytes(wallpaper.fileSize, language)}</Row>}
            <Row label={t("info.imported")}>{formatDate(wallpaper.importedAt, language)}</Row>
            <Row label={t("info.lastUsed")}>{formatDate(wallpaper.lastUsedAt, language) ?? t("info.never")}</Row>
            <Row label={t("info.uses")}>{wallpaper.useCount}</Row>
            {wallpaper.author && <Row label={t("info.author")}>{wallpaper.author}</Row>}
          </div>
        </section>

        <section className="mt-5">
          <h3 className="mb-1 text-[11px] font-semibold tracking-wider text-subtle uppercase">{t("info.category")}</h3>
          <InlineField
            value={wallpaper.category}
            placeholder={t("info.noCategory")}
            list="lw-categories"
            onSave={(category) => void updateWallpaper(wallpaper.id, { category })}
          />
          <datalist id="lw-categories">
            {categories.map((c) => (
              <option key={c} value={c} />
            ))}
          </datalist>
        </section>

        <section className="mt-4">
          <h3 className="mb-1.5 text-[11px] font-semibold tracking-wider text-subtle uppercase">{t("info.tags")}</h3>
          <TagEditor wallpaper={wallpaper} />
        </section>

        <section className="mt-4">
          <h3 className="mb-1 text-[11px] font-semibold tracking-wider text-subtle uppercase">{t("info.description")}</h3>
          <InlineField
            value={wallpaper.description}
            placeholder="—"
            multiline
            onSave={(description) => void updateWallpaper(wallpaper.id, { description })}
          />
        </section>

        <section className="mt-4">
          <h3 className="mb-1 text-[11px] font-semibold tracking-wider text-subtle uppercase">{t("info.location")}</h3>
          <p className="text-[11px] leading-relaxed break-all text-muted select-text">{wallpaper.location}</p>
        </section>
      </div>
    </motion.aside>
  );
}
