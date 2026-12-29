// Fixed-content HTTP file server with Range support (HEAD, 200 and 206).
import { createServer } from "node:http";
import { createHash } from "node:crypto";

export const sha256 = (buf) => createHash("sha256").update(buf).digest("hex");

/** `files` maps a URL path (e.g. "/a.bin") to a Buffer. Resolves to { url, close }. */
export async function startFileServer(files) {
  const server = createServer((req, res) => {
    const path = new URL(req.url, "http://x").pathname;
    const body = files[path];
    if (!body) {
      res.writeHead(404).end();
      return;
    }
    const head = {
      "Content-Type": "application/octet-stream",
      "Content-Disposition": `attachment; filename="${path.slice(1)}"`,
      "Accept-Ranges": "bytes",
      ETag: `"${sha256(body).slice(0, 16)}"`,
    };
    const m = /^bytes=(\d*)-(\d*)$/.exec(req.headers.range ?? "");
    if (m && (m[1] || m[2])) {
      let start = m[1] ? Number(m[1]) : Math.max(0, body.length - Number(m[2]));
      let end = m[1] && m[2] ? Number(m[2]) : body.length - 1;
      end = Math.min(end, body.length - 1);
      if (start > end) {
        res.writeHead(416, { "Content-Range": `bytes */${body.length}` }).end();
        return;
      }
      res.writeHead(206, {
        ...head,
        "Content-Range": `bytes ${start}-${end}/${body.length}`,
        "Content-Length": end - start + 1,
      });
      res.end(req.method === "HEAD" ? undefined : body.subarray(start, end + 1));
      return;
    }
    res.writeHead(200, { ...head, "Content-Length": body.length });
    res.end(req.method === "HEAD" ? undefined : body);
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  return {
    url: `http://127.0.0.1:${server.address().port}`,
    close: () => new Promise((resolve) => server.close(resolve)),
  };
}
