import { Heart, MonitorCheck } from "lucide-react";
import { memo, useState } from "react";

import { useT } from "@/i18n";
import { setFavorite } from "@/utils/actions";
import { cn, formatDuration, formatResolution } from "@/utils/format";
import type { Wallpaper } from "@/utils/types";

import { KIND_LABEL, kindIcon } from "./kinds";
import { Thumbnail } from "./Thumbnail";

interface WallpaperCardProps {
  wallpaper: Wallpaper;
  selected: boolean;
  active: boolean;
  index: number;
  onSelect: (id: string, event: React.MouseEvent) => void;
  onOpen: (id: string) => void;
  onMenu: (id: string, event: React.MouseEvent) => void;
}

export const WallpaperCard = memo(function WallpaperCard({
  wallpaper,
  selected,
  active,
  index,
  onSelect,
  onOpen,
  onMenu,
}: WallpaperCardProps) {
  const t = useT();
  const [hovered, setHovered] = useState(false);
  const duration = formatDuration(wallpaper.durationMs);
  const resolution = formatResolution(wallpaper);

  return (
    <div
      role="option"
      aria-selected={selected}
      tabIndex={-1}
      data-id={wallpaper.id}
      className="lazy-card card-in group flex cursor-default flex-col gap-2 outline-none"
      style={{ animationDelay: `${Math.min(index, 24) * 18}ms` }}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      onClick={(event) => onSelect(wallpaper.id, event)}
      onDoubleClick={() => onOpen(wallpaper.id)}
      onContextMenu={(event) => {
        event.preventDefault();
        onMenu(wallpaper.id, event);
      }}
    >
      <div
        className={cn(
          "relative aspect-video overflow-hidden rounded-xl",
        )}
      >
        <Thumbnail
          wallpaper={wallpaper}
          live={hovered}
          className="transition-transform duration-500 ease-out group-hover:scale-[1.03]"
        />
        <div className="pointer-events-none absolute inset-0 bg-gradient-to-t from-black/45 via-transparent to-black/10 opacity-80" />
        {/* Drawn above the image: cards use paint containment, so an outer ring would be clipped. */}
        <div
          className={cn(
            "pointer-events-none absolute inset-0 z-10 rounded-xl ring-inset transition-shadow duration-150",
            selected ? "ring-[3px] ring-accent" : "ring-1 ring-line",
          )}
        />

        <div className="absolute top-2 left-2 flex items-center gap-1 rounded-md bg-black/45 px-1.5 py-0.5 text-[10px] font-semibold tracking-wide text-white/90 uppercase backdrop-blur-md">
          {kindIcon(wallpaper.kind, 11)}
          {t(KIND_LABEL[wallpaper.kind])}
        </div>

        <button
          type="button"
          aria-label={wallpaper.favorite ? t("action.unfavorite") : t("action.favorite")}
          title={wallpaper.favorite ? t("action.unfavorite") : t("action.favorite")}
          onClick={(event) => {
            event.stopPropagation();
            void setFavorite([wallpaper.id], !wallpaper.favorite);
          }}
          onDoubleClick={(event) => event.stopPropagation()}
          className={cn(
            "absolute top-2 right-2 rounded-md p-1 backdrop-blur-md transition-all duration-150",
            wallpaper.favorite
              ? "bg-black/45 text-rose-400"
              : "bg-black/35 text-white/80 opacity-0 group-hover:opacity-100 hover:text-white",
          )}
        >
          <Heart size={14} fill={wallpaper.favorite ? "currentColor" : "none"} />
        </button>

        {active && (
          <div className="absolute bottom-2 left-2 flex items-center gap-1 rounded-md bg-accent px-1.5 py-0.5 text-[10px] font-semibold text-accent-contrast shadow">
            <MonitorCheck size={11} />
            {t("info.onScreen")}
          </div>
        )}
        {duration && (
          <div className="absolute right-2 bottom-2 rounded-md bg-black/50 px-1.5 py-0.5 text-[10px] font-medium text-white/90 tabular-nums backdrop-blur-md">
            {duration}
          </div>
        )}
      </div>

      <div className="min-w-0 px-0.5">
        <div className="truncate text-[13px] font-medium text-fg" title={wallpaper.title}>
          {wallpaper.title}
        </div>
        <div className="truncate text-[11px] text-subtle">
          {[resolution, wallpaper.category].filter(Boolean).join(" · ") || " "}
        </div>
      </div>
    </div>
  );
});
