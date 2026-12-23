import { describe, expect, it } from "vitest";
import { isTypingTarget } from "./shortcuts";

const el = (html: string) => {
  const d = document.createElement("div");
  d.innerHTML = html;
  return d.firstElementChild as HTMLElement;
};

describe("isTypingTarget", () => {
  it("is true for form fields and contenteditable (and their children)", () => {
    expect(isTypingTarget(el("<input>"))).toBe(true);
    expect(isTypingTarget(el("<textarea></textarea>"))).toBe(true);
    expect(isTypingTarget(el("<select></select>"))).toBe(true);
    expect(isTypingTarget(el('<div contenteditable="true"><b>x</b></div>'))).toBe(true);
    expect(isTypingTarget(el('<div contenteditable="true"><b>x</b></div>').firstElementChild)).toBe(
      true
    );
  });
  it("is false for ordinary elements, contenteditable=false and null", () => {
    expect(isTypingTarget(el("<button></button>"))).toBe(false);
    expect(isTypingTarget(el('<div contenteditable="false"></div>'))).toBe(false);
    expect(isTypingTarget(null)).toBe(false);
  });
});
