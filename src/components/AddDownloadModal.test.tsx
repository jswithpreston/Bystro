import { describe, expect, it, vi, beforeEach } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { open } from "@tauri-apps/plugin-dialog";
import { AddDownloadModal } from "./AddDownloadModal";
import * as api from "../api";

vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
vi.mock("../api", async (orig) => ({
  ...(await orig<typeof import("../api")>()),
  addTorrentFile: vi.fn(),
  fetchMeta: vi.fn(),
}));

const setup = () => {
  const props = {
    defaultConnections: 8,
    onClose: vi.fn(),
    onCreated: vi.fn(),
    onError: vi.fn(),
  };
  render(<AddDownloadModal {...props} />);
  return props;
};

describe("AddDownloadModal torrent button", () => {
  beforeEach(() => vi.clearAllMocks());

  it("asks for a .torrent file and adds the chosen path", async () => {
    vi.mocked(open).mockResolvedValue("/home/me/linux.torrent");
    vi.mocked(api.addTorrentFile).mockResolvedValue("new-id");
    const props = setup();
    await userEvent.click(screen.getByRole("button", { name: /open \.torrent file/i }));
    expect(open).toHaveBeenCalledWith(
      expect.objectContaining({ filters: [{ name: "Torrent", extensions: ["torrent"] }] })
    );
    await waitFor(() => expect(props.onCreated).toHaveBeenCalledWith("new-id"));
    expect(api.addTorrentFile).toHaveBeenCalledWith("/home/me/linux.torrent");
  });

  it("does nothing when the dialog is cancelled", async () => {
    vi.mocked(open).mockResolvedValue(null);
    const props = setup();
    await userEvent.click(screen.getByRole("button", { name: /open \.torrent file/i }));
    await waitFor(() => expect(open).toHaveBeenCalled());
    expect(api.addTorrentFile).not.toHaveBeenCalled();
    expect(props.onCreated).not.toHaveBeenCalled();
  });

  it("reports an engine error", async () => {
    vi.mocked(open).mockResolvedValue("/x.torrent");
    vi.mocked(api.addTorrentFile).mockRejectedValue("not a valid .torrent file");
    const props = setup();
    await userEvent.click(screen.getByRole("button", { name: /open \.torrent file/i }));
    await waitFor(() => expect(props.onError).toHaveBeenCalledWith("not a valid .torrent file"));
  });
});
