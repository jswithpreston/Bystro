import { describe, expect, it } from "vitest";
import { render } from "@testing-library/react";
import { escapeHtml, formatInline } from "./markdown";

const html = (line: string) => <p dangerouslySetInnerHTML={{ __html: formatInline(line) }} />;

describe("formatInline", () => {
  it("applies bold and code formatting", () => {
    const { container } = render(html("use **bold** and `code`"));
    expect(container.querySelector("strong")?.textContent).toBe("bold");
    expect(container.querySelector("code")?.textContent).toBe("code");
  });

  it("neutralizes an <img onerror> payload", () => {
    const { container } = render(html('<img src=x onerror="alert(1)">'));
    expect(container.querySelector("img")).toBeNull();
    expect(container.textContent).toContain("<img src=x onerror=");
  });

  it("neutralizes script tags and markup hidden inside bold/code", () => {
    const { container } = render(html("**<script>alert(1)</script>** `<svg onload=alert(1)>`"));
    expect(container.querySelector("script")).toBeNull();
    expect(container.querySelector("svg")).toBeNull();
    expect(container.querySelector("strong")?.textContent).toBe("<script>alert(1)</script>");
  });

  it("cannot break out of attributes via quotes", () => {
    expect(escapeHtml(`"'&<>`)).toBe("&quot;&#39;&amp;&lt;&gt;");
  });
});
