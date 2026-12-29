// Input validation helpers: filenames, URLs and connection counts.
// Everything that crosses a trust boundary (IPC, RPC, remote headers) goes through here.

use crate::segment_allocator::MAX_CONNECTIONS;
use std::path::{Path, PathBuf};

const MAX_NAME_BYTES: usize = 200;
const FALLBACK_NAME: &str = "download.bin";
const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Reduce an untrusted name to a single safe path component.
pub fn sanitize_filename(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = last
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        .collect();
    let mut name = cleaned.trim().trim_matches('.').trim().to_string();
    if name.is_empty() {
        return FALLBACK_NAME.to_string();
    }
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    if WINDOWS_RESERVED.contains(&stem.as_str()) {
        name.insert(0, '_');
    }
    if name.len() > MAX_NAME_BYTES {
        let mut end = MAX_NAME_BYTES;
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        name.truncate(end);
    }
    name
}

/// Accept only absolute http(s) URLs with a host.
pub fn validate_url(raw: &str) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(raw.trim()).map_err(|e| format!("Invalid URL: {e}"))?;
    match url.scheme() {
        "http" | "https" => {}
        other => return Err(format!("Unsupported URL scheme: {other}")),
    }
    if url.host_str().is_none() {
        return Err("URL has no host".into());
    }
    Ok(url)
}

/// Is this a Mega (mega.nz / mega.co.nz) link? These are downloaded with `megatools`.
pub fn is_mega_url(url: &reqwest::Url) -> bool {
    matches!(
        url.host_str().map(str::to_ascii_lowercase).as_deref(),
        Some("mega.nz" | "www.mega.nz" | "mega.co.nz" | "www.mega.co.nz")
    )
}

/// Shown when a Mega link is added and `megatools` is not installed.
pub const MEGA_MISSING_MESSAGE: &str =
    "Mega links need megatools (sudo dnf install megatools / sudo apt install megatools).";

/// What a user may paste into Bystro, after validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub kind: crate::kind::Kind,
    /// Normalised text: the URL, or the full `magnet:?...` link.
    pub url: String,
}

const MAX_MAGNET_LEN: usize = 8192;

/// Validate anything Bystro can download and say which backend handles it:
/// `http(s)://` (range engine, or the torrent backend when the path ends in `.torrent`),
/// `ftp(s)://`, and `magnet:?xt=urn:btih:...`.
pub fn validate_source(raw: &str) -> Result<Source, String> {
    use crate::kind::Kind;
    let t = raw.trim();
    if t.len() >= 7 && t[..7].eq_ignore_ascii_case("magnet:") {
        if t.len() > MAX_MAGNET_LEN {
            return Err("Magnet link is too long".into());
        }
        let has_btih = t
            .split(['?', '&'])
            .any(|p| p.len() > 12 && p[..12].eq_ignore_ascii_case("xt=urn:btih:"));
        if !has_btih {
            return Err("Magnet link has no BitTorrent info hash (xt=urn:btih:...)".into());
        }
        return Ok(Source {
            kind: Kind::Magnet,
            url: t.to_string(),
        });
    }
    let url = reqwest::Url::parse(t).map_err(|e| format!("Invalid URL: {e}"))?;
    match url.scheme() {
        "http" | "https" => {
            let url = validate_url(t)?;
            if is_mega_url(&url) {
                if crate::delegated::megatools_path().is_none() {
                    return Err(MEGA_MISSING_MESSAGE.to_string());
                }
                return Ok(Source {
                    kind: Kind::External,
                    url: url.to_string(),
                });
            }
            let kind = if url.path().to_ascii_lowercase().ends_with(".torrent") {
                Kind::Torrent
            } else {
                Kind::Http
            };
            Ok(Source {
                kind,
                url: url.to_string(),
            })
        }
        "ftp" | "ftps" => {
            if url.host_str().is_none() {
                return Err("URL has no host".into());
            }
            Ok(Source {
                kind: Kind::Ftp,
                url: url.to_string(),
            })
        }
        other => Err(format!("Unsupported link type: {other}")),
    }
}

/// Derive a filename from a URL path, falling back to a default.
pub fn name_from_url(url: &reqwest::Url) -> String {
    let seg = url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .unwrap_or("");
    sanitize_filename(seg)
}

pub fn clamp_connections(n: usize) -> usize {
    n.clamp(1, MAX_CONNECTIONS)
}

/// Canonicalize `path` and return it only if it exists and lies inside `base`
/// (symlinks and `..` are resolved first, so they cannot be used to escape).
pub fn existing_path_within(base: &Path, path: &Path) -> Result<PathBuf, String> {
    let base = base
        .canonicalize()
        .map_err(|_| "the save directory does not exist".to_string())?;
    let real = path
        .canonicalize()
        .map_err(|_| "the file no longer exists".to_string())?;
    if real.starts_with(&base) {
        Ok(real)
    } else {
        Err("the file is outside the save directory".into())
    }
}

/// Pick a path in `dir` for `name` that does not exist yet: `name`, `name (1).ext`, ...
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let name = sanitize_filename(name);
    let first = dir.join(&name);
    if !first.exists() {
        return first;
    }
    let p = Path::new(&name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("download");
    let ext = p.extension().and_then(|s| s.to_str());
    for i in 1..10_000 {
        let candidate = match ext {
            Some(e) => format!("{stem} ({i}).{e}"),
            None => format!("{stem} ({i})"),
        };
        let path = dir.join(candidate);
        if !path.exists() {
            return path;
        }
    }
    dir.join(format!("{}-{}", uuid::Uuid::new_v4(), name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_path_components() {
        assert_eq!(sanitize_filename("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_filename("..\\..\\win\\evil.exe"), "evil.exe");
        assert_eq!(sanitize_filename("/abs/path/file.iso"), "file.iso");
    }

    #[test]
    fn rejects_dots_empty_and_controls() {
        for bad in ["", ".", "..", "   ", "/", "a/..", "\0\u{1}"] {
            assert_eq!(sanitize_filename(bad), FALLBACK_NAME, "input {bad:?}");
        }
        assert_eq!(sanitize_filename("a\0b\nc.txt"), "abc.txt");
    }

    #[test]
    fn handles_reserved_and_long_names() {
        assert_eq!(sanitize_filename("con.txt"), "_con.txt");
        let long = "é".repeat(300);
        let out = sanitize_filename(&long);
        assert!(out.len() <= MAX_NAME_BYTES);
        assert!(out.chars().all(|c| c == 'é'));
    }

    #[test]
    fn url_scheme_validation() {
        assert!(validate_url("https://example.com/a.bin").is_ok());
        assert!(validate_url("http://127.0.0.1:8080/a").is_ok());
        for bad in [
            "file:///etc/passwd",
            "ftp://x/y",
            "javascript:alert(1)",
            "data:text/plain,hi",
            "not a url",
            "",
        ] {
            assert!(validate_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn connection_clamp() {
        assert_eq!(clamp_connections(0), 1);
        assert_eq!(clamp_connections(8), 8);
        assert_eq!(clamp_connections(usize::MAX), MAX_CONNECTIONS);
    }

    #[test]
    fn existing_path_within_blocks_escapes() {
        let root = std::env::temp_dir().join(format!("bystro-pw-{}", uuid::Uuid::new_v4()));
        let base = root.join("save");
        let other = root.join("other");
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(base.join("ok.bin"), b"x").unwrap();
        std::fs::write(other.join("secret.txt"), b"x").unwrap();

        assert!(existing_path_within(&base, &base.join("ok.bin")).is_ok());
        assert!(existing_path_within(&base, &base.join("missing.bin")).is_err());
        assert!(existing_path_within(&base, &other.join("secret.txt")).is_err());
        let dotdot = base.join("..").join("other").join("secret.txt");
        assert!(existing_path_within(&base, &dotdot).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(other.join("secret.txt"), base.join("link")).unwrap();
            assert!(existing_path_within(&base, &base.join("link")).is_err());
        }
        // a sibling that merely shares a name prefix is not inside
        let sibling = root.join("save-evil");
        std::fs::create_dir_all(&sibling).unwrap();
        std::fs::write(sibling.join("a"), b"x").unwrap();
        assert!(existing_path_within(&base, &sibling.join("a")).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unique_path_avoids_collisions() {
        let dir = std::env::temp_dir().join(format!("bystro-up-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        std::fs::write(dir.join("a (1).txt"), b"x").unwrap();
        assert_eq!(unique_path(&dir, "a.txt"), dir.join("a (2).txt"));
        assert_eq!(unique_path(&dir, "../b.txt"), dir.join("b.txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn reserved_device_names_get_an_underscore_even_after_traversal() {
        for (input, want) in [
            ("con", "_con"),
            ("../con", "_con"),
            ("..\\..\\nul", "_nul"),
            ("/aux", "_aux"),
        ] {
            assert_eq!(sanitize_filename(input), want, "{input}");
        }
    }

    proptest! {
        /// Whatever a remote server or page sends, the result is one safe path component.
        #[test]
        fn sanitized_names_are_always_a_single_safe_component(raw in "\\PC{0,400}") {
            let name = sanitize_filename(&raw);
            prop_assert!(!name.is_empty());
            prop_assert!(name.len() <= 200);
            prop_assert!(name != "." && name != "..");
            prop_assert!(!name.contains('/') && !name.contains('\\'));
            prop_assert!(!name.chars().any(|c| c.is_control()));
            let dir = std::path::Path::new("/save");
            let joined = dir.join(&name);
            prop_assert_eq!(joined.parent(), Some(dir));
        }

        #[test]
        fn traversal_attempts_never_escape(prefix in "(\\.\\./|\\.\\.\\\\|/|\\\\){0,6}", leaf in "[a-z]{1,8}") {
            let name = sanitize_filename(&format!("{prefix}{leaf}"));
            // The traversal prefix is always stripped. A leaf that is a reserved Windows device
            // name (con, nul, aux, prn) is deliberately given a leading underscore.
            prop_assert!(name == leaf || name == format!("_{leaf}"), "{name:?} from {leaf:?}");
            prop_assert!(!name.contains(['/', '\\']));
        }

        #[test]
        fn url_validation_only_accepts_http_and_https(raw in "\\PC{0,120}") {
            if let Ok(u) = validate_url(&raw) {
                prop_assert!(u.scheme() == "http" || u.scheme() == "https");
                prop_assert!(u.host_str().is_some());
            }
        }
    }
}

#[cfg(test)]
mod source_tests {
    use super::*;
    use crate::kind::Kind;

    #[test]
    fn classifies_what_users_paste() {
        let k = |s: &str| validate_source(s).map(|x| x.kind);
        assert_eq!(k("https://example.com/a.zip"), Ok(Kind::Http));
        assert_eq!(k("https://example.com/a.ISO.torrent"), Ok(Kind::Torrent));
        assert_eq!(k("ftp://example.com/pub/a.iso"), Ok(Kind::Ftp));
        assert_eq!(k("ftps://example.com/a"), Ok(Kind::Ftp));
        assert_eq!(
            k("magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a&dn=x"),
            Ok(Kind::Magnet)
        );
        assert_eq!(
            k("  MAGNET:?dn=x&xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a "),
            Ok(Kind::Magnet)
        );
    }

    #[test]
    fn rejects_everything_else() {
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "magnet:?dn=no-hash",
            "ftp://",
            "not a url",
            "",
        ] {
            assert!(validate_source(bad).is_err(), "{bad} should be rejected");
        }
        let long = format!("magnet:?xt=urn:btih:abc&dn={}", "a".repeat(9000));
        assert!(validate_source(&long).is_err());
    }
}
