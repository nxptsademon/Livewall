import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useState } from "react";

import { importPaths } from "@/utils/actions";

/** Files dropped from Explorer anywhere on the window are imported. */
export function useDragDrop(): boolean {
  const [active, setActive] = useState(false);
  useEffect(() => {
    const unlisten = getCurrentWebview().onDragDropEvent((event) => {
      switch (event.payload.type) {
        case "enter":
          setActive(event.payload.paths.length > 0);
          break;
        case "over":
          break;
        case "drop":
          setActive(false);
          void importPaths(event.payload.paths);
          break;
        default:
          setActive(false);
      }
    });
    return () => void unlisten.then((fn) => fn());
  }, []);
  return active;
}
