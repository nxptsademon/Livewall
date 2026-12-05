import { getCurrentWindow } from "@tauri-apps/api/window";
import { Minus, Pause, Play, SkipForward, Square, Volume2, VolumeX, X } from "lucide-react";
import { useEffect, useState } from "react";

import logo from "@/assets/logo.png";
import { useT } from "@/i18n";
import { useDisplayStore } from "@/store/display";
import { api } from "@/utils/api";
import { cn } from "@/utils/format";

import { IconButton } from "./ui/Button";

function RestoreIcon() {
  return (
    <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1">
      <rect x="0.5" y="2.5" width="7" height="7" rx="1" />
      <path d="M2.5 2.5V1.5a1 1 0 0 1 1-1h5a1 1 0 0 1 1 1v5a1 1 0 0 1-1 1h-1" />
    </svg>
  );
}

function CaptionButton({
  label,
  onClick,
  close,
  children,
}: {
  label: string;
  onClick: () => void;
  close?: boolean;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      onClick={onClick}
      className={cn(
        "flex h-full w-[46px] items-center justify-center text-fg/80 transition-colors duration-100",
        close ? "hover:bg-[#c42b1c] hover:text-white active:bg-[#c42b1c]/80" : "hover:bg-hover active:bg-press",
      )}
    >
      {children}
    </button>
  );
}

export function TitleBar() {
  const t = useT();
  const window = getCurrentWindow();
  const [maximized, setMaximized] = useState(false);
  const snapshot = useDisplayStore((s) => s.snapshot);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void window.isMaximized().then(setMaximized);
    void window
      .onResized(() => {
        void window.isMaximized().then(setMaximized);
      })
      .then((fn) => (unlisten = fn));
    return () => unlisten?.();
  }, [window]);

  const paused = snapshot?.userPaused ?? false;
  const muted = snapshot?.muted ?? true;
  const hasWallpaper = !!snapshot && (Object.keys(snapshot.assignments).length > 0 || !!snapshot.shared);

  return (
    <header data-tauri-drag-region className="relative z-30 flex h-11 shrink-0 items-center">
      <div data-tauri-drag-region className="flex items-center gap-2.5 pl-4">
        <img src={logo} alt="" className="pointer-events-none size-[18px]" draggable={false} />
        <span data-tauri-drag-region className="text-[13px] font-semibold tracking-tight text-fg/90">
          LiveWall
        </span>
      </div>

      <div data-tauri-drag-region className="flex flex-1 items-center justify-center gap-1">
        {hasWallpaper && (
          <div className="flex items-center gap-0.5 rounded-xl border border-line bg-panel px-1 py-0.5 backdrop-blur-xl">
            <IconButton
              size="sm"
              label={paused ? t("titlebar.resume") : t("titlebar.pause")}
              onClick={() => void api.setPaused(!paused)}
            >
              {paused ? <Play size={15} /> : <Pause size={15} />}
            </IconButton>
            <IconButton
              size="sm"
              label={muted ? t("titlebar.unmute") : t("titlebar.mute")}
              onClick={() => void api.toggleMute()}
            >
              {muted ? <VolumeX size={15} /> : <Volume2 size={15} />}
            </IconButton>
            <IconButton size="sm" label={t("titlebar.next")} onClick={() => void api.nextWallpaper()}>
              <SkipForward size={15} />
            </IconButton>
          </div>
        )}
      </div>

      <div className="flex h-full items-stretch">
        <CaptionButton label={t("titlebar.minimize")} onClick={() => void window.minimize()}>
          <Minus size={15} strokeWidth={1.25} />
        </CaptionButton>
        <CaptionButton
          label={maximized ? t("titlebar.restore") : t("titlebar.maximize")}
          onClick={() => void window.toggleMaximize()}
        >
          {maximized ? <RestoreIcon /> : <Square size={10} strokeWidth={1.25} />}
        </CaptionButton>
        <CaptionButton label={t("titlebar.close")} onClick={() => void window.close()} close>
          <X size={16} strokeWidth={1.25} />
        </CaptionButton>
      </div>
    </header>
  );
}
