import { motion } from "framer-motion";
import { useMemo } from "react";

import { useT } from "@/i18n";
import { cn, thumbnailUrl } from "@/utils/format";
import type { DisplaySnapshot, Rect, Wallpaper } from "@/utils/types";

interface MonitorMapProps {
  snapshot: DisplaySnapshot;
  wallpapers: Map<string, Wallpaper>;
  target: string | null;
  onSelect: (monitorId: string | null) => void;
}

const MAP_HEIGHT = 220;

/** Monitors drawn to scale, showing what each one displays. */
export function MonitorMap({ snapshot, wallpapers, target, onSelect }: MonitorMapProps) {
  const t = useT();
  const { monitors, layout } = snapshot;

  const bounds = useMemo<Rect>(() => {
    if (!monitors.length) return { x: 0, y: 0, width: 1, height: 1 };
    const left = Math.min(...monitors.map((m) => m.rect.x));
    const top = Math.min(...monitors.map((m) => m.rect.y));
    const right = Math.max(...monitors.map((m) => m.rect.x + m.rect.width));
    const bottom = Math.max(...monitors.map((m) => m.rect.y + m.rect.height));
    return { x: left, y: top, width: right - left, height: bottom - top };
  }, [monitors]);

  const scale = MAP_HEIGHT / bounds.height;
  const width = Math.min(bounds.width * scale, 760);
  const fitScale = width / bounds.width;
  const gap = 6;
  const spanUrl = layout === "span" && snapshot.shared ? wallpapers.get(snapshot.shared.wallpaperId) : undefined;
  const spanImage = spanUrl ? thumbnailUrl(spanUrl) : null;

  return (
    <div className="flex justify-center py-4">
      <div className="relative" style={{ width, height: bounds.height * fitScale }}>
        {monitors.map((monitor, index) => {
          const assignment = snapshot.assignments[monitor.id];
          const wallpaper = assignment ? wallpapers.get(assignment.wallpaperId) : undefined;
          const image = layout === "span" ? spanImage : wallpaper ? thumbnailUrl(wallpaper) : null;
          const left = (monitor.rect.x - bounds.x) * fitScale;
          const top = (monitor.rect.y - bounds.y) * fitScale;
          const w = monitor.rect.width * fitScale;
          const h = monitor.rect.height * fitScale;
          const selected = target === monitor.id;
          const suspended = snapshot.suspended.all || snapshot.suspended.monitors.includes(monitor.id);
          return (
            <motion.button
              key={monitor.id}
              type="button"
              layout
              onClick={() => onSelect(selected ? null : monitor.id)}
              className={cn(
                "absolute overflow-hidden rounded-lg border-2 bg-black/40 text-left shadow-lg transition-[border-color,box-shadow]",
                selected ? "border-accent shadow-accent/30" : "border-white/10 hover:border-white/30",
              )}
              style={{ left: left + gap / 2, top: top + gap / 2, width: w - gap, height: h - gap }}
              title={monitor.name}
            >
              {image && (
                <div
                  className={cn("absolute inset-0 bg-cover bg-center transition-opacity", suspended && "opacity-50")}
                  style={
                    layout === "span"
                      ? {
                          backgroundImage: `url("${image}")`,
                          backgroundSize: `${bounds.width * fitScale}px ${bounds.height * fitScale}px`,
                          backgroundPosition: `${-left - gap / 2}px ${-top - gap / 2}px`,
                        }
                      : { backgroundImage: `url("${image}")` }
                  }
                />
              )}
              {!image && (
                <div className="absolute inset-0 flex items-center justify-center text-[11px] text-white/50">
                  {t("display.nothing")}
                </div>
              )}
              <div className="absolute inset-x-0 bottom-0 flex items-center gap-1.5 bg-gradient-to-t from-black/70 to-transparent px-2 pt-4 pb-1.5">
                <span className="flex size-5 items-center justify-center rounded-md bg-white/90 text-[11px] font-bold text-black">
                  {index + 1}
                </span>
                <span className="min-w-0 flex-1 truncate text-[11px] font-medium text-white/90">
                  {monitor.name || monitor.deviceName}
                </span>
                {monitor.primary && (
                  <span className="rounded bg-white/20 px-1 text-[9px] font-semibold tracking-wide text-white uppercase">
                    {t("display.primary")}
                  </span>
                )}
              </div>
            </motion.button>
          );
        })}
      </div>
    </div>
  );
}
