import { describe, expect, it, vi, beforeEach } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => undefined) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

import { invoke } from "@tauri-apps/api/core";
import * as api from "./api";

describe("api wrappers (4.6)", () => {
  beforeEach(() => vi.mocked(invoke).mockClear());
  it("calls the open/reveal/retry/get_logs commands", async () => {
    await api.openDownload("a");
    await api.revealDownload("a");
    await api.retryDownload("a");
    await api.getLogs(50);
    expect(vi.mocked(invoke).mock.calls).toEqual([
      ["open_download", { id: "a" }],
      ["reveal_download", { id: "a" }],
      ["retry_download", { id: "a" }],
      ["get_logs", { limit: 50 }],
    ]);
  });
});

describe("errorMessage outside the desktop window", () => {
  it("explains the missing Tauri bridge instead of showing the raw TypeError", async () => {
    const { errorMessage, NOT_IN_APP_MESSAGE } = await import("./api");
    const raw = new TypeError(
      'can\'t access property "invoke", window.__TAURI_INTERNALS__ is undefined'
    );
    expect(errorMessage(raw)).toBe(NOT_IN_APP_MESSAGE);
    expect(errorMessage("disk full")).toBe("disk full");
    expect(errorMessage(42)).toBe("Unknown error");
  });
});
