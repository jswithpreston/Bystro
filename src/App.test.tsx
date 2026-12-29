import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { DBState } from "./types";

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

const emptyState: DBState = {
  downloads: [],
  settings: { maxConnections: 8, globalSpeedLimit: 0, theme: "dark", saveDirectory: "/home/u/dl" },
  logs: [],
};

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(api.getState).mockResolvedValue(emptyState);
});

describe("Add Download flow", () => {
  it("looks up metadata, then sends the engine the detected values", async () => {
    vi.mocked(api.fetchMeta).mockResolvedValue({
      name: "ubuntu.iso",
      size: 5 * 1024 ** 3,
      supportsRange: true,
      category: "other",
    });
    vi.mocked(api.addDownload).mockResolvedValue("new-id");
    const user = userEvent.setup();
    render(<App />);

    await user.click(await screen.findByRole("button", { name: /add new download/i }));
    const url = await screen.findByPlaceholderText("https://example.com/file.zip");
    await user.type(url, "https://example.com/ubuntu.iso");

    await waitFor(() =>
      expect(api.fetchMeta).toHaveBeenLastCalledWith("https://example.com/ubuntu.iso")
    );
    await user.click(await screen.findByRole("button", { name: /start download/i }));

    await waitFor(() => expect(api.addDownload).toHaveBeenCalledTimes(1));
    expect(api.addDownload).toHaveBeenCalledWith(
      expect.objectContaining({
        url: "https://example.com/ubuntu.iso",
        name: "ubuntu.iso",
        size: 5 * 1024 ** 3,
        connectionsCount: 8, // the user's setting, not a hard-coded value
      })
    );
  });

  it("shows the error and creates nothing when the lookup fails", async () => {
    vi.mocked(api.fetchMeta).mockRejectedValue("Could not reach the server");
    const user = userEvent.setup();
    render(<App />);

    await user.click(await screen.findByRole("button", { name: /add new download/i }));
    await user.type(
      await screen.findByPlaceholderText("https://example.com/file.zip"),
      "https://bad.example/x"
    );

    expect(
      await screen.findByText(/could not look up this link: could not reach the server/i)
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /start download/i })).toBeDisabled();
    expect(api.addDownload).not.toHaveBeenCalled();
  });

  it("lets the user add a link whose lookup failed, only by an explicit click", async () => {
    vi.mocked(api.fetchMeta).mockRejectedValue("server returned HTTP 500 Internal Server Error");
    const user = userEvent.setup();
    render(<App />);

    await user.click(await screen.findByRole("button", { name: /add new download/i }));
    await user.type(
      await screen.findByPlaceholderText("https://example.com/file.zip"),
      "https://flaky.example/file.zip"
    );

    expect(
      await screen.findByText(/could not look up this link: server returned HTTP 500/i)
    ).toBeInTheDocument();
    expect(api.addDownload).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: /add anyway/i }));
    expect(api.addDownload).toHaveBeenCalledWith(
      expect.objectContaining({ url: "https://flaky.example/file.zip", name: "", size: 0 })
    );
  });
});

describe("Engine availability", () => {
  it("explains itself instead of faking data when the engine is unreachable", async () => {
    vi.spyOn(api, "isEngineAvailable").mockReturnValue(false);
    render(<App />);
    expect(await screen.findByText(/engine not reachable/i)).toBeInTheDocument();
    expect(api.getState).not.toHaveBeenCalled();
  });
});
