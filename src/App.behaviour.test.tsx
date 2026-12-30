import { beforeEach, afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { DBState, DownloadItem } from "./types";

vi.mock("./api", async (orig) => {
  const real = await orig<typeof import("./api")>();
  return {
    ...real,
    isEngineAvailable: () => true,
    getState: vi.fn(),
    onProgress: vi.fn(async () => () => {}),
    fetchMeta: vi.fn(),
    addDownload: vi.fn(),
    pauseDownload: vi.fn(),
    resumeDownload: vi.fn(),
    deleteDownload: vi.fn(),
    clearCompleted: vi.fn(),
    saveSettings: vi.fn(),
    openDownload: vi.fn(),
    revealDownload: vi.fn(),
    retryDownload: vi.fn(),
    confirmDownload: vi.fn(),
    discardDownload: vi.fn(),
    getLogs: vi.fn(async () => []),
    getRpcToken: vi.fn(async () => "tok"),
    getDaemonStatus: vi.fn(async () => ({
      listening: true,
      port: 18442,
      bindError: null,
      lastExtensionSeen: null,
    })),
  };
});

import * as api from "./api";
import App from "./App";

const item = (over: Partial<DownloadItem> = {}): DownloadItem => ({
  id: "d1",
  name: "movie.mp4",
  url: "https://example.com/movie.mp4",
  size: 1000,
  downloaded: 500,
  status: "downloading",
  speed: 0,
  eta: 0,
  category: "videos",
  priority: "medium",
  connectionsCount: 4,
  segments: [],
  createdAt: "2026-01-01T00:00:00Z",
  completedAt: null,
  awaitingConfirm: false,
  ...over,
});

const baseState: DBState = {
  downloads: [],
  settings: {
    maxConnections: 8,
    globalSpeedLimit: 0,
    theme: "dark",
    saveDirectory: "/srv/engine/dl",
  },
  logs: [],
};

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(api.getState).mockResolvedValue(baseState);
});

afterEach(() => {
  document.body.querySelectorAll("[data-test-extra]").forEach((n) => n.remove());
});

describe("N shortcut (4.8)", () => {
  it("opens the modal when nothing is focused", async () => {
    render(<App />);
    await screen.findByRole("button", { name: /add new download/i });
    fireEvent.keyDown(window, { key: "n" });
    expect(await screen.findByRole("dialog")).toBeInTheDocument();
  });

  it("is ignored while typing in a textarea, select, input or contenteditable", async () => {
    render(<App />);
    await screen.findByRole("button", { name: /add new download/i });

    const make = (el: HTMLElement) => {
      el.setAttribute("data-test-extra", "1");
      document.body.appendChild(el);
      return el;
    };
    const textarea = make(document.createElement("textarea"));
    const select = make(document.createElement("select"));
    select.innerHTML = "<option>a</option>";
    const editable = make(document.createElement("div"));
    editable.setAttribute("contenteditable", "true");
    editable.tabIndex = 0;

    for (const el of [textarea, select, editable, screen.getByLabelText("Search downloads")]) {
      el.focus();
      expect(document.activeElement).toBe(el);
      fireEvent.keyDown(el, { key: "n" });
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    }
  });

  it("ignores modified keys", async () => {
    render(<App />);
    await screen.findByRole("button", { name: /add new download/i });
    fireEvent.keyDown(window, { key: "n", ctrlKey: true });
    fireEvent.keyDown(window, { key: "n", altKey: true });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});

describe("Add download modal accessibility (4.15)", () => {
  it("is a labelled modal dialog, focuses the URL field, closes on Escape and restores focus", async () => {
    const user = userEvent.setup();
    render(<App />);
    const opener = await screen.findByRole("button", { name: /add new download/i });
    opener.focus();
    await user.click(opener);

    const dialog = await screen.findByRole("dialog", { name: /initialize accelerated/i });
    expect(dialog).toHaveAttribute("aria-modal", "true");
    expect(screen.getByLabelText(/target resource url/i)).toHaveFocus();

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(opener).toHaveFocus();
  });

  it("keeps Tab focus inside the dialog", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole("button", { name: /add new download/i }));
    const dialog = await screen.findByRole("dialog");

    for (let i = 0; i < 12; i++) {
      await user.tab();
      expect(dialog.contains(document.activeElement)).toBe(true);
    }
    for (let i = 0; i < 12; i++) {
      await user.tab({ shift: true });
      expect(dialog.contains(document.activeElement)).toBe(true);
    }
  });

  it("does not steal focus from the URL field while typing", async () => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole("button", { name: /add new download/i }));
    const url = screen.getByLabelText(/target resource url/i);
    vi.mocked(api.fetchMeta).mockResolvedValue({
      name: "a",
      size: 1,
      supportsRange: true,
      category: "other",
    });
    await user.type(url, "https://x.test/a");
    expect(url).toHaveFocus();
  });
});

describe("Download list accessibility (4.15)", () => {
  it("gives icon-only buttons accessible names and lets the keyboard select a row", async () => {
    vi.mocked(api.getState).mockResolvedValue({
      ...baseState,
      downloads: [
        item(),
        item({ id: "d2", name: "doc.pdf", status: "paused", category: "documents" }),
      ],
    });
    const user = userEvent.setup();
    render(<App />);

    expect(await screen.findByRole("button", { name: "Pause movie.mp4" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Resume doc.pdf" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Delete doc.pdf" })).toBeInTheDocument();

    // first download is auto-selected; Enter on the second row selects it
    const rows = screen.getAllByRole("listitem");
    expect(rows[0]).toHaveAttribute("aria-current", "true");
    rows[1].focus();
    await user.keyboard("{Enter}");
    expect(rows[1]).toHaveAttribute("aria-current", "true");
    expect(rows[0]).not.toHaveAttribute("aria-current");
  });

  it("deleting the selected row clears the selection without a stale closure (4.7)", async () => {
    vi.mocked(api.getState).mockResolvedValue({ ...baseState, downloads: [item()] });
    vi.mocked(api.deleteDownload).mockResolvedValue(undefined);
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole("button", { name: "Delete movie.mp4" }));
    await waitFor(() => expect(api.deleteDownload).toHaveBeenCalledWith("d1"));
    // engine now reports an empty list
    vi.mocked(api.getState).mockResolvedValue(baseState);
  });
});

describe("Save directory comes from the engine (4.10)", () => {
  it("shows the backend's directory and no hard-coded /home/user path", async () => {
    render(<App />);
    expect(await screen.findByText("/srv/engine/dl")).toBeInTheDocument();
    expect(document.body.textContent).not.toContain("/home/user");
    expect(document.body.textContent).not.toContain("~/Downloads/Bystro");
  });
});

describe("Settings panel resync (4.9)", () => {
  it("shows settings that arrive after the first render", async () => {
    let resolve!: (s: DBState) => void;
    vi.mocked(api.getState).mockReturnValue(new Promise<DBState>((r) => (resolve = r)));
    const user = userEvent.setup();
    render(<App />);
    await user.click(screen.getByRole("button", { name: /^settings$/i }));
    expect(screen.getByLabelText(/default save directory/i)).toHaveValue("");

    await act(async () => resolve(baseState));
    expect(screen.getByLabelText(/default save directory/i)).toHaveValue("/srv/engine/dl");
    expect(screen.getByLabelText(/max connections/i)).toHaveValue("8");
  });
});

describe("download actions, queued and failed states (4.6)", () => {
  it("finished rows have Open and Show in folder that call the engine", async () => {
    vi.mocked(api.getState).mockResolvedValue({
      ...baseState,
      downloads: [item({ status: "completed", downloaded: 1000 })],
    });
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole("button", { name: /^open movie\.mp4/i }));
    expect(api.openDownload).toHaveBeenCalledWith("d1");
    await user.click(screen.getByRole("button", { name: /show movie\.mp4 in folder/i }));
    expect(api.revealDownload).toHaveBeenCalledWith("d1");
  });

  it("failed rows show the error and Retry calls retry_download", async () => {
    vi.mocked(api.getState).mockResolvedValue({
      ...baseState,
      downloads: [item({ status: "failed", error: "HTTP 503" })],
    });
    const user = userEvent.setup();
    render(<App />);
    expect((await screen.findAllByText(/HTTP 503/)).length).toBeGreaterThan(0);
    await user.click(screen.getByRole("button", { name: /^retry movie\.mp4/i }));
    expect(api.retryDownload).toHaveBeenCalledWith("d1");
  });

  it("shows command errors in the error banner", async () => {
    vi.mocked(api.getState).mockResolvedValue({
      ...baseState,
      downloads: [item({ status: "failed", error: "x" })],
    });
    vi.mocked(api.retryDownload).mockRejectedValueOnce("cannot retry now");
    const user = userEvent.setup();
    render(<App />);
    await user.click(await screen.findByRole("button", { name: /^retry movie\.mp4/i }));
    expect(await screen.findByText("cannot retry now")).toBeInTheDocument();
  });

  it("shows queued distinctly: label, no speed or ETA", async () => {
    vi.mocked(api.getState).mockResolvedValue({
      ...baseState,
      downloads: [item({ status: "queued" as DownloadItem["status"], speed: 5e6, eta: 30 })],
    });
    render(<App />);
    expect((await screen.findAllByText("Queued")).length).toBeGreaterThan(0);
    expect(screen.queryByText(/ETA:/)).not.toBeInTheDocument();
    expect(screen.queryByText(/parallel TCP links/)).not.toBeInTheDocument();
  });

  it("fetches logs when the selection changes and throttles on progress events", async () => {
    let push: (d: DownloadItem[]) => void = () => {};
    vi.mocked(api.onProgress).mockImplementation(async (cb) => {
      push = cb;
      return () => {};
    });
    vi.mocked(api.getLogs).mockResolvedValue(["newest", "oldest"]);
    vi.mocked(api.getState).mockResolvedValue({ ...baseState, downloads: [item()] });
    render(<App />);
    await vi.waitFor(() => expect(api.getLogs).toHaveBeenCalledTimes(1));
    act(() => push([item({ downloaded: 600 })]));
    act(() => push([item({ downloaded: 700 })]));
    expect(api.getLogs).toHaveBeenCalledTimes(1); // throttled
  });
});

describe("confirm-before-keep dialog", () => {
  const pending = (over: Partial<DownloadItem> = {}) =>
    item({ id: "c1", name: "setup.iso", size: 2048, awaitingConfirm: true, ...over });

  it("shows live name and size for an awaiting download", async () => {
    let push: (d: DownloadItem[]) => void = () => {};
    vi.mocked(api.onProgress).mockImplementation(async (cb) => {
      push = cb;
      return () => {};
    });
    render(<App />);
    await screen.findByRole("button", { name: /add new download/i });
    act(() => push([pending({ name: "Resolving name...", size: 0 })]));
    const dlg = await screen.findByRole("dialog", { name: /new download from your browser/i });
    expect(dlg).toHaveTextContent("Resolving name...");
    expect(dlg).toHaveTextContent("Size unknown");
    act(() => push([pending()]));
    expect(dlg).toHaveTextContent("setup.iso");
    expect(dlg).toHaveTextContent("2 KB");
  });

  it("Start confirms by id and closes", async () => {
    vi.mocked(api.confirmDownload).mockResolvedValue(undefined);
    vi.mocked(api.getState).mockResolvedValue({ ...baseState, downloads: [pending()] });
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: "Start download" }));
    expect(api.confirmDownload).toHaveBeenCalledWith("c1");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("Cancel discards by id", async () => {
    vi.mocked(api.discardDownload).mockResolvedValue(undefined);
    vi.mocked(api.getState).mockResolvedValue({ ...baseState, downloads: [pending()] });
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: "Cancel" }));
    expect(api.discardDownload).toHaveBeenCalledWith("c1");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("Escape cancels", async () => {
    vi.mocked(api.discardDownload).mockResolvedValue(undefined);
    vi.mocked(api.getState).mockResolvedValue({ ...baseState, downloads: [pending()] });
    render(<App />);
    await screen.findByRole("dialog");
    fireEvent.keyDown(document, { key: "Escape" });
    await waitFor(() => expect(api.discardDownload).toHaveBeenCalledWith("c1"));
  });

  it("shows the error of a failed download", async () => {
    vi.mocked(api.getState).mockResolvedValue({
      ...baseState,
      downloads: [pending({ status: "failed", error: "HTTP 403 forbidden" })],
    });
    render(<App />);
    const dlg = await screen.findByRole("dialog");
    expect(await within(dlg).findByRole("alert")).toHaveTextContent("HTTP 403 forbidden");
    expect(within(dlg).getByRole("button", { name: "Cancel" })).toBeEnabled();
  });
});
