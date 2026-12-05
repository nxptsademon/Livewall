import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";

import { useSettingsStore } from "@/store/settings";
import { hexToRgb } from "@/utils/format";

function prefersDark(): boolean {
  return window.matchMedia("(prefers-color-scheme: dark)").matches;
}

/** Readable text colour on top of the accent. */
function contrastFor(hex: string): string {
  const [r, g, b] = hexToRgb(hex).map((c) => {
    const v = c / 255;
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  });
  const luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  return luminance > 0.45 ? "#111318" : "#ffffff";
}

/** Applies theme, accent, Mica and reduced motion to the document. */
export function useTheme() {
  const appearance = useSettingsStore((s) => s.settings?.appearance);
  const windows11 = useSettingsStore((s) => s.system?.windows11 ?? false);
  const [systemDark, setSystemDark] = useState(prefersDark);

  useEffect(() => {
    const query = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = () => setSystemDark(query.matches);
    query.addEventListener("change", onChange);
    return () => query.removeEventListener("change", onChange);
  }, []);

  const theme = appearance?.theme ?? "system";
  const dark = theme === "dark" || (theme === "system" && systemDark);
  const accent = appearance?.accent ?? "#3b82f6";
  const reduceMotion = appearance?.reduceMotion ?? false;

  useEffect(() => {
    const root = document.documentElement;
    root.classList.toggle("dark", dark);
    root.classList.toggle("light", !dark);
    root.classList.toggle("mica", windows11);
    root.classList.toggle("reduce-motion", reduceMotion);
    root.style.setProperty("--accent", accent);
    root.style.setProperty("--accent-contrast", contrastFor(accent));
  }, [dark, windows11, accent, reduceMotion]);

  useEffect(() => {
    // Lets Mica and the window frame follow the chosen theme.
    void getCurrentWindow()
      .setTheme(theme === "system" ? null : theme)
      .catch(() => {});
  }, [theme]);

  return { dark, reduceMotion };
}
