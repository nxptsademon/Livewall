import { Code2, Film, Globe, Image as ImageIcon, Sparkles, Wand2 } from "lucide-react";
import type { ReactNode } from "react";

import type { MessageKey } from "@/i18n";
import type { WallpaperKind } from "@/utils/types";

export const KIND_ORDER: WallpaperKind[] = ["video", "gif", "image", "web", "url", "shader"];

export const KIND_LABEL: Record<WallpaperKind, MessageKey> = {
  video: "kind.video",
  gif: "kind.gif",
  image: "kind.image",
  web: "kind.web",
  url: "kind.url",
  shader: "kind.shader",
};

export function kindIcon(kind: WallpaperKind, size = 14): ReactNode {
  switch (kind) {
    case "video":
      return <Film size={size} />;
    case "gif":
      return <Sparkles size={size} />;
    case "image":
      return <ImageIcon size={size} />;
    case "web":
      return <Code2 size={size} />;
    case "url":
      return <Globe size={size} />;
    case "shader":
      return <Wand2 size={size} />;
  }
}

/** Placeholder backgrounds for wallpapers without a thumbnail. */
export const KIND_GRADIENT: Record<WallpaperKind, string> = {
  video: "from-sky-500/70 via-indigo-500/60 to-violet-600/70",
  gif: "from-pink-500/70 via-rose-500/60 to-orange-400/70",
  image: "from-emerald-500/70 via-teal-500/60 to-cyan-500/70",
  web: "from-amber-400/70 via-orange-500/60 to-red-500/70",
  url: "from-blue-500/70 via-cyan-500/60 to-teal-400/70",
  shader: "from-violet-600/70 via-fuchsia-500/60 to-indigo-500/70",
};
