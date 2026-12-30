import { test, after } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const dir = join(dirname(fileURLToPath(import.meta.url)), "..");
const html = readFileSync(join(dir, "confirm.html"), "utf8").replace(
  /<script[^>]*><\/script>/g,
  ""
);
const libSrc = readFileSync(join(dir, "lib.js"), "utf8");
const confirmSrc = readFileSync(join(dir, "confirm.js"), "utf8");
const ID = "0f8fad5b-d9cb-469f-a165-70867728950e";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function until(fn, ms = 3000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (fn()) return;
    await sleep(20);
  }
  assert.fail("condition not met in time");
}

const doms = [];
after(() => doms.forEach((d) => d.realClose()));

// status: a function returning the download_status result (may change over time).
function open(query, status, calls = []) {
  const dom = new JSDOM(html, {
    url: "moz-extension://x/confirm.html" + query,
    runScripts: "outside-only",
  });
  const w = dom.window;
  dom.realClose = w.close.bind(w);
  doms.push(dom);
  let closed = 0;
  w.close = () => closed++;
  w.chrome = { storage: { local: { get: async () => ({ rpcToken: "tok" }) } } };
  w.fetch = async (url, init) => {
    const body = JSON.parse(init.body);
    calls.push(body);
    if (body.method === "download_status") {
      const r = status();
      if (r === "down") throw new Error("refused");
      return { status: 200, ok: true, json: async () => ({ result: r }) };
    }
    return { status: 200, ok: true, json: async () => ({ result: { ok: true } }) };
  };
  w.eval(libSrc);
  w.eval(confirmSrc);
  return { w, doc: w.document, closed: () => closed };
}

const running = (o = {}) => ({
  id: ID,
  name: "big.bin",
  url: "https://files.example.com/get?id=7",
  status: "downloading",
  downloaded: 1048576,
  total_size: 4194304,
  error: "",
  save_dir: "/home/u/Downloads",
  kind: "http",
  ...o,
});

test("renders the live status: name, host, size, percent, folder", async () => {
  const { doc } = open("?id=" + ID, () => running());
  await until(() => doc.getElementById("name").textContent === "big.bin");
  assert.equal(doc.getElementById("host").textContent, "files.example.com");
  assert.equal(doc.getElementById("percent").textContent, "25%");
  assert.match(doc.getElementById("size").textContent, /1\.0 MB of 4\.0 MB/);
  assert.match(doc.getElementById("folder").textContent, /\/home\/u\/Downloads/);
  assert.equal(doc.getElementById("state").textContent, "Downloading");
  assert.equal(doc.getElementById("bar").getAttribute("aria-valuenow"), "25");
  assert.equal(doc.getElementById("alert").hidden, true);
});

test("an empty name shows Resolving name and an unknown size says so", async () => {
  const { doc } = open("?id=" + ID, () => running({ name: "", total_size: 0, downloaded: 0 }));
  await until(() => doc.getElementById("size").textContent.startsWith("Size unknown"));
  assert.equal(doc.getElementById("name").textContent, "Resolving name...");
});

test("speed is computed from successive samples", async () => {
  let n = 0;
  const { doc } = open("?id=" + ID, () => running({ downloaded: 1000000 * ++n }));
  await until(() => /\/s$/.test(doc.getElementById("speed").textContent), 4000);
});

test("web-controlled text is never parsed as markup", async () => {
  const { doc } = open("?id=" + ID, () => running({ name: "<img src=x onerror=alert(1)>" }));
  await until(() => doc.getElementById("name").textContent.startsWith("<img"));
  assert.equal(doc.querySelectorAll("img").length, 0);
});

test("Start download calls confirm_download and closes the window", async () => {
  const calls = [];
  const { doc, closed } = open("?id=" + ID, () => running(), calls);
  await until(() => doc.getElementById("name").textContent === "big.bin");
  doc.getElementById("start").click();
  await until(() => closed() === 1);
  const c = calls.find((x) => x.method === "confirm_download");
  assert.deepEqual(c.params, { id: ID });
  assert.equal(
    calls.some((x) => x.method === "discard_download"),
    false
  );
});

test("Cancel calls discard_download, says so, then closes", async () => {
  const calls = [];
  const { doc, closed } = open("?id=" + ID, () => running(), calls);
  await until(() => doc.getElementById("name").textContent === "big.bin");
  doc.getElementById("cancel").click();
  await until(() => calls.some((x) => x.method === "discard_download"));
  await until(() => doc.getElementById("state").textContent === "Cancelled and removed");
  await until(() => closed() === 1);
  assert.equal(
    calls.some((x) => x.method === "confirm_download"),
    false
  );
});

test("Escape cancels", async () => {
  const calls = [];
  const { w, doc } = open("?id=" + ID, () => running(), calls);
  await until(() => doc.getElementById("name").textContent === "big.bin");
  doc.dispatchEvent(new w.KeyboardEvent("keydown", { key: "Escape" }));
  await until(() => calls.some((x) => x.method === "discard_download"));
});

test("an invalid id shows an error, offers Close and never calls Bystro", async () => {
  for (const q of ["", "?id=../../x", "?id=" + ID.slice(1)]) {
    const calls = [];
    const { doc, closed } = open(q, () => running(), calls);
    assert.equal(doc.getElementById("name").textContent, "Invalid download");
    assert.equal(doc.getElementById("start").hidden, true);
    assert.equal(doc.getElementById("cancel").textContent, "Close");
    doc.getElementById("cancel").click();
    assert.equal(closed(), 1);
    await sleep(50);
    assert.equal(calls.length, 0);
  }
});

test("a failed download shows the error in a role=alert element", async () => {
  const { doc } = open("?id=" + ID, () => running({ status: "failed", error: "HTTP 403" }));
  await until(() => !doc.getElementById("alert").hidden);
  const a = doc.getElementById("alert");
  assert.equal(a.getAttribute("role"), "alert");
  assert.match(a.textContent, /HTTP 403/);
  assert.equal(doc.getElementById("state").textContent, "Failed: HTTP 403");
});

test("when Bystro is unreachable a note appears and the buttons stay", async () => {
  const { doc } = open("?id=" + ID, () => "down");
  await until(() => /not reachable/.test(doc.getElementById("note").textContent));
  assert.equal(doc.getElementById("start").disabled, false);
  assert.equal(doc.getElementById("cancel").disabled, false);
});
