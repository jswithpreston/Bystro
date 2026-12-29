import { describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import { KindBadge, kindLabel } from "./KindBadge";

describe("KindBadge", () => {
  it("labels every non-http backend", () => {
    expect(kindLabel("torrent")).toBe("Torrent");
    expect(kindLabel("magnet")).toBe("Magnet");
    expect(kindLabel("ftp")).toBe("FTP");
    expect(kindLabel("external")).toBe("Video/tool");
  });

  it("shows nothing for http or an unknown kind", () => {
    expect(kindLabel("http")).toBeNull();
    expect(kindLabel(undefined)).toBeNull();
    const { container } = render(<KindBadge kind="http" />);
    expect(container).toBeEmptyDOMElement();
  });

  it("renders the badge text", () => {
    render(<KindBadge kind="magnet" />);
    expect(screen.getByTestId("kind-badge")).toHaveTextContent("Magnet");
  });
});
