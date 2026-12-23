// Keyboard-shortcut helpers. Pure so they can be unit tested.

/** True when the element is somewhere the user types text, so single-key shortcuts must not fire. */
export function isTypingTarget(el: Element | null): boolean {
  if (!el) return false;
  if (["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName)) return true;
  if ((el as HTMLElement).isContentEditable) return true;
  // jsdom (and some webviews) don't implement isContentEditable; check the attribute too
  const editable = el.closest("[contenteditable]");
  return !!editable && editable.getAttribute("contenteditable") !== "false";
}
