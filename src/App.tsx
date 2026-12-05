import { AnimatePresence, MotionConfig, motion } from "framer-motion";

import { ContextMenu } from "@/components/ContextMenu";
import { DialogHost } from "@/components/DialogHost";
import { DropOverlay } from "@/components/DropOverlay";
import { ImportStatus } from "@/components/ImportStatus";
import { Sidebar } from "@/components/Sidebar";
import { TitleBar } from "@/components/TitleBar";
import { Toasts } from "@/components/Toasts";
import { useBackendEvents } from "@/hooks/useBackendEvents";
import { useDragDrop } from "@/hooks/useDragDrop";
import { useTheme } from "@/hooks/useTheme";
import { DisplayPage } from "@/pages/DisplayPage";
import { LibraryPage } from "@/pages/LibraryPage";
import { SettingsPage } from "@/pages/SettingsPage";
import { useUiStore } from "@/store/ui";

export function App() {
  const { reduceMotion } = useTheme();
  useBackendEvents();
  const dragging = useDragDrop();
  const page = useUiStore((s) => s.page);

  return (
    <MotionConfig reducedMotion={reduceMotion ? "always" : "user"}>
      <div
        className="flex h-full flex-col text-fg"
        onContextMenu={(event) => {
          // Suppress the browser menu except in text fields.
          const target = event.target as HTMLElement;
          if (!target.closest("input, textarea")) event.preventDefault();
        }}
      >
        <TitleBar />
        <div className="flex min-h-0 flex-1">
          <Sidebar />
          <main className="relative min-w-0 flex-1">
            <AnimatePresence mode="wait" initial={false}>
              <motion.div
                key={page}
                className="absolute inset-0"
                initial={{ opacity: 0, y: 8 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: -4 }}
                transition={{ duration: 0.18, ease: [0.2, 0.8, 0.2, 1] }}
              >
                {page === "library" && <LibraryPage />}
                {page === "display" && <DisplayPage />}
                {page === "settings" && <SettingsPage />}
              </motion.div>
            </AnimatePresence>
          </main>
        </div>
      </div>
      <ContextMenu />
      <DialogHost />
      <ImportStatus />
      <Toasts />
      <DropOverlay active={dragging} />
    </MotionConfig>
  );
}
