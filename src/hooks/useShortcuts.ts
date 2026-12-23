import { useEffect } from "react";
import { isTypingTarget } from "../shortcuts";

interface Options {
  onSearch: () => void;
  onNewDownload: () => void;
  /** False while the add-download modal is open. */
  newDownloadEnabled: boolean;
}

/** Ctrl/Cmd+K focuses search; a bare "n" opens the add-download modal (never while typing). */
export function useShortcuts({ onSearch, onNewDownload, newDownloadEnabled }: Options) {
  useEffect(() => {
    const handle = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key === "k") {
        e.preventDefault();
        onSearch();
        return;
      }
      if (
        e.key === "n" &&
        !e.ctrlKey &&
        !e.metaKey &&
        !e.altKey &&
        newDownloadEnabled &&
        !isTypingTarget(document.activeElement)
      ) {
        e.preventDefault();
        onNewDownload();
      }
    };
    window.addEventListener("keydown", handle);
    return () => window.removeEventListener("keydown", handle);
  }, [onSearch, onNewDownload, newDownloadEnabled]);
}
