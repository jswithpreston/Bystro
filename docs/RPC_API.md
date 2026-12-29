# JSON-RPC API (browser extension daemon)

Endpoint: `POST http://127.0.0.1:18442/` (any path). JSON-RPC 2.0, one request per call.
Batches are not supported.

## Required on every request

| Header | Value |
|--------|-------|
| `Authorization` | `Bearer <pairing token>` (shown in the app under Browser Integration) |
| `Content-Type` | `application/json` |
| `Host` | `127.0.0.1:18442` or `localhost:18442` |
| `Origin` | absent, or a `chrome-extension://` / `moz-extension://` origin |

Transport errors use HTTP status: `401` bad or missing token, `403` bad Host or Origin,
`405` not POST, `413` body over 64 KiB, `415` wrong content type. Everything else, including
RPC errors, is HTTP 200. A request without an `id` is a notification and gets `204`.

## `ping`

```json
{"jsonrpc":"2.0","method":"ping","id":1}
```

Result: `"pong"`. Use it to test the token and reachability.

## `catch_download`

```json
{"jsonrpc":"2.0","method":"catch_download","id":2,"params":{
  "url": "https://example.com/file.iso",
  "filename": "file.iso",
  "referrer": "https://example.com/downloads",
  "cookies": "sid=abc; theme=dark",
  "user_agent": "Mozilla/5.0 ..."
}}
```

| Param | Required | Notes |
|-------|----------|-------|
| `url` | yes | `http` or `https` only |
| `filename` | no | Reduced to a safe file name. If missing, taken from the server's `Content-Disposition`, then the URL |
| `referrer` | no | Used only if it is an http(s) URL |
| `cookies` | no | Sent as `Cookie` on every request of this download. Memory only |
| `user_agent` | no | Sent as `User-Agent` |
| `sha256` | no | Expected SHA-256 (64 hex digits). A different hash fails the download and nothing is saved |

Any `size` field is ignored: the engine reads the real size from the server.

Result: `{"status":"started","download_id":"<uuid>"}`

## Errors

| Code | Meaning |
|------|---------|
| -32700 | Body is not JSON |
| -32600 | Not a request object (for example a batch) |
| -32601 | Unknown method |
| -32602 | Missing or invalid params (for example a `file:` URL) |
| -32603 | The download could not be queued or started |

Example: `{"jsonrpc":"2.0","error":{"code":-32602,"message":"Unsupported URL scheme: file"},"id":2}`
