import { AnimatePresence, motion } from "framer-motion";
import { AlertCircle, CheckCircle2, Info, X } from "lucide-react";

import { useUiStore } from "@/store/ui";

const icons = {
  info: <Info size={18} className="text-accent" />,
  success: <CheckCircle2 size={18} className="text-emerald-500" />,
  error: <AlertCircle size={18} className="text-red-500" />,
};

export function Toasts() {
  const toasts = useUiStore((s) => s.toasts);
  const dismiss = useUiStore((s) => s.dismissToast);
  return (
    <div className="pointer-events-none fixed right-5 bottom-5 z-[60] flex w-[340px] flex-col gap-2">
      <AnimatePresence initial={false}>
        {toasts.map((toast) => (
          <motion.div
            key={toast.id}
            layout
            initial={{ opacity: 0, y: 16, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, x: 40, transition: { duration: 0.16 } }}
            transition={{ type: "spring", stiffness: 420, damping: 32 }}
            className="pointer-events-auto flex items-start gap-3 rounded-xl border border-line bg-elevated p-3.5 shadow-float backdrop-blur-2xl"
            role="status"
          >
            <div className="mt-px shrink-0">{icons[toast.kind]}</div>
            <div className="min-w-0 flex-1">
              <div className="text-[13px] font-semibold text-fg">{toast.title}</div>
              {toast.body && <div className="mt-0.5 text-xs leading-relaxed break-words text-muted">{toast.body}</div>}
            </div>
            <button
              type="button"
              onClick={() => dismiss(toast.id)}
              className="shrink-0 rounded-md p-0.5 text-subtle transition-colors hover:bg-hover hover:text-fg"
              aria-label="Dismiss"
            >
              <X size={14} />
            </button>
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  );
}
