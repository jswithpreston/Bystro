//! File-sharing links: turn a share-page URL into a direct file URL.
//!
//! Supported: Google Drive, Dropbox, OneDrive (personal) and MediaFire. The result is an
//! ordinary http(s) URL, so the normal range engine does the transfer (resume, speed limit,
//! hash checks all still apply). Nothing here is downloaded as the "file" itself.
//!
//! HONESTY NOTE: these sites change their pages and APIs often and the author could not reach
//! them from the build machine. The logic follows how the sites behaved when this was written
//! and is tested only against HAND-WRITTEN approximations of their pages (tests/fixtures/sites/)
//! served by a scripted local server. Real-site behaviour is unverified.
//!
//! Safety: only absolute http(s) URLs are produced (`validate_url`), form targets and direct
//! links found in pages must stay on the site's own domains, page bodies are size-capped, and
//! every request has a timeout.

use crate::download_engine::RequestContext;
use crate::security::validate_url;
use base64::Engine as _;
use reqwest::header::{CONTENT_DISPOSITION, CONTENT_TYPE, SET_COOKIE};
use reqwest::Url;
use std::collections::HashMap;
use std::time::Duration;

const MAX_PAGE_BYTES: usize = 2 * 1024 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(25);
const MAX_STEPS: usize = 4;
const BROWSER_UA: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    Drive,
    Dropbox,
    OneDrive,
    MediaFire,
}

/// A direct file found behind a share link.
#[derive(Debug, Clone)]
pub struct SiteResolved {
    pub url: String,
    /// File name when the site said one.
    pub name: Option<String>,
    /// Cookies the site set that the file request needs (memory only).
    pub headers: RequestContext,
}

/// Test knob: `host:port=site` pairs (site is drive|dropbox|onedrive|mediafire) make a local
/// test server act as that site, and its own origin replaces the real endpoints.
fn test_sites() -> Vec<(String, Site)> {
    let Ok(v) = std::env::var("BYSTRO_SITES_TEST_HOSTS") else {
        return Vec::new();
    };
    v.split(',')
        .filter_map(|p| {
            let (h, s) = p.split_once('=')?;
            let site = match s.trim() {
                "drive" => Site::Drive,
                "dropbox" => Site::Dropbox,
                "onedrive" => Site::OneDrive,
                "mediafire" => Site::MediaFire,
                _ => return None,
            };
            Some((h.trim().to_ascii_lowercase(), site))
        })
        .collect()
}

fn authority(url: &Url) -> String {
    match url.port() {
        Some(p) => format!("{}:{p}", url.host_str().unwrap_or("").to_ascii_lowercase()),
        None => url.host_str().unwrap_or("").to_ascii_lowercase(),
    }
}

fn is_test_origin(url: &Url) -> bool {
    let a = authority(url);
    test_sites().iter().any(|(h, _)| *h == a)
}

fn origin(url: &Url) -> String {
    format!("{}://{}", url.scheme(), authority(url))
}

/// Which site (if any) does this URL belong to?
pub fn detect(url: &Url) -> Option<Site> {
    let a = authority(url);
    if let Some((_, s)) = test_sites().into_iter().find(|(h, _)| *h == a) {
        return Some(s);
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let is = |d: &str| host == d || host.ends_with(&format!(".{d}"));
    if host == "drive.google.com"
        || host == "docs.google.com"
        || host == "drive.usercontent.google.com"
    {
        Some(Site::Drive)
    } else if is("dropbox.com") {
        Some(Site::Dropbox)
    } else if host == "1drv.ms" || host == "onedrive.live.com" {
        Some(Site::OneDrive)
    } else if is("mediafire.com")
        && host != "download.mediafire.com"
        && !host.starts_with("download")
    {
        Some(Site::MediaFire)
    } else {
        None
    }
}

/// Resolve a share link. `Ok(None)` means "not a share link, treat it as a plain URL".
pub async fn resolve(url: &str, ctx: &RequestContext) -> Result<Option<SiteResolved>, String> {
    let parsed = validate_url(url)?;
    let Some(site) = detect(&parsed) else {
        return Ok(None);
    };
    match site {
        Site::Dropbox => Ok(dropbox_direct(&parsed).map(|u| SiteResolved {
            url: u,
            name: None,
            headers: RequestContext::default(),
        })),
        Site::Drive => drive(&parsed, ctx).await,
        Site::OneDrive => onedrive(&parsed).await,
        Site::MediaFire => mediafire(&parsed, ctx).await,
    }
}

fn http_client(ctx: &RequestContext) -> Result<reqwest::Client, String> {
    let mut h = ctx.headers();
    if !h.contains_key(reqwest::header::USER_AGENT) {
        h.insert(
            reqwest::header::USER_AGENT,
            reqwest::header::HeaderValue::from_static(BROWSER_UA),
        );
    }
    reqwest::Client::builder()
        .default_headers(h)
        .connect_timeout(Duration::from_secs(15))
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------------------------
// Dropbox: pure rewrite, no network.

/// `?dl=0` (or no `dl`) becomes `?dl=1`, which makes Dropbox answer with the file (via a
/// redirect to its content host, which the range engine follows). Links already on
/// `dl.dropboxusercontent.com` are left as they are. Folder links come back as a zip.
pub fn dropbox_direct(url: &Url) -> Option<String> {
    let host = url.host_str()?.to_ascii_lowercase();
    if host == "dl.dropboxusercontent.com" || host.ends_with(".dropboxusercontent.com") {
        return Some(url.to_string());
    }
    let mut u = url.clone();
    let pairs: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| k != "dl" && k != "raw")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    {
        let mut q = u.query_pairs_mut();
        q.clear();
        for (k, v) in &pairs {
            q.append_pair(k, v);
        }
        q.append_pair("dl", "1");
    }
    u.set_fragment(None);
    Some(u.to_string())
}

// ---------------------------------------------------------------------------------------------
// Google Drive

fn is_id_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// The file id in the Drive link shapes Bystro knows.
pub fn drive_file_id(url: &Url) -> Result<String, String> {
    let segs: Vec<&str> = url.path_segments().map(|s| s.collect()).unwrap_or_default();
    let host = url.host_str().unwrap_or("");
    if host == "docs.google.com"
        && segs
            .iter()
            .any(|s| matches!(*s, "document" | "spreadsheets" | "presentation" | "forms"))
    {
        return Err("Google Docs, Sheets and Slides must be exported from Drive; Bystro downloads real files only.".into());
    }
    if segs.contains(&"folders") || segs.first() == Some(&"drive") {
        return Err("Google Drive folders cannot be downloaded; open a single file link.".into());
    }
    // /file/d/ID/view  (also /u/0/file/d/ID/view)
    if let Some(i) = segs.iter().position(|s| *s == "d") {
        if i > 0 && segs[i - 1] == "file" {
            if let Some(id) = segs
                .get(i + 1)
                .filter(|s| !s.is_empty() && s.chars().all(is_id_char))
            {
                return Ok((*id).to_string());
            }
        }
    }
    // /open?id=ID, /uc?id=ID, /download?id=ID
    let id = url
        .query_pairs()
        .find(|(k, _)| k == "id")
        .map(|(_, v)| v.into_owned());
    match id {
        Some(id) if !id.is_empty() && id.chars().all(is_id_char) => Ok(id),
        _ => Err("This Google Drive link has no file id Bystro can use.".into()),
    }
}

const DRIVE_SIGN_IN: &str = "This Google Drive file is private: sign in required. Share it as \"Anyone with the link\", or send the page from your browser with the Bystro extension while signed in.";

fn drive_form_allowed(action: &Url, test: Option<&Url>) -> bool {
    if let Some(t) = test {
        return authority(action) == authority(t);
    }
    let host = action.host_str().unwrap_or("").to_ascii_lowercase();
    action.scheme() == "https"
        && (host == "google.com"
            || host.ends_with(".google.com")
            || host.ends_with(".googleusercontent.com"))
}

async fn drive(url: &Url, ctx: &RequestContext) -> Result<Option<SiteResolved>, String> {
    let id = drive_file_id(url)?;
    let test = is_test_origin(url).then(|| url.clone());
    let base = if test.is_some() {
        origin(url)
    } else {
        "https://drive.google.com".to_string()
    };
    let mut cur = format!("{base}/uc?export=download&id={id}");
    let client = http_client(ctx)?;
    let mut cookies: Vec<String> = Vec::new();
    for _ in 0..MAX_STEPS {
        let resp = client
            .get(&cur)
            .send()
            .await
            .map_err(|e| format!("Could not reach Google Drive: {e}"))?;
        for c in resp.headers().get_all(SET_COOKIE) {
            if let Some(nv) = c.to_str().ok().and_then(|c| c.split(';').next()) {
                cookies.push(nv.trim().to_string());
            }
        }
        let fin = resp.url().clone();
        if fin.host_str() == Some("accounts.google.com") || fin.path().contains("ServiceLogin") {
            return Err(DRIVE_SIGN_IN.into());
        }
        let status = resp.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Err("Google Drive says this file does not exist or is not shared.".into());
        }
        let ct = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let cd = resp
            .headers()
            .get(CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let is_html = ct.starts_with("text/html")
            && !cd
                .as_deref()
                .is_some_and(|d| d.to_ascii_lowercase().contains("attachment"));
        if !is_html {
            if !status.is_success() {
                return Err(format!("Google Drive answered HTTP {status}."));
            }
            let mut headers = ctx.clone();
            if !cookies.is_empty() && headers.cookie.is_none() {
                headers.cookie = Some(cookies.join("; "));
            }
            return Ok(Some(SiteResolved {
                url: fin.to_string(),
                name: cd
                    .as_deref()
                    .and_then(crate::meta::parse_content_disposition),
                headers,
            }));
        }
        let body = read_capped(resp).await?;
        if let Some(next) = drive_confirm_url(&body, &fin, test.as_ref()) {
            cur = next;
            continue;
        }
        let lower = body.to_ascii_lowercase();
        if lower.contains("servicelogin")
            || (lower.contains("sign in") && lower.contains("to continue"))
        {
            return Err(DRIVE_SIGN_IN.into());
        }
        if lower.contains("too many users have viewed or downloaded")
            || lower.contains("download quota")
        {
            return Err("Google Drive refuses this download for now: too many people downloaded the file (quota exceeded). Try again later.".into());
        }
        return Err(
            "Google Drive did not give a file for this link (its page may have changed).".into(),
        );
    }
    Err("Google Drive kept asking for confirmation; giving up.".into())
}

/// From the "can't scan for viruses" interstitial: the confirm link built from the download
/// form's hidden inputs (id, export, confirm, uuid, ...).
pub fn drive_confirm_url(html: &str, page: &Url, test: Option<&Url>) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(rel) = lower[from..].find("<form") {
        let start = from + rel;
        let (attrs, tag_end) = parse_tag(html, start)?;
        let end = lower[tag_end..]
            .find("</form")
            .map(|e| tag_end + e)
            .unwrap_or(html.len());
        from = end.max(tag_end);
        let action = attrs.get("action").cloned().unwrap_or_default();
        let wanted =
            attrs.get("id").is_some_and(|i| i == "download-form") || action.contains("download");
        if !wanted {
            continue;
        }
        let action_url = page.join(&action).ok()?;
        if !drive_form_allowed(&action_url, test) {
            return None;
        }
        let mut u = action_url;
        let mut inputs: Vec<(String, String)> = Vec::new();
        for (a, _) in find_tags(&html[tag_end..end], "input") {
            if let (Some(n), Some(v)) = (a.get("name"), a.get("value")) {
                inputs.push((n.clone(), v.clone()));
            }
        }
        if !inputs.iter().any(|(n, _)| n == "id") {
            continue;
        }
        u.set_query(None);
        u.query_pairs_mut().extend_pairs(inputs);
        return Some(u.to_string());
    }
    None
}

// ---------------------------------------------------------------------------------------------
// OneDrive

/// `https://api.onedrive.com/v1.0/shares/u!<base64url(link)>/root/content` for a share link.
pub fn onedrive_share_api(link: &str, api_base: &str) -> String {
    let enc = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(link.as_bytes());
    format!("{api_base}/v1.0/shares/u!{enc}/root/content")
}

async fn onedrive(url: &Url) -> Result<Option<SiteResolved>, String> {
    let test = is_test_origin(url);
    // An already-direct download link needs nothing.
    if url.host_str() == Some("onedrive.live.com") && url.path().starts_with("/download") {
        return Ok(None);
    }
    let mut link = url.to_string();
    if url.host_str() == Some("1drv.ms") || test && url.path().starts_with("/short") {
        // Follow the short link by hand so only http(s) hops on onedrive/live domains are used.
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(REQUEST_TIMEOUT)
            .user_agent(BROWSER_UA)
            .build()
            .map_err(|e| e.to_string())?;
        let mut cur = link.clone();
        for _ in 0..5 {
            let r = client
                .get(&cur)
                .send()
                .await
                .map_err(|e| format!("Could not reach OneDrive: {e}"))?;
            if !r.status().is_redirection() {
                break;
            }
            let Some(loc) = r
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
            else {
                break;
            };
            let next = Url::parse(&cur)
                .and_then(|b| b.join(loc))
                .map_err(|_| "OneDrive sent an unreadable redirect.".to_string())?;
            validate_url(next.as_str())?;
            cur = next.to_string();
            let h = next.host_str().unwrap_or("");
            if h == "onedrive.live.com" || test {
                break;
            }
        }
        link = cur;
    }
    let api = if test {
        origin(url)
    } else {
        "https://api.onedrive.com".to_string()
    };
    Ok(Some(SiteResolved {
        url: onedrive_share_api(&link, &api),
        name: None,
        headers: RequestContext::default(),
    }))
}

// ---------------------------------------------------------------------------------------------
// MediaFire

async fn mediafire(url: &Url, ctx: &RequestContext) -> Result<Option<SiteResolved>, String> {
    let test = is_test_origin(url).then(|| url.clone());
    let client = http_client(ctx)?;
    let resp = client
        .get(url.as_str())
        .send()
        .await
        .map_err(|e| format!("Could not reach MediaFire: {e}"))?;
    let ct = resp
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !ct.starts_with("text/html") {
        // The link already is the file.
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(format!("MediaFire answered HTTP {}.", resp.status()));
    }
    let page = resp.url().clone();
    let body = read_capped(resp).await?;
    let link = mediafire_direct_link(&body, &page, test.as_ref())?;
    let name = Url::parse(&link)
        .ok()
        .and_then(|u| {
            u.path_segments()
                .and_then(|mut s| s.next_back().map(str::to_string))
        })
        .map(|n| crate::meta::percent_decode(&n))
        .filter(|n| !n.is_empty());
    Ok(Some(SiteResolved {
        url: link,
        name,
        headers: RequestContext::default(),
    }))
}

/// The download button's target on a MediaFire file page.
pub fn mediafire_direct_link(html: &str, page: &Url, test: Option<&Url>) -> Result<String, String> {
    let lower = html.to_ascii_lowercase();
    if lower.contains("file belongs to a user who has been suspended")
        || lower.contains("the key you provided for file download was invalid")
        || lower.contains("file removed for violation")
    {
        return Err("MediaFire says this file is no longer available.".into());
    }
    for (a, _) in find_tags(html, "a") {
        let is_button = a.get("id").is_some_and(|i| i == "downloadButton")
            || a.get("aria-label")
                .is_some_and(|l| l.eq_ignore_ascii_case("download file"));
        if !is_button {
            continue;
        }
        let candidate = a
            .get("data-scrambled-url")
            .and_then(|s| {
                base64::engine::general_purpose::STANDARD
                    .decode(s.trim())
                    .ok()
                    .and_then(|b| String::from_utf8(b).ok())
            })
            .or_else(|| a.get("href").cloned());
        let Some(c) = candidate else { continue };
        let Ok(u) = page.join(c.trim()) else { continue };
        validate_url(u.as_str())?;
        let host = u.host_str().unwrap_or("").to_ascii_lowercase();
        let ok = match test {
            Some(t) => authority(&u) == authority(t),
            None => host == "mediafire.com" || host.ends_with(".mediafire.com"),
        };
        if !ok {
            continue;
        }
        return Ok(u.to_string());
    }
    Err("Could not find MediaFire's download button on the page (the page may have changed, or the file needs a password).".into())
}

// ---------------------------------------------------------------------------------------------
// Small HTML helpers (no parser dependency; good enough for a few known tags)

async fn read_capped(mut resp: reqwest::Response) -> Result<String, String> {
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Could not read the page: {e}"))?
    {
        buf.extend_from_slice(&chunk);
        if buf.len() > MAX_PAGE_BYTES {
            return Err("The page was unexpectedly large.".into());
        }
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn decode_entities(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#x3D;", "=")
        .replace("&amp;", "&")
}

/// Parse the tag starting at `start` (`<name ...>`): its attributes and the index after `>`.
fn parse_tag(html: &str, start: usize) -> Option<(HashMap<String, String>, usize)> {
    let b = html.as_bytes();
    let mut i = start + 1;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' && b[i] != b'/' {
        i += 1;
    }
    let mut attrs = HashMap::new();
    loop {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        if i >= b.len() {
            return None;
        }
        if b[i] == b'>' {
            return Some((attrs, i + 1));
        }
        let ns = i;
        while i < b.len()
            && !b[i].is_ascii_whitespace()
            && b[i] != b'='
            && b[i] != b'>'
            && b[i] != b'/'
        {
            i += 1;
        }
        let name = html[ns..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i];
                i += 1;
                let vs = i;
                while i < b.len() && b[i] != q {
                    i += 1;
                }
                value = decode_entities(&html[vs..i.min(b.len())]);
                i += 1;
            } else {
                let vs = i;
                while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                    i += 1;
                }
                value = decode_entities(&html[vs..i]);
            }
        }
        if !name.is_empty() {
            attrs.entry(name).or_insert(value);
        }
    }
}

/// Every `<name ...>` tag in `html` with its attributes.
fn find_tags(html: &str, name: &str) -> Vec<(HashMap<String, String>, usize)> {
    let lower = html.to_ascii_lowercase();
    let needle = format!("<{name}");
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(rel) = lower[from..].find(&needle) {
        let start = from + rel;
        let after = lower.as_bytes().get(start + needle.len()).copied();
        from = start + needle.len();
        if !matches!(after, Some(c) if c.is_ascii_whitespace() || c == b'>' || c == b'/') {
            continue;
        }
        if let Some((attrs, end)) = parse_tag(html, start) {
            out.push((attrs, end));
            from = end;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn detects_sites() {
        assert_eq!(
            detect(&u("https://drive.google.com/file/d/abc/view")),
            Some(Site::Drive)
        );
        assert_eq!(
            detect(&u("https://www.dropbox.com/s/x/a.zip?dl=0")),
            Some(Site::Dropbox)
        );
        assert_eq!(detect(&u("https://1drv.ms/u/s!abc")), Some(Site::OneDrive));
        assert_eq!(
            detect(&u("https://www.mediafire.com/file/x/a.zip/file")),
            Some(Site::MediaFire)
        );
        assert_eq!(detect(&u("https://download1.mediafire.com/x/a.zip")), None);
        assert_eq!(detect(&u("https://example.com/a")), None);
    }

    #[test]
    fn drive_ids() {
        for (link, id) in [
            (
                "https://drive.google.com/file/d/1AbC-_9/view?usp=sharing",
                "1AbC-_9",
            ),
            (
                "https://drive.google.com/u/0/file/d/1AbC-_9/edit",
                "1AbC-_9",
            ),
            ("https://drive.google.com/open?id=1AbC-_9", "1AbC-_9"),
            (
                "https://drive.google.com/uc?export=download&id=1AbC-_9",
                "1AbC-_9",
            ),
        ] {
            assert_eq!(drive_file_id(&u(link)).unwrap(), id, "{link}");
        }
        assert!(drive_file_id(&u("https://drive.google.com/drive/folders/xyz")).is_err());
        assert!(drive_file_id(&u("https://docs.google.com/document/d/xyz/edit")).is_err());
        assert!(drive_file_id(&u("https://drive.google.com/open?id=a%2Fb")).is_err());
    }

    #[test]
    fn dropbox_rewrites() {
        let d = |s: &str| dropbox_direct(&u(s)).unwrap();
        assert_eq!(
            d("https://www.dropbox.com/s/abc/a.zip?dl=0"),
            "https://www.dropbox.com/s/abc/a.zip?dl=1"
        );
        assert_eq!(
            d("https://www.dropbox.com/s/abc/a.zip"),
            "https://www.dropbox.com/s/abc/a.zip?dl=1"
        );
        assert_eq!(
            d("https://www.dropbox.com/scl/fi/abc/a.zip?rlkey=k1&dl=0&e=1"),
            "https://www.dropbox.com/scl/fi/abc/a.zip?rlkey=k1&e=1&dl=1"
        );
        assert_eq!(
            d("https://www.dropbox.com/s/abc/a.zip?raw=1&dl=0#frag"),
            "https://www.dropbox.com/s/abc/a.zip?dl=1"
        );
        assert_eq!(
            d("https://dl.dropboxusercontent.com/s/abc/a.zip"),
            "https://dl.dropboxusercontent.com/s/abc/a.zip"
        );
    }

    #[test]
    fn onedrive_api_url_is_unpadded_base64url() {
        let link = "https://1drv.ms/u/s!AbCd?e=1";
        let api = onedrive_share_api(link, "https://api.onedrive.com");
        let enc = api
            .strip_prefix("https://api.onedrive.com/v1.0/shares/u!")
            .and_then(|s| s.strip_suffix("/root/content"))
            .unwrap();
        assert!(!enc.contains(['=', '+', '/']));
        let back = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(enc)
            .unwrap();
        assert_eq!(String::from_utf8(back).unwrap(), link);
    }

    #[test]
    fn html_attribute_parsing() {
        let h = r#"<p><a  class="x" HREF='https://a/b?c=1&amp;d=2' id=downloadButton data-x>go</a><input name=n value="v&quot;">"#;
        let tags = find_tags(h, "a");
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].0["href"], "https://a/b?c=1&d=2");
        assert_eq!(tags[0].0["id"], "downloadButton");
        assert_eq!(find_tags(h, "input")[0].0["value"], "v\"");
        assert!(find_tags("<abbr x=1>", "a").is_empty());
        assert!(find_tags("<a href=", "a").is_empty());
    }
}
