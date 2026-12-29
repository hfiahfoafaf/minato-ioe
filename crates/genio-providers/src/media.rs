use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::time::Duration;

use genio_domain::{InlineMediaAttachment, MediaKind, Question};
use reqwest::{Client, redirect};
use tokio::sync::{Mutex, Semaphore};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use url::{Host, Url};

pub const MAX_SINGLE_MEDIA_BYTES: usize = 3_500_000;
pub const MAX_BATCH_MEDIA_BYTES: usize = 12_000_000;
pub const MAX_BATCH_MEDIA_ITEMS: usize = 24;
const MAX_CONCURRENT_MEDIA_FETCHES: usize = 6;

#[derive(Debug, Clone)]
struct CachedMedia {
    mime_type: String,
    base64_data: String,
    raw_bytes_len: usize,
}

/// Per-job in-memory cache so shared audio/images across IOE batches are fetched only once.
#[derive(Clone, Default)]
pub struct MediaFetchCache {
    entries: Arc<Mutex<HashMap<String, Option<CachedMedia>>>>,
}

impl MediaFetchCache {
    pub fn new() -> Self {
        Self::default()
    }
}

/// Pure-Rust RFC 4648 standard Base64 encoder (keeps `Cargo.lock` dependency graph unchanged).
pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    if input.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn is_forbidden_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
        // Shared CGNAT 100.64.0.0/10
        || (o[0] == 100 && (64..=127).contains(&o[1]))
        // Benchmarking 198.18.0.0/15
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
}

fn is_forbidden_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_forbidden_ipv4(v4);
    }
    let seg0 = ip.segments()[0];
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        // Unique local fc00::/7
        || (seg0 & 0xfe00) == 0xfc00
        // Link-local fe80::/10
        || (seg0 & 0xffc0) == 0xfe80
}

fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_forbidden_ipv4(v4),
        IpAddr::V6(v6) => is_forbidden_ipv6(v6),
    }
}

/// Validates that a media URL is a public HTTP/HTTPS target and blocks loopback/private SSRF targets.
pub fn is_safe_public_media_url(url: &Url) -> bool {
    if !matches!(url.scheme(), "https" | "http") {
        return false;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match url.host() {
        Some(Host::Ipv4(v4)) => !is_forbidden_ipv4(v4),
        Some(Host::Ipv6(v6)) => !is_forbidden_ipv6(v6),
        Some(Host::Domain(domain)) => {
            let d = domain.trim().trim_end_matches('.').to_ascii_lowercase();
            if d.is_empty()
                || d == "localhost"
                || d.ends_with(".localhost")
                || d.ends_with(".local")
                || d.ends_with(".internal")
                || !d.contains('.')
            {
                return false;
            }
            if let Ok(parsed_ip) = d.parse::<IpAddr>() {
                return !is_forbidden_ip(parsed_ip);
            }
            true
        }
        None => false,
    }
}

fn normalize_declared_mime(raw: &str) -> Option<&'static str> {
    let base = raw.split(';').next()?.trim().to_ascii_lowercase();
    match base.as_str() {
        "audio/mpeg" | "audio/mp3" => Some("audio/mpeg"),
        "audio/wav" | "audio/x-wav" | "audio/wave" => Some("audio/wav"),
        "audio/ogg" | "application/ogg" => Some("audio/ogg"),
        "audio/mp4" | "audio/m4a" | "audio/x-m4a" => Some("audio/mp4"),
        "audio/aac" => Some("audio/aac"),
        "audio/flac" => Some("audio/flac"),
        "audio/webm" => Some("audio/webm"),
        "image/jpeg" | "image/jpg" => Some("image/jpeg"),
        "image/png" => Some("image/png"),
        "image/webp" => Some("image/webp"),
        "image/gif" => Some("image/gif"),
        _ => None,
    }
}

fn sniff_magic_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some("image/jpeg");
    }
    if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return Some("audio/wav");
    }
    if bytes.len() >= 4 && &bytes[0..4] == b"OggS" {
        return Some("audio/ogg");
    }
    if bytes.len() >= 4 && &bytes[0..4] == b"fLaC" {
        return Some("audio/flac");
    }
    if bytes.len() >= 3 && &bytes[0..3] == b"ID3" {
        return Some("audio/mpeg");
    }
    if bytes.len() >= 2 && bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0 {
        return Some("audio/mpeg");
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        return Some("audio/mp4");
    }
    None
}

fn extension_mime(url: &Url) -> Option<&'static str> {
    let path = url.path().to_ascii_lowercase();
    if path.ends_with(".mp3") {
        Some("audio/mpeg")
    } else if path.ends_with(".wav") {
        Some("audio/wav")
    } else if path.ends_with(".ogg") {
        Some("audio/ogg")
    } else if path.ends_with(".m4a") {
        Some("audio/mp4")
    } else if path.ends_with(".aac") {
        Some("audio/aac")
    } else if path.ends_with(".flac") {
        Some("audio/flac")
    } else if path.ends_with(".png") {
        Some("image/png")
    } else if path.ends_with(".jpg") || path.ends_with(".jpeg") {
        Some("image/jpeg")
    } else if path.ends_with(".webp") {
        Some("image/webp")
    } else if path.ends_with(".gif") {
        Some("image/gif")
    } else {
        None
    }
}

pub fn detect_allowed_media_mime(
    header_content_type: Option<&str>,
    url: &Url,
    bytes: &[u8],
    expected_kind: MediaKind,
) -> Option<&'static str> {
    if let Some(ct) = header_content_type
        && let Some(norm) = normalize_declared_mime(ct)
    {
        return Some(norm);
    }
    if let Some(magic) = sniff_magic_mime(bytes) {
        return Some(magic);
    }
    if let Some(ext) = extension_mime(url) {
        return Some(ext);
    }
    match expected_kind {
        MediaKind::Audio => Some("audio/mpeg"),
        MediaKind::Image => Some("image/jpeg"),
        _ => None,
    }
}

fn build_safe_media_client() -> Option<Client> {
    let redirect_policy = redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 3 {
            return attempt.stop();
        }
        if !is_safe_public_media_url(attempt.url()) {
            return attempt.error("Blocked redirect to unsafe or private media host");
        }
        attempt.follow()
    });

    Client::builder()
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(10))
        .redirect(redirect_policy)
        .build()
        .ok()
}

struct MediaSlot {
    url: String,
    kind: MediaKind,
    label: String,
}

async fn download_one_media(
    client: &Client,
    url_str: &str,
    expected_kind: MediaKind,
    cancel: &CancellationToken,
) -> Option<CachedMedia> {
    let parsed = Url::parse(url_str).ok()?;
    if !is_safe_public_media_url(&parsed) {
        return None;
    }
    let mut resp = tokio::select! {
        _ = cancel.cancelled() => return None,
        r = client.get(parsed.clone()).send() => r.ok()?,
    };
    if !resp.status().is_success() {
        return None;
    }
    if let Some(cl) = resp.content_length()
        && cl > MAX_SINGLE_MEDIA_BYTES as u64
    {
        return None;
    }
    let ct_header = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(ToString::to_string);

    let mut bytes = Vec::new();
    loop {
        let chunk_opt = tokio::select! {
            _ = cancel.cancelled() => return None,
            c = resp.chunk() => c.ok()?,
        };
        let Some(chunk) = chunk_opt else {
            break;
        };
        if bytes.len() + chunk.len() > MAX_SINGLE_MEDIA_BYTES {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.is_empty() {
        return None;
    }
    let mime = detect_allowed_media_mime(ct_header.as_deref(), &parsed, &bytes, expected_kind)?;
    let raw_bytes_len = bytes.len();
    let base64_data = encode_base64(&bytes);
    Some(CachedMedia {
        mime_type: mime.to_string(),
        base64_data,
        raw_bytes_len,
    })
}

/// Concurrently fetches and caches safe public audio/image media assets for a batch of IOE
/// questions so Gemini can natively listen to audio tracks and inspect question/choice images.
/// Never sends provider credentials or cookies; silently skips failed/blocked media URLs.
pub async fn fetch_batch_media_attachments(
    questions: &[Question],
    cache: &MediaFetchCache,
    cancel: &CancellationToken,
) -> Vec<InlineMediaAttachment> {
    let mut slots: Vec<MediaSlot> = Vec::new();
    for q in questions {
        for m in &q.media {
            if !m.safe_scheme || !matches!(m.kind, MediaKind::Audio | MediaKind::Image) {
                continue;
            }
            let kind_word = match m.kind {
                MediaKind::Audio => "audio",
                MediaKind::Image => "image",
                _ => continue,
            };
            slots.push(MediaSlot {
                url: m.url.clone(),
                kind: m.kind,
                label: format!("Attached {kind_word} for question_id={}:", q.id),
            });
        }
        for c in &q.choices {
            if let Some(m) = c.safe_media_ref()
                && matches!(m.kind, MediaKind::Audio | MediaKind::Image)
            {
                let kind_word = match m.kind {
                    MediaKind::Audio => "audio",
                    MediaKind::Image => "image",
                    _ => continue,
                };
                slots.push(MediaSlot {
                    url: m.url.clone(),
                    kind: m.kind,
                    label: format!(
                        "Attached {kind_word} for question_id={} choice {}:",
                        q.id, c.label
                    ),
                });
            }
        }
    }

    if slots.is_empty() || cancel.is_cancelled() {
        return Vec::new();
    }

    // Group identical URLs across questions in this batch (e.g. shared listening audio track)
    // so Gemini receives one shared attachment referencing all applicable question_ids.
    let mut grouped_order: Vec<String> = Vec::new();
    let mut grouped_labels: HashMap<String, Vec<String>> = HashMap::new();
    let mut url_kinds: HashMap<String, MediaKind> = HashMap::new();
    for slot in slots {
        if !grouped_labels.contains_key(&slot.url) {
            grouped_order.push(slot.url.clone());
            url_kinds.insert(slot.url.clone(), slot.kind);
        }
        let labels = grouped_labels.entry(slot.url).or_default();
        if !labels.contains(&slot.label) {
            labels.push(slot.label);
        }
    }
    grouped_order.truncate(MAX_BATCH_MEDIA_ITEMS);

    let mut to_fetch: Vec<(String, MediaKind)> = Vec::new();
    {
        let guard = cache.entries.lock().await;
        let mut seen = HashSet::new();
        for url in &grouped_order {
            if !guard.contains_key(url) && seen.insert(url.clone()) {
                let kind = url_kinds.get(url).copied().unwrap_or(MediaKind::Other);
                to_fetch.push((url.clone(), kind));
            }
        }
    }

    if !to_fetch.is_empty()
        && let Some(client) = build_safe_media_client()
    {
        let sem = Arc::new(Semaphore::new(MAX_CONCURRENT_MEDIA_FETCHES));
        let mut join_set = JoinSet::new();
        for (url, kind) in to_fetch {
            let sem_c = sem.clone();
            let client_c = client.clone();
            let cancel_c = cancel.clone();
            join_set.spawn(async move {
                let Ok(_permit) = sem_c.acquire_owned().await else {
                    return (url, None);
                };
                let fetched = download_one_media(&client_c, &url, kind, &cancel_c).await;
                (url, fetched)
            });
        }
        let mut fetched_pairs = Vec::new();
        while let Some(joined) = join_set.join_next().await {
            if let Ok(pair) = joined {
                fetched_pairs.push(pair);
            }
        }
        let mut guard = cache.entries.lock().await;
        for (url, media_opt) in fetched_pairs {
            guard.insert(url, media_opt);
        }
    }

    let guard = cache.entries.lock().await;
    let mut attachments = Vec::new();
    let mut total_bytes = 0usize;
    for url in grouped_order {
        if let Some(Some(cached)) = guard.get(&url) {
            if total_bytes + cached.raw_bytes_len > MAX_BATCH_MEDIA_BYTES {
                continue;
            }
            total_bytes += cached.raw_bytes_len;
            let label = grouped_labels
                .get(&url)
                .map(|ls| ls.join(" | "))
                .unwrap_or_else(|| "Attached media:".to_string());
            attachments.push(InlineMediaAttachment {
                label,
                mime_type: cached.mime_type.clone(),
                base64_data: cached.base64_data.clone(),
            });
        }
    }
    attachments
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_rfc4648_base64_vectors_accurately() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foob"), "Zm9vYg==");
        assert_eq!(encode_base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn blocks_loopback_private_and_local_media_urls_against_ssrf() {
        for bad in [
            "http://127.0.0.1/a.mp3",
            "https://localhost/a.png",
            "http://[::1]/a.mp3",
            "http://10.0.0.5/a.jpg",
            "http://172.16.5.4/a.jpg",
            "http://192.168.1.1/a.jpg",
            "http://169.254.169.254/latest/meta-data",
            "http://100.64.0.1/a.mp3",
            "https://user:pass@cdn.ioe.vn/a.mp3",
            "file:///etc/passwd",
            "https://printer.local/img.png",
            "https://metadata.internal/img.png",
        ] {
            let parsed = Url::parse(bad).unwrap();
            assert!(!is_safe_public_media_url(&parsed), "must block {bad}");
        }

        for good in [
            "https://cdn.ioe.vn/audio/q1.mp3",
            "https://media.go.vn/pic/123.jpg",
            "http://res.ioe.vn/sound/test.wav",
        ] {
            let parsed = Url::parse(good).unwrap();
            assert!(is_safe_public_media_url(&parsed), "must allow {good}");
        }
    }

    #[test]
    fn detects_media_mime_from_header_magic_bytes_and_extension() {
        let u_no_ext = Url::parse("https://cdn.ioe.vn/media/track").unwrap();
        assert_eq!(
            detect_allowed_media_mime(
                Some("audio/mp3; charset=binary"),
                &u_no_ext,
                b"abc",
                MediaKind::Audio
            ),
            Some("audio/mpeg")
        );
        assert_eq!(
            detect_allowed_media_mime(
                Some("application/octet-stream"),
                &u_no_ext,
                b"\x89PNG\r\n\x1a\nrest",
                MediaKind::Other
            ),
            Some("image/png")
        );
        assert_eq!(
            detect_allowed_media_mime(None, &u_no_ext, b"ID3\x04\x00", MediaKind::Other),
            Some("audio/mpeg")
        );
        let u_webp = Url::parse("https://cdn.ioe.vn/img/q1.webp").unwrap();
        assert_eq!(
            detect_allowed_media_mime(None, &u_webp, b"unknown", MediaKind::Other),
            Some("image/webp")
        );
    }
}
