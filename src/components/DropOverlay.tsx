import { AnimatePresence, motion } from "framer-motion";
import { Download } from "lucide-react";

import { useT } from "@/i18n";

export function DropOverlay({ active }: { active: boolean }) {
  const t = useT();
  return (
    <AnimatePresence>
      {active && (
        <motion.div
          className="pointer-events-none fixed inset-0 z-[80] flex items-center justify-center bg-black/35 p-8 backdrop-blur-sm"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.15 }}
        >
          <motion.div
            initial={{ scale: 0.95 }}
            animate={{ scale: 1 }}
            exit={{ scale: 0.95 }}
            className="flex h-full max-h-[420px] w-full max-w-[640px] flex-col items-center justify-center rounded-3xl border-2 border-dashed border-accent bg-elevated/90 text-center shadow-float"
          >
            <div className="flex size-16 items-center justify-center rounded-2xl bg-accent/15 text-accent">
              <Download size={30} />
            </div>
            <div className="mt-5 font-display text-xl font-semibold text-fg">{t("library.dropTitle")}</div>
            <div className="mt-1.5 text-sm text-muted">{t("library.dropBody")}</div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
