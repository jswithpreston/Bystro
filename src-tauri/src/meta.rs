// Link metadata detection for the "Add download" dialog.

use crate::download_engine::{build_client, build_client_with, probe};
use crate::resolver;
use crate::security::{name_from_url, sanitize_filename, validate_source, validate_url, Source};
use serde::Serialize;
use std::time::Duration;
use ts_rs::TS;

#[derive(Debug, Serialize, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub name: String,
    /// 0 when the server does not report a size.
    #[ts(type = "number")]
    pub size: u64,
    pub supports_range: bool,
    pub category: String,
    /// True when the link was a web page and yt-dlp found the real media file.
    pub via_resolver: bool,
}

pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok();
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Extract a filename from a `Content-Disposition` header (RFC 6266 / 5987).
/// The result is untrusted: callers must still run it through `sanitize_filename`.
pub fn parse_content_disposition(v: &str) -> Option<String> {
    let lower = v.to_ascii_lowercase();
    if let Some(idx) = lower.find("filename*=") {
        let rest = v[idx + "filename*=".len()..].split(';').next()?.trim();
        // charset'lang'percent-encoded
        let encoded = rest.splitn(3, '\'').nth(2).unwrap_or(rest);
        let name = percent_decode(encoded.trim_matches('"'));
        if !name.trim().is_empty() {
            return Some(name);
        }
    }
    // plain filename=, taking care not to match the filename* form
    let mut search_from = 0;
    while let Some(rel) = lower[search_from..].find("filename=") {
        let idx = search_from + rel;
        let rest = v[idx + "filename=".len()..].trim_start();
        let name = if let Some(q) = rest.strip_prefix('"') {
            q.split('"').next().unwrap_or("").to_string()
        } else {
            rest.split(';').next().unwrap_or("").trim().to_string()
        };
        if !name.is_empty() {
            return Some(name);
        }
        search_from = idx + 1;
    }
    None
}

pub fn categorize(name: &str, content_type: &str) -> &'static str {
    let ct = content_type.to_ascii_lowercase();
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let ext = ext.as_str();
    if ct.starts_with("video/") || ["mp4", "mkv", "avi", "mov", "webm"].contains(&ext) {
        "videos"
    } else if ct.contains("pdf")
        || ["pdf", "epub", "docx", "xlsx", "txt", "odt", "csv"].contains(&ext)
    {
        "documents"
    } else if ct.contains("zip")
        || ct.contains("compressed")
        || ["zip", "tar", "gz", "xz", "7z", "rar", "bz2", "zst"].contains(&ext)
    {
        "archives"
    } else if [
        "iso", "exe", "msi", "deb", "rpm", "appimage", "dmg", "apk", "flatpak",
    ]
    .contains(&ext)
    {
        "applications"
    } else {
        "other"
    }
}

/// A display name for a link that has no probe step (magnet, torrent URL, FTP).
pub fn name_for_source(source: &Source) -> String {
    use crate::kind::Kind;
    if source.kind == Kind::Magnet {
        let dn = source
            .url
            .split(['?', '&'])
            .find_map(|p| p.strip_prefix("dn="))
            .map(|v| percent_decode(&v.replace('+', " ")))
            .map(|v| sanitize_filename(&v));
        return dn.unwrap_or_else(|| "magnet download".to_string());
    }
    reqwest::Url::parse(&source.url)
        .map(|u| name_from_url(&u))
        .unwrap_or_else(|_| "download".to_string())
}

pub async fn fetch_meta(raw_url: &str) -> Result<Meta, String> {
    let source = validate_source(raw_url)?;
    if source.kind == crate::kind::Kind::Ftp {
        let (name, size) = crate::ftp::fetch_meta(raw_url.trim()).await?;
        let category = categorize(&name, "");
        return Ok(Meta {
            name,
            size,
            supports_range: true,
            category: category.to_string(),
            via_resolver: false,
        });
    }
    if source.kind != crate::kind::Kind::Http {
        // No HEAD probe for these; the backend learns the real size when it starts.
        return Ok(Meta {
            name: name_for_source(&source),
            size: 0,
            supports_range: false,
            category: "other".to_string(),
            via_resolver: false,
        });
    }
    let mut url = validate_url(&source.url)?;
    let mut client = build_client().map_err(|e| e.to_string())?;
    // File-sharing links (Drive, Dropbox, OneDrive, MediaFire) become a direct file URL first.
    let mut site_name = None;
    if let Some(s) = crate::sites::resolve(url.as_str(), &Default::default()).await? {
        url = validate_url(&s.url)?;
        client = build_client_with(s.headers.headers()).map_err(|e| e.to_string())?;
        site_name = s.name.map(|n| sanitize_filename(&n));
    }
    // A server that refuses the direct check (TikTok: HTTP 403) may still be a video page yt-dlp
    // can open, so a refusal is treated as "a web page" and sent to the resolver below.
    let mut refusal: Option<String> = None;
    let p = match tokio::time::timeout(Duration::from_secs(15), probe(&client, url.as_str()))
        .await
        .map_err(|_| "Timed out contacting the server".to_string())?
    {
        Ok(p) => p,
        Err(e) => match crate::download_engine::refusal_as_page(&e, url.as_str()) {
            Some(page) => {
                refusal = Some(format!("{e:#}"));
                page
            }
            None => return Err(format!("{e:#}")),
        },
    };

    if resolver::is_stream_manifest(p.content_type.as_deref(), &p.final_url) {
        let stem =
            name_from_url(&reqwest::Url::parse(&p.final_url).unwrap_or_else(|_| url.clone()));
        let stem = stem.rsplit_once('.').map(|(s, _)| s).unwrap_or(&stem);
        return Ok(Meta {
            name: sanitize_filename(&format!("{stem}.mp4")),
            size: 0,
            supports_range: false,
            category: "videos".to_string(),
            via_resolver: true,
        });
    }

    let page_url = reqwest::Url::parse(&p.final_url).unwrap_or_else(|_| url.clone());
    let name = p
        .content_disposition
        .as_deref()
        .and_then(parse_content_disposition)
        .map(|n| sanitize_filename(&n))
        .or(site_name)
        .unwrap_or_else(|| name_from_url(&page_url));

    if resolver::is_web_page(
        p.content_type.as_deref(),
        p.content_disposition.as_deref(),
        &name,
    ) {
        // A web page: never present it as a file. Ask yt-dlp for the real media.
        let r = match resolver::resolve_media(url.as_str()).await.map_err(|e| {
            let msg = e.user_message();
            match &refusal {
                Some(r) => format!("{msg} (the server also refused a direct check: {r})"),
                None => msg,
            }
        })? {
            resolver::Media::Direct(r) => r,
            resolver::Media::Streaming { title } => {
                // Only HLS/DASH: yt-dlp will do the download itself; the size is unknown.
                return Ok(Meta {
                    name: sanitize_filename(&format!("{title}.mp4")),
                    size: 0,
                    supports_range: false,
                    category: "videos".to_string(),
                    via_resolver: true,
                });
            }
        };
        let client = build_client_with(r.headers.headers()).map_err(|e| e.to_string())?;
        let rp = match tokio::time::timeout(Duration::from_secs(15), probe(&client, &r.url)).await {
            Ok(Ok(rp)) => rp,
            // Bystro cannot fetch this media link itself (TikTok serves it only to yt-dlp's own
            // session), so yt-dlp will do the download: show what yt-dlp told us.
            _ => {
                let category = categorize(&r.name, "").to_string();
                return Ok(Meta {
                    size: r.size.unwrap_or(0),
                    supports_range: false,
                    category,
                    name: r.name,
                    via_resolver: true,
                });
            }
        };
        if resolver::is_web_page(
            rp.content_type.as_deref(),
            rp.content_disposition.as_deref(),
            &r.name,
        ) {
            return Err("yt-dlp returned another web page instead of a media file".into());
        }
        let category = categorize(&r.name, rp.content_type.as_deref().unwrap_or("")).to_string();
        return Ok(Meta {
            size: rp.size.or(r.size).unwrap_or(0),
            supports_range: rp.accept_ranges && rp.size.is_some(),
            category,
            name: r.name,
            via_resolver: true,
        });
    }

    let category = categorize(&name, p.content_type.as_deref().unwrap_or("")).to_string();
    Ok(Meta {
        name,
        size: p.size.unwrap_or(0),
        supports_range: p.accept_ranges && p.size.is_some(),
        category,
        via_resolver: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_disposition_variants() {
        assert_eq!(
            parse_content_disposition(r#"attachment; filename="a b.zip""#).as_deref(),
            Some("a b.zip")
        );
        assert_eq!(
            parse_content_disposition("attachment; filename=plain.iso").as_deref(),
            Some("plain.iso")
        );
        assert_eq!(
            parse_content_disposition("attachment; filename*=UTF-8''na%C3%AFve%20file.txt")
                .as_deref(),
            Some("naïve file.txt")
        );
        // filename* wins over filename
        assert_eq!(
            parse_content_disposition(
                r#"attachment; filename="fallback.txt"; filename*=UTF-8''real.txt"#
            )
            .as_deref(),
            Some("real.txt")
        );
        assert_eq!(parse_content_disposition("inline"), None);
        assert_eq!(parse_content_disposition("attachment; filename="), None);
    }

    #[test]
    fn hostile_disposition_is_neutralized_by_sanitizer() {
        let raw =
            parse_content_disposition(r#"attachment; filename="../../etc/cron.d/x""#).unwrap();
        assert_eq!(sanitize_filename(&raw), "x");
    }

    #[test]
    fn percent_decode_handles_truncated_escapes() {
        assert_eq!(percent_decode("a%2"), "a%2");
        assert_eq!(percent_decode("%"), "%");
        assert_eq!(percent_decode("%41x"), "Ax");
        assert_eq!(percent_decode("%é9"), "%é9"); // multibyte after '%' must not panic
    }

    #[test]
    fn category_sniffing() {
        assert_eq!(categorize("a.mkv", ""), "videos");
        assert_eq!(categorize("a.bin", "video/mp4"), "videos");
        assert_eq!(categorize("a.pdf", ""), "documents");
        assert_eq!(categorize("a.tar.gz", ""), "archives");
        assert_eq!(
            categorize("ubuntu.iso", "application/octet-stream"),
            "applications"
        );
        assert_eq!(categorize("noext", ""), "other");
    }
}
