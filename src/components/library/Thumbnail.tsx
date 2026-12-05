import { useEffect, useState } from "react";

import { cn, fileUrl, thumbnailUrl } from "@/utils/format";
import type { Wallpaper } from "@/utils/types";

import { KIND_GRADIENT, kindIcon } from "./kinds";

const HOVER_DELAY_MS = 450;

interface ThumbnailProps {
  wallpaper: Wallpaper;
  /** Plays a live preview (video/GIF) after a short hover delay. */
  live?: boolean;
  className?: string;
  iconSize?: number;
}

export function Thumbnail({ wallpaper, live, className, iconSize = 28 }: ThumbnailProps) {
  const src = thumbnailUrl(wallpaper);
  const [failed, setFailed] = useState(false);
  const [showLive, setShowLive] = useState(false);
  const [liveReady, setLiveReady] = useState(false);
  const previewable = wallpaper.kind === "video" || wallpaper.kind === "gif";

  useEffect(() => setFailed(false), [src]);

  useEffect(() => {
    if (!live || !previewable) {
      setShowLive(false);
      setLiveReady(false);
      return;
    }
    const timer = window.setTimeout(() => setShowLive(true), HOVER_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [live, previewable]);

  return (
    <div className={cn("relative h-full w-full overflow-hidden bg-black/20", className)}>
      {src && !failed ? (
        <img
          src={src}
          alt=""
          loading="lazy"
          decoding="async"
          draggable={false}
          onError={() => setFailed(true)}
          className="h-full w-full object-cover"
        />
      ) : (
        <div
          className={cn(
            "flex h-full w-full items-center justify-center bg-gradient-to-br text-white/90",
            KIND_GRADIENT[wallpaper.kind],
          )}
        >
          {kindIcon(wallpaper.kind, iconSize)}
        </div>
      )}
      {showLive && wallpaper.kind === "video" && (
        <video
          src={fileUrl(wallpaper.location)}
          muted
          autoPlay
          loop
          playsInline
          preload="auto"
          onPlaying={() => setLiveReady(true)}
          className={cn(
            "absolute inset-0 h-full w-full object-cover transition-opacity duration-300",
            liveReady ? "opacity-100" : "opacity-0",
          )}
        />
      )}
      {showLive && wallpaper.kind === "gif" && (
        <img
          src={fileUrl(wallpaper.location)}
          alt=""
          draggable={false}
          onLoad={() => setLiveReady(true)}
          className={cn(
            "absolute inset-0 h-full w-full object-cover transition-opacity duration-300",
            liveReady ? "opacity-100" : "opacity-0",
          )}
        />
      )}
    </div>
  );
}
