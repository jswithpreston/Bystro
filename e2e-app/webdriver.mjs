// Minimal W3C WebDriver client over plain HTTP (node fetch). Talks to tauri-driver.

export class WebDriver {
  constructor(base) {
    this.base = base;
    this.sessionId = null;
  }

  async #call(method, path, body) {
    const res = await fetch(this.base + path, {
      method,
      headers: { "Content-Type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const text = await res.text();
    let json;
    try {
      json = JSON.parse(text);
    } catch {
      throw new Error(`WebDriver ${method} ${path}: non-JSON reply (${res.status}): ${text}`);
    }
    if (!res.ok || json.value?.error) {
      const v = json.value ?? {};
      const err = new Error(`WebDriver ${method} ${path}: ${v.error ?? res.status}: ${v.message}`);
      err.webdriverError = v.error;
      throw err;
    }
    return json.value;
  }

  async status() {
    return this.#call("GET", "/status");
  }

  async newSession(application) {
    const value = await this.#call("POST", "/session", {
      capabilities: { alwaysMatch: { "tauri:options": { application } } },
    });
    this.sessionId = value.sessionId;
    return value;
  }

  async deleteSession() {
    if (!this.sessionId) return;
    const id = this.sessionId;
    this.sessionId = null;
    await this.#call("DELETE", `/session/${id}`);
  }

  #s(path) {
    return `/session/${this.sessionId}${path}`;
  }

  /** Returns the element id, or throws "no such element". */
  async find(using, value) {
    const el = await this.#call("POST", this.#s("/element"), { using, value });
    return Object.values(el)[0];
  }

  /** Poll until the element exists (and, optionally, `check(elementId)` is truthy). */
  async waitFor(using, value, { timeout = 30_000, check } = {}) {
    const deadline = Date.now() + timeout;
    let last;
    while (Date.now() < deadline) {
      try {
        const id = await this.find(using, value);
        if (!check || (await check(id))) return id;
        last = new Error(`element ${value} found but check failed`);
      } catch (e) {
        last = e;
      }
      await new Promise((r) => setTimeout(r, 250));
    }
    throw new Error(`timed out waiting for ${using}=${value}: ${last?.message}`);
  }

  click(elementId) {
    return this.#call("POST", this.#s(`/element/${elementId}/click`), {});
  }

  isEnabled(elementId) {
    return this.#call("GET", this.#s(`/element/${elementId}/enabled`));
  }

  text(elementId) {
    return this.#call("GET", this.#s(`/element/${elementId}/text`));
  }

  execute(script, args = []) {
    return this.#call("POST", this.#s("/execute/sync"), { script, args });
  }

  /**
   * Set a React-controlled input's value in a single `input` event, so the app looks the URL
   * up once instead of once per keystroke.
   */
  setInputValue(selector, text) {
    return this.execute(
      `const el = document.querySelector(arguments[0]);
       const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
       setter.call(el, arguments[1]);
       el.dispatchEvent(new Event("input", { bubbles: true }));`,
      [selector, text]
    );
  }
}
