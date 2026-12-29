import { useCallback, useEffect, useRef, useState } from "react";
import * as api from "../api";
import type { AppSettings, DBState } from "../types";

const LOG_THROTTLE_MS = 2000;

// saveDirectory is empty until the engine reports its real (OS downloads) default.
const INITIAL: DBState = {
  downloads: [],
  settings: { maxConnections: 16, globalSpeedLimit: 0, theme: "dark", saveDirectory: "" },
  logs: [],
};

/** Engine state (downloads, settings, logs), the selection, and the actions that change them. */
export function useDownloads() {
  const [state, setState] = useState<DBState>(INITIAL);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const selectedRef = useRef<string | null>(null);
  selectedRef.current = selectedId;
  const lastLogFetch = useRef(0);

  const reportError = useCallback((err: unknown) => setErrorMsg(api.errorMessage(err)), []);

  const refresh = useCallback(async () => {
    try {
      const data = await api.getState();
      setState(data);
      // functional update: never close over a stale selection
      setSelectedId((prev) => prev ?? data.downloads[0]?.id ?? null);
    } catch (err) {
      reportError(err);
    }
  }, [reportError]);

  // Newest-last log lines (the engine returns newest first). Failures are non-fatal.
  const refreshLogs = useCallback(async () => {
    lastLogFetch.current = Date.now();
    try {
      const lines = await api.getLogs(200);
      setState((prev) => ({ ...prev, logs: [...lines].reverse() }));
    } catch (err) {
      reportError(err);
    }
  }, [reportError]);

  // Logs are fetched when the selected download changes
  useEffect(() => {
    if (selectedId && api.isEngineAvailable()) refreshLogs();
  }, [selectedId, refreshLogs]);

  // Initial load, then live snapshots pushed by the engine (no polling)
  useEffect(() => {
    if (!api.isEngineAvailable()) {
      setErrorMsg(
        "Bystro engine not reachable: open this UI through the desktop app (npm run tauri dev)."
      );
      return;
    }
    refresh();
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    api
      .onProgress((downloads) => {
        setState((prev) => ({ ...prev, downloads }));
        // and on progress events, throttled to once per LOG_THROTTLE_MS, while a download is selected
        if (selectedRef.current && Date.now() - lastLogFetch.current >= LOG_THROTTLE_MS) {
          refreshLogs();
        }
      })
      .then((fn) => {
        if (cancelled) fn();
        else unlisten = fn;
      })
      .catch(reportError);
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [refresh, refreshLogs, reportError]);

  const act = useCallback(
    async (fn: () => Promise<unknown>, after?: () => void) => {
      try {
        await fn();
        after?.();
        refresh();
      } catch (err) {
        reportError(err);
      }
    },
    [refresh, reportError]
  );

  return {
    state,
    selectedId,
    select: setSelectedId,
    errorMsg,
    setErrorMsg,
    reportError,
    refresh,
    pause: (id: string) => act(() => api.pauseDownload(id)),
    resume: (id: string) => act(() => api.resumeDownload(id)),
    remove: (id: string) =>
      act(
        () => api.deleteDownload(id),
        () => setSelectedId((prev) => (prev === id ? null : prev))
      ),
    open: (id: string) => act(() => api.openDownload(id)),
    reveal: (id: string) => act(() => api.revealDownload(id)),
    retry: (id: string) => act(() => api.retryDownload(id)),
    saveSettings: (s: AppSettings) => act(() => api.saveSettings(s)),
    clearCompleted: () => act(() => api.clearCompleted()),
  };
}
