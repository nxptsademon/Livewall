import { AnimatePresence, motion } from "framer-motion";
import { Loader2, X } from "lucide-react";

import { useT } from "@/i18n";
import { useLibraryStore } from "@/store/library";
import { api } from "@/utils/api";

export function ImportStatus() {
  const t = useT();
  const progress = useLibraryStore((s) => s.importProgress);
  const visible = !!progress && progress.total > 0;
  const fraction = progress && progress.total > 0 ? progress.processed / progress.total : 0;
  const current = progress?.current?.split(/[\\/]/).pop();

  return (
    <AnimatePresence>
      {visible && (
        <motion.div
          initial={{ opacity: 0, y: 20 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: 20 }}
          className="fixed bottom-5 left-1/2 z-[55] w-[380px] -translate-x-1/2 rounded-xl border border-line bg-elevated p-3.5 shadow-float backdrop-blur-2xl"
        >
          <div className="flex items-center gap-3">
            <Loader2 size={16} className="shrink-0 animate-spin text-accent" />
            <div className="min-w-0 flex-1">
              <div className="text-[13px] font-medium text-fg">
                {t("import.progress", { processed: Math.min(progress.processed + 1, progress.total), total: progress.total })}
              </div>
              {current && <div className="truncate text-[11px] text-muted">{current}</div>}
            </div>
            <button
              type="button"
              onClick={() => void api.cancelImport()}
              className="rounded-md p-1 text-subtle transition-colors hover:bg-hover hover:text-fg"
              aria-label={t("action.cancel")}
              title={t("action.cancel")}
            >
              <X size={14} />
            </button>
          </div>
          <div className="mt-3 h-1 overflow-hidden rounded-full bg-hover">
            <motion.div
              className="h-full rounded-full bg-accent"
              animate={{ width: `${Math.max(4, fraction * 100)}%` }}
              transition={{ ease: "easeOut", duration: 0.3 }}
            />
          </div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
