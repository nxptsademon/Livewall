import { AnimatePresence, motion } from "framer-motion";
import { RotateCcw } from "lucide-react";

import { useT, type MessageKey } from "@/i18n";
import { useDisplayStore } from "@/store/display";
import { api } from "@/utils/api";
import { cn } from "@/utils/format";

/** Compact renderer and pause state, shown at the bottom of the sidebar. */
export function RendererStatusBadge() {
  const t = useT();
  const snapshot = useDisplayStore((s) => s.snapshot);
  if (!snapshot) return null;

  const { renderer, reasons } = snapshot;
  const failed = renderer.state === "failed" || renderer.state === "stopped";
  const busy = renderer.state === "starting" || renderer.state === "restarting";
  const paused = snapshot.userPaused || snapshot.systemPaused;

  const dot = failed ? "bg-red-500" : busy ? "bg-amber-400 animate-pulse" : paused ? "bg-amber-400" : "bg-emerald-500";
  const title = failed
    ? t("status.failed")
    : busy
      ? t(renderer.state === "starting" ? "status.starting" : "status.restarting")
      : paused
        ? t("status.paused")
        : t("status.running");

  const shownReasons = snapshot.userPaused ? (["user_paused", ...reasons] as const) : reasons;

  return (
    <div className="mt-3 rounded-xl border border-line bg-panel p-3 backdrop-blur-xl">
      <div className="flex items-center gap-2">
        <span className={cn("size-2 shrink-0 rounded-full", dot)} />
        <span className="min-w-0 flex-1 truncate text-xs font-medium text-fg">{title}</span>
        {failed && (
          <button
            type="button"
            onClick={() => void api.restartRenderer()}
            className="flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-medium text-accent hover:bg-hover"
          >
            <RotateCcw size={12} />
            {t("status.restart")}
          </button>
        )}
      </div>
      {renderer.state === "failed" && (
        <p className="mt-1.5 line-clamp-3 text-[11px] leading-relaxed text-muted">{renderer.message}</p>
      )}
      <AnimatePresence initial={false}>
        {!failed && shownReasons.length > 0 && (
          <motion.ul
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            className="overflow-hidden"
          >
            {[...new Set(shownReasons)].slice(0, 3).map((reason) => (
              <li key={reason} className="mt-1.5 truncate text-[11px] text-muted">
                {t(`reason.${reason}` as MessageKey)}
              </li>
            ))}
          </motion.ul>
        )}
      </AnimatePresence>
      {snapshot.adapter && !failed && (
        <div className="mt-1.5 truncate text-[11px] text-subtle" title={snapshot.adapter.name}>
          {snapshot.adapter.name}
        </div>
      )}
    </div>
  );
}
