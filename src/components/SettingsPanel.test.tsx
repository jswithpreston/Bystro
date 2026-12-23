import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { SettingsPanel } from "./SettingsPanel";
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
});
