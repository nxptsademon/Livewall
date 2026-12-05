import { AnimatePresence, motion } from "framer-motion";
import { ChevronLeft, ChevronRight, Globe, ImagePlay, X } from "lucide-react";
import { useEffect } from "react";

import { useT } from "@/i18n";
import { useUiStore } from "@/store/ui";
import { applyWallpaper, revealWallpaper } from "@/utils/actions";
import { fileUrl, thumbnailUrl } from "@/utils/format";
import type { Wallpaper } from "@/utils/types";

import { Button, IconButton } from "../ui/Button";
import { KIND_LABEL } from "./kinds";
import { Thumbnail } from "./Thumbnail";

/**
 * URL for an HTML file that keeps folder structure, so relative links to
 * scripts, styles and images inside the wallpaper folder resolve.
 */
function folderUrl(path: string): string {
  const segments = path.replace(/\\/g, "/").split("/").map(encodeURIComponent);
  return `http://asset.localhost/${segments.join("/")}`;
}

function PreviewContent({ wallpaper }: { wallpaper: Wallpaper }) {
  const t = useT();
  switch (wallpaper.kind) {
    case "video":
      return (
        <video
          key={wallpaper.id}
          src={fileUrl(wallpaper.location)}
          autoPlay
          loop
          controls
          muted={wallpaper.settings.playback.muted}
          className="max-h-full max-w-full rounded-lg shadow-2xl"
        />
      );
    case "gif":
    case "image":
      return (
        <img
          key={wallpaper.id}
          src={fileUrl(wallpaper.location)}
          alt={wallpaper.title}
          className="max-h-full max-w-full rounded-lg object-contain shadow-2xl"
          draggable={false}
        />
      );
    case "web":
      return (
        <iframe
          key={wallpaper.id}
          title={wallpaper.title}
          src={folderUrl(wallpaper.location)}
          sandbox="allow-scripts allow-same-origin"
          className="aspect-video h-auto max-h-full w-full max-w-6xl rounded-lg border-0 bg-black shadow-2xl"
        />
      );
    case "url":
      return (
        <div className="flex h-full w-full max-w-6xl flex-col gap-3">
          <iframe
            key={wallpaper.id}
            title={wallpaper.title}
            src={wallpaper.location}
            sandbox="allow-scripts allow-same-origin allow-forms"
            referrerPolicy="no-referrer"
            className="min-h-0 w-full flex-1 rounded-lg border-0 bg-white shadow-2xl"
          />
          <p className="text-center text-xs text-white/60">{t("preview.url")}</p>
        </div>
      );
    case "shader":
      return (
        <div className="flex max-w-3xl flex-col items-center gap-4">
          <div className="aspect-video w-full overflow-hidden rounded-lg shadow-2xl">
            {thumbnailUrl(wallpaper) ? (
              <img src={thumbnailUrl(wallpaper)!} alt="" className="h-full w-full object-cover" />
            ) : (
              <Thumbnail wallpaper={wallpaper} iconSize={48} />
            )}
          </div>
          <p className="max-w-lg text-center text-sm text-white/70">{t("preview.shader")}</p>
        </div>
      );
  }
}

/** Fullscreen preview; arrow keys step through `list` (or `all` when the
 * previewed wallpaper is filtered out of the current view). */
export function PreviewModal({ list: visible, all }: { list: Wallpaper[]; all: Wallpaper[] }) {
  const t = useT();
  const previewId = useUiStore((s) => s.previewId);
  const setPreview = useUiStore((s) => s.setPreview);
  const list = visible.some((w) => w.id === previewId) ? visible : all;
  const index = list.findIndex((w) => w.id === previewId);
  const wallpaper = index >= 0 ? list[index] : null;

  useEffect(() => {
    if (!wallpaper) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape" || event.key === " ") {
        event.preventDefault();
        event.stopPropagation();
        setPreview(null);
      } else if (event.key === "ArrowRight" && index < list.length - 1) {
        setPreview(list[index + 1].id);
      } else if (event.key === "ArrowLeft" && index > 0) {
        setPreview(list[index - 1].id);
      } else if (event.key === "Enter") {
        setPreview(null);
        void applyWallpaper(wallpaper.id);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [wallpaper, index, list, setPreview]);

  return (
    <AnimatePresence>
      {wallpaper && (
        <motion.div
          className="fixed inset-0 z-50 flex flex-col bg-black/90 backdrop-blur-md"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.18 }}
        >
          <div className="flex h-14 shrink-0 items-center gap-3 px-5">
            <div className="min-w-0 flex-1">
              <div className="truncate text-sm font-semibold text-white">{wallpaper.title}</div>
              <div className="text-xs text-white/55">
                {t(KIND_LABEL[wallpaper.kind])} · {index + 1} / {list.length}
              </div>
            </div>
            {wallpaper.kind === "url" && (
              <Button
                variant="ghost"
                className="text-white hover:bg-white/10"
                icon={<Globe size={15} />}
                onClick={() => void revealWallpaper(wallpaper.id)}
              >
                {t("action.openSite")}
              </Button>
            )}
            <Button
              variant="primary"
              icon={<ImagePlay size={15} />}
              onClick={() => {
                setPreview(null);
                void applyWallpaper(wallpaper.id);
              }}
            >
              {t("action.apply")}
            </Button>
            <IconButton
              label={t("action.close")}
              onClick={() => setPreview(null)}
              className="text-white/80 hover:bg-white/10 hover:text-white"
            >
              <X size={18} />
            </IconButton>
          </div>

          <div className="relative flex min-h-0 flex-1 items-center justify-center px-20 pb-10">
            <motion.div
              key={wallpaper.id}
              initial={{ opacity: 0, scale: 0.98 }}
              animate={{ opacity: 1, scale: 1 }}
              transition={{ duration: 0.2 }}
              className="flex h-full w-full items-center justify-center"
            >
              <PreviewContent wallpaper={wallpaper} />
            </motion.div>
            {index > 0 && (
              <button
                type="button"
                aria-label="Previous"
                onClick={() => setPreview(list[index - 1].id)}
                className="absolute top-1/2 left-5 -translate-y-1/2 rounded-full bg-white/10 p-2.5 text-white/80 transition-colors hover:bg-white/20 hover:text-white"
              >
                <ChevronLeft size={20} />
              </button>
            )}
            {index < list.length - 1 && (
              <button
                type="button"
                aria-label="Next"
                onClick={() => setPreview(list[index + 1].id)}
                className="absolute top-1/2 right-5 -translate-y-1/2 rounded-full bg-white/10 p-2.5 text-white/80 transition-colors hover:bg-white/20 hover:text-white"
              >
                <ChevronRight size={20} />
              </button>
            )}
          </div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
