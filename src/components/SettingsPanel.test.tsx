import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { open } from "@tauri-apps/plugin-dialog";
import { SettingsPanel } from "./SettingsPanel";

vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
import type { AppSettings } from "../types";

const s = (over: Partial<AppSettings> = {}): AppSettings => ({
  maxConnections: 8,
  globalSpeedLimit: 0,
  theme: "dark",
  saveDirectory: "/a",
  ...over,
});

describe("SettingsPanel", () => {
  it("re-syncs the form when the settings prop changes", () => {
    const { rerender } = render(
      <SettingsPanel settings={s()} onSaveSettings={vi.fn()} onClearCompleted={vi.fn()} />
    );
    expect(screen.getByLabelText(/default save directory/i)).toHaveValue("/a");
    rerender(
      <SettingsPanel
        settings={s({ saveDirectory: "/b", maxConnections: 24 })}
        onSaveSettings={vi.fn()}
        onClearCompleted={vi.fn()}
      />
    );
    expect(screen.getByLabelText(/default save directory/i)).toHaveValue("/b");
    expect(screen.getByLabelText(/max connections/i)).toHaveValue("24");
  });

  it("saves the edited values", async () => {
    const onSave = vi.fn();
    const user = userEvent.setup();
    render(<SettingsPanel settings={s()} onSaveSettings={onSave} onClearCompleted={vi.fn()} />);
    const dir = screen.getByLabelText(/default save directory/i);
    await user.clear(dir);
    await user.type(dir, "/new");
    await user.click(screen.getByRole("button", { name: /save settings/i }));
    expect(onSave).toHaveBeenCalledWith(expect.objectContaining({ saveDirectory: "/new" }));
  });

  it("saves simultaneous downloads and speed limit, keeping other fields", async () => {
    const onSave = vi.fn();
    const user = userEvent.setup();
    render(
      <SettingsPanel
        settings={s({ maxSimultaneousDownloads: 3 })}
        onSaveSettings={onSave}
        onClearCompleted={vi.fn()}
      />
    );
    const sim = screen.getByLabelText(/simultaneous downloads/i);
    await user.clear(sim);
    await user.type(sim, "5");
    await user.selectOptions(screen.getByLabelText(/speed limit unit/i), "KiB");
    const lim = screen.getByLabelText(/^speed limit$/i);
    await user.clear(lim);
    await user.type(lim, "512");
    await user.click(screen.getByRole("button", { name: /save settings/i }));
    expect(onSave).toHaveBeenCalledWith({
      maxConnections: 8,
      globalSpeedLimit: 512 * 1024,
      maxSimultaneousDownloads: 5,
      theme: "dark",
      saveDirectory: "/a",
    });
  });

  it("clamps simultaneous downloads to 1..16", async () => {
    const onSave = vi.fn();
    const user = userEvent.setup();
    render(<SettingsPanel settings={s()} onSaveSettings={onSave} onClearCompleted={vi.fn()} />);
    const sim = screen.getByLabelText(/simultaneous downloads/i);
    await user.clear(sim);
    await user.type(sim, "99");
    await user.tab();
    expect(sim).toHaveValue(16);
    await user.click(screen.getByRole("button", { name: /save settings/i }));
    expect(onSave).toHaveBeenCalledWith(expect.objectContaining({ maxSimultaneousDownloads: 16 }));
  });

  it("folder picker fills the field, passes defaultPath, and cancel does nothing", async () => {
    const user = userEvent.setup();
    render(<SettingsPanel settings={s()} onSaveSettings={vi.fn()} onClearCompleted={vi.fn()} />);
    vi.mocked(open).mockResolvedValueOnce("/picked");
    await user.click(screen.getByRole("button", { name: /choose folder/i }));
    expect(open).toHaveBeenCalledWith({ directory: true, defaultPath: "/a" });
    expect(await screen.findByDisplayValue("/picked")).toBeInTheDocument();
    vi.mocked(open).mockResolvedValueOnce(null);
    await user.click(screen.getByRole("button", { name: /choose folder/i }));
    expect(screen.getByLabelText(/default save directory/i)).toHaveValue("/picked");
  });

  it("reports a dialog failure through onError", async () => {
    const onError = vi.fn();
    const user = userEvent.setup();
    render(
      <SettingsPanel
        settings={s()}
        onSaveSettings={vi.fn()}
        onClearCompleted={vi.fn()}
        onError={onError}
      />
    );
    vi.mocked(open).mockRejectedValueOnce("dialog broke");
    await user.click(screen.getByRole("button", { name: /choose folder/i }));
    await vi.waitFor(() => expect(onError).toHaveBeenCalledWith("dialog broke"));
  });
});
