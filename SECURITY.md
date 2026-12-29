# Security

## Reporting a vulnerability

Please do not open a public issue. Use GitHub's private vulnerability reporting on this
repository (Security tab, "Report a vulnerability"). Include the version, steps to reproduce
and the impact. You will get a first reply within a few days.

## Threat model

Bystro is a local desktop app. The main trust boundaries are:

| Boundary | Untrusted input | Defences |
|----------|-----------------|----------|
| Browser to daemon (`127.0.0.1:18442`) | Any web page can send requests to localhost; DNS rebinding can make a hostile site look like `localhost` | Bearer token (constant-time compare, stored `0600`), `Host` must be `127.0.0.1` or `localhost` with the right port, `Origin` must be a browser-extension origin, `Content-Type: application/json`, 64 KiB body limit, 64 connection cap, 10 s header timeout |
| Remote server to engine | File names, headers, redirects, range responses | File names reduced to one safe path component, saved only inside the save directory, existing files never overwritten, `Content-Range` checked, only `http` and `https` URLs |
| Torrent metadata and peers | File names in a `.torrent` or magnet metadata, `.torrent` URLs, peers | Every path component checked (`..`, separators, NUL, empty are refused) before anything is written; downloads go to a staging folder inside the save directory; `.torrent` limited to 10 MB, http/https only; open/reveal restricted to the save directory; no seeding after completion |
| Extension to daemon | URLs, cookies, referrer | Cookies are off by default, need an optional all-sites permission, are held in memory only and never logged or stored |
| Model output to UI | AI Organizer text (feature currently disabled) | Escaped before display, never executed |

## Known limits

- When a link is a web page, Bystro runs the optional external `yt-dlp` program as your user on the
  URL you supplied. It is started without a shell, the URL is passed after `--`, it has a 60 second
  timeout, and only the resulting http(s) URL, a sanitized file name and the User-Agent, Referer and
  Cookie headers are used. yt-dlp itself fetches the page, so keep it updated.

- **Helper programs** (`yt-dlp`, `ffmpeg` through it, `megatools`) run as your user, never through a shell.
  Every argument is an array element and the link comes after `--`, so a link cannot become an option.
  yt-dlp is started with `--ignore-config` so a config file cannot add `--exec`. Helpers work in a private
  folder under Bystro's temp directory; whatever they produce is renamed through the file-name sanitizer,
  moved to a unique name inside the save directory, and their output text is only parsed for numbers and
  shown (shortened) in error messages. Pause terminates the helper's whole process group. A malicious
  site or Mega share can still make these tools fetch and parse hostile data, so keep them updated.
- **File-sharing resolvers** only follow a confirmation form or download button whose target stays on the
  site's own domains, cap page size, and use timeouts. Cookies set by the site are held in memory only.
- Torrent traffic goes directly to peers, so they see your IP address. While a torrent downloads it
  also uploads pieces to peers (normal BitTorrent); it stops when the torrent finishes or is paused.
  Bystro has no VPN or proxy option for torrents yet.
- Anything running as your user can read the pairing token file in the app data directory.
- Downloads from private or loopback addresses are allowed, because downloading from a LAN
  server is a legitimate use. Bystro does not block them.
- The pairing token is shown in the app's Browser Integration tab. Treat it like a password.
- FTP (`ftp://`) is cleartext: the user name, password and file contents can be read on the network.
  Prefer `ftps://` where the server offers it. FTPS uses explicit TLS and verifies the server
  certificate against the built-in web roots; a self-signed certificate is refused. A password in the
  link is held in memory only (never written to the database or the log), so an FTP download that needs
  one cannot resume after Bystro restarts and fails with a message asking you to add the link again.
- Cookies are not persisted, so a logged-in download cannot resume after Bystro restarts.

## Dependencies

CI runs `cargo audit` and `npm audit --audit-level=high`.
