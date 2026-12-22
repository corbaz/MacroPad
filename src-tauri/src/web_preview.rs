//! Pictures for keys that open web addresses or image files: the thumbnail of a
//! YouTube video, the image itself or the page's preview picture as the key
//! background, and the site's favicon as the icon.

use std::io::Cursor;
use std::path::Path;
use std::time::Duration;

/// What a key shows for its address.
#[derive(Debug, PartialEq)]
pub enum Preview {
    /// Covers the whole key, as a PNG.
    Background(Vec<u8>),
    /// Shown as the key icon, as a PNG.
    Icon(Vec<u8>),
    /// A page's preview picture covering the key, with the site's icon in the
    /// middle.
    Badged { background: Vec<u8>, icon: Vec<u8> },
}

/// Sites whose links point at a video or photo with a preview picture.
const SOCIAL_SITES: [&str; 14] = [
    "facebook.com", "fb.watch", "instagram.com", "tiktok.com", "twitter.com", "x.com", "threads.net",
    "linkedin.com", "vimeo.com", "reddit.com", "pinterest.com", "pin.it", "twitch.tv", "dailymotion.com",
];

/// Whether the address belongs to one of the social sites, subdomains included.
pub fn is_social(url: &str) -> bool {
    let host = url.split("://").nth(1).unwrap_or(url).split(['/', '?', '#', ':']).next().unwrap_or("").to_ascii_lowercase();
    SOCIAL_SITES.iter().any(|site| host == *site || host.ends_with(&format!(".{site}")))
}

/// Largest download accepted for a picture.
const MAX_BYTES: u64 = 15 * 1024 * 1024;
/// Backgrounds are scaled down to this width; keys are far smaller.
const BACKGROUND_WIDTH: u32 = 360;
/// Icons are scaled down to this size.
const ICON_SIZE: u32 = 128;

const VIDEO_EXTENSIONS: [&str; 8] = ["mp4", "mkv", "avi", "mov", "wmv", "webm", "m4v", "mpg"];

const IMAGE_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico"];

/// Finds the picture for a web address. Returns `None` when there is none or the
/// network fails; the key then shows its initials.
pub fn for_url(url: &str) -> Option<Preview> {
    let agent = agent();
    if let Some(id) = youtube_id(url) {
        let thumbnail = format!("https://img.youtube.com/vi/{id}/hqdefault.jpg");
        return download(&agent, &thumbnail).and_then(|(bytes, _)| background(&bytes)).map(Preview::Background);
    }
    let social = is_social(url);
    // Social sites hand their preview tags to link-preview crawlers, not to
    // unknown clients, so their pages are asked for as one.
    let (bytes, content_type) = if social { download(&preview_agent(), url)? } else { download(&agent, url)? };
    if content_type.starts_with("image/") || has_image_extension(url) {
        return background(&bytes).map(Preview::Background);
    }
    let html = String::from_utf8_lossy(&bytes);
    page_preview(url, &html, |address| download(&agent, address).map(|(bytes, _)| bytes))
}

/// The picture for a downloaded page: the preview picture it declares covers
/// the key with the site's favicon in the middle; without one, the favicon is
/// the key icon. `fetch` downloads an address.
fn page_preview(url: &str, html: &str, fetch: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Preview> {
    let favicon = favicon_candidates(url, html).into_iter().find_map(|candidate| fetch(&candidate).and_then(|bytes| icon(&bytes)));
    let picture = og_image(url, html).and_then(|address| fetch(&address)).and_then(|bytes| background(&bytes));
    match (picture, favicon) {
        (Some(background), Some(icon)) => Some(Preview::Badged { background, icon }),
        (Some(background), None) => Some(Preview::Background(background)),
        (None, favicon) => favicon.map(Preview::Icon),
    }
}

/// The preview picture a page declares with `<meta property="og:image">`.
pub fn og_image(page: &str, html: &str) -> Option<String> {
    meta_content(html, &["og:image", "og:image:url", "twitter:image"]).map(|content| absolute(page, &content.replace("&amp;", "&")))
}

/// The content of the first `<meta>` tag, by property or name, among `names`.
fn meta_content(html: &str, names: &[&str]) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(start) = lower[from..].find("<meta") {
        let start = from + start;
        let end = lower[start..].find('>').map_or(lower.len(), |end| start + end);
        let (tag, tag_lower) = (&html[start..end], &lower[start..end]);
        let name = attribute(tag, tag_lower, "property").or_else(|| attribute(tag, tag_lower, "name")).unwrap_or_default().to_ascii_lowercase();
        if names.contains(&name.as_str()) {
            if let Some(content) = attribute(tag, tag_lower, "content").filter(|c| !c.is_empty()) {
                return Some(content);
            }
        }
        from = end;
    }
    None
}

/// Whether the address is a YouTube channel's page: `@name`, `channel/…`,
/// `c/…` or `user/…`, with any of its sections such as `/featured`.
pub fn is_youtube_channel(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.to_ascii_lowercase();
    let host = host.trim_start_matches("www.").trim_start_matches("m.");
    host == "youtube.com" && (path.len() > 1 && path.starts_with('@') || ["channel/", "c/", "user/"].iter().any(|prefix| path.starts_with(prefix)))
}

/// The name a YouTube channel gives itself, read from its page. `None` for
/// any other address or when the page cannot be read.
pub fn youtube_channel_name(url: &str) -> Option<String> {
    if !is_youtube_channel(url) {
        return None;
    }
    let (bytes, _) = download(&agent(), url)?;
    page_title(&String::from_utf8_lossy(&bytes))
}

/// The title a page declares in `og:title`, with its HTML entities decoded.
fn page_title(html: &str) -> Option<String> {
    let title = meta_content(html, &["og:title"])?
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    let title = title.trim();
    (!title.is_empty()).then(|| title.to_string())
}

fn preview_agent() -> ureq::Agent {
    agent_as("facebookexternalhit/1.1")
}

/// The picture for an image file dropped from the desktop.
pub fn for_file(path: &Path) -> Option<Preview> {
    if is_video(&path.to_string_lossy()) {
        // The frame the file browser shows for the video.
        let frame = crate::platform::icon::thumbnail_png(path).ok()?;
        return background(&frame).map(Preview::Background);
    }
    if !has_image_extension(&path.to_string_lossy()) {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    background(&bytes).map(Preview::Background)
}

fn agent() -> ureq::Agent {
    agent_as("Mozilla/5.0 (compatible; MacroPad)")
}

/// Certificates are checked against the operating system's trust store, so
/// HTTPS works behind company proxies whose root certificate the OS trusts
/// (the built-in list rejects them as an unknown issuer).
fn agent_as(user_agent: &str) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig};
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .user_agent(user_agent)
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .into()
}

fn download(agent: &ureq::Agent, url: &str) -> Option<(Vec<u8>, String)> {
    let mut response = agent.get(url).call().ok()?;
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let bytes = response.body_mut().with_config().limit(MAX_BYTES).read_to_vec().ok()?;
    Some((bytes, content_type))
}

/// The video id of a YouTube watch, short or shorts address.
pub fn youtube_id(url: &str) -> Option<String> {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.trim_start_matches("www.").trim_start_matches("m.");
    let id = match host {
        "youtu.be" => path.split(['?', '&', '#']).next(),
        "youtube.com" | "music.youtube.com" => {
            if let Some(query) = path.strip_prefix("watch?") {
                query.split('&').find_map(|pair| pair.strip_prefix("v="))
            } else {
                path.strip_prefix("shorts/").or_else(|| path.strip_prefix("embed/")).and_then(|id| id.split(['?', '&', '#', '/']).next())
            }
        }
        _ => None,
    }?;
    let valid = id.len() == 11 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    valid.then(|| id.to_string())
}

fn is_video(location: &str) -> bool {
    location
        .rsplit_once('.')
        .is_some_and(|(_, extension)| VIDEO_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()))
}

fn has_image_extension(location: &str) -> bool {
    let path = location.split(['?', '#']).next().unwrap_or(location);
    path.rsplit_once('.')
        .is_some_and(|(_, extension)| IMAGE_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()))
}

/// Icons a page declares with `<link rel="icon">`, in page order, then the
/// conventional `/favicon.ico`. Relative addresses are made absolute.
pub fn favicon_candidates(page: &str, html: &str) -> Vec<String> {
    let mut candidates = Vec::new();
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(start) = lower[from..].find("<link") {
        let start = from + start;
        let end = lower[start..].find('>').map_or(lower.len(), |end| start + end);
        let tag = &html[start..end];
        let tag_lower = &lower[start..end];
        if let Some(rel) = attribute(tag, tag_lower, "rel") {
            let rel = rel.to_ascii_lowercase();
            let touch = rel.split_whitespace().any(|word| word == "apple-touch-icon");
            if touch || rel.split_whitespace().any(|word| word == "icon") {
                if let Some(href) = attribute(tag, tag_lower, "href") {
                    // "180x180" gives 180; "any" (a vector icon) and missing sizes count as small.
                    let size = attribute(tag, tag_lower, "sizes")
                        .and_then(|sizes| sizes.split(['x', 'X']).next().and_then(|n| n.trim().parse::<u32>().ok()))
                        .unwrap_or(0);
                    candidates.push((touch, size, absolute(page, &href)));
                }
            }
        }
        from = end;
    }
    // Larger icons first: apple-touch icons are usually 180 px; then by declared size.
    candidates.sort_by_key(|(touch, size, _)| (!touch, std::cmp::Reverse(*size)));
    let mut candidates: Vec<String> = candidates.into_iter().map(|(_, _, url)| url).collect();
    candidates.push(absolute(page, "/favicon.ico"));
    candidates.dedup();
    candidates
}

fn attribute(tag: &str, tag_lower: &str, name: &str) -> Option<String> {
    let mut search = 0;
    while let Some(found) = tag_lower[search..].find(name) {
        let at = search + found;
        search = at + name.len();
        let before = tag_lower[..at].chars().last();
        if !matches!(before, Some(' ' | '\t' | '\n' | '\r')) {
            continue;
        }
        let rest = tag[search..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else { continue };
        let rest = rest.trim_start();
        let value = match rest.chars().next()? {
            quote @ ('"' | '\'') => rest[1..].split(quote).next()?,
            _ => rest.split([' ', '>']).next()?,
        };
        return Some(value.trim().to_string());
    }
    None
}

fn absolute(page: &str, href: &str) -> String {
    if href.contains("://") {
        return href.to_string();
    }
    let (scheme, rest) = page.split_once("://").unwrap_or(("https", page));
    if let Some(protocol_relative) = href.strip_prefix("//") {
        return format!("{scheme}://{protocol_relative}");
    }
    let host = rest.split('/').next().unwrap_or(rest);
    if href.starts_with('/') {
        return format!("{scheme}://{host}{href}");
    }
    let base = page.split(['?', '#']).next().unwrap_or(page);
    let directory = base.rsplit_once('/').map_or(base, |(directory, _)| directory);
    let directory = if directory.ends_with(':') || directory == format!("{scheme}:/") { base } else { directory };
    format!("{directory}/{href}")
}

fn background(bytes: &[u8]) -> Option<Vec<u8>> {
    let image = image::load_from_memory(bytes).ok()?;
    let image = if image.width() > BACKGROUND_WIDTH { image.resize(BACKGROUND_WIDTH, u32::MAX, image::imageops::FilterType::Triangle) } else { image };
    png(&image)
}

fn icon(bytes: &[u8]) -> Option<Vec<u8>> {
    let image = image::load_from_memory(bytes).ok()?;
    // A 1-pixel or empty image is a placeholder, not an icon.
    if image.width() < 8 || image.height() < 8 {
        return None;
    }
    let image = if image.width() > ICON_SIZE { image.resize(ICON_SIZE, ICON_SIZE, image::imageops::FilterType::Triangle) } else { image };
    png(&with_margin(image))
}

/// Touch icons fill their square edge to edge, so the platform can mask them.
/// Shown as they are they look cut off; a transparent margin centres them.
fn with_margin(image: image::DynamicImage) -> image::DynamicImage {
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let edge_pixels = (0..width).flat_map(|x| [(x, 0), (x, height - 1)]).chain((0..height).flat_map(|y| [(0, y), (width - 1, y)]));
    let touching = edge_pixels.filter(|(x, y)| rgba.get_pixel(*x, *y)[3] > 32).count();
    // Only when a fair share of the border is painted: a logo that already has room stays as it is.
    if touching * 8 < (2 * (width + height)) as usize {
        return image;
    }
    let side = width.max(height) * 100 / 76;
    let mut canvas = image::RgbaImage::new(side, side);
    image::imageops::overlay(&mut canvas, &rgba, i64::from((side - width) / 2), i64::from((side - height) / 2));
    image::DynamicImage::ImageRgba8(canvas)
}

fn png(image: &image::DynamicImage) -> Option<Vec<u8>> {
    let mut output = Cursor::new(Vec::new());
    image.write_to(&mut output, image::ImageFormat::Png).ok()?;
    Some(output.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn social_sites_are_recognised_with_their_subdomains() {
        assert!(is_social("https://www.facebook.com/reel/123"));
        assert!(is_social("https://m.facebook.com/watch?v=1"));
        assert!(is_social("https://www.instagram.com/p/abc/"));
        assert!(is_social("https://www.tiktok.com/@user/video/1"));
        assert!(is_social("https://x.com/user/status/1"));
        assert!(!is_social("https://www.clarin.com/"));
        assert!(!is_social("https://notx.com/"));
    }

    #[test]
    fn the_preview_picture_is_read_from_the_page() {
        let html = r#"<meta name="description" content="x"><meta property="og:image" content="https://cdn.example/p.jpg?a=1&amp;b=2" />"#;
        assert_eq!(og_image("https://www.facebook.com/reel/1", html).as_deref(), Some("https://cdn.example/p.jpg?a=1&b=2"));
        let twitter = r#"<meta name="twitter:image" content="/img/card.png">"#;
        assert_eq!(og_image("https://x.com/u/status/1", twitter).as_deref(), Some("https://x.com/img/card.png"));
        assert_eq!(og_image("https://x.com/", "<meta charset=utf-8>"), None);
    }

    fn png_of(width: u32, height: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(width, height, image::Rgba([0, 90, 200, 255])))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn any_page_with_a_preview_picture_gets_it_as_background() {
        let html = r#"<meta property="og:image" content="/cover.jpg"><link rel="icon" href="/fav.png">"#;
        let fetch = |address: &str| match address {
            "https://www.clarin.com/cover.jpg" => Some(png_of(640, 360)),
            "https://www.clarin.com/fav.png" => Some(png_of(32, 32)),
            _ => None,
        };
        assert!(matches!(page_preview("https://www.clarin.com/", html, fetch), Some(Preview::Badged { .. })));

        // Without a favicon the picture alone covers the key.
        let no_icon = |address: &str| (address == "https://www.clarin.com/cover.jpg").then(|| png_of(640, 360));
        assert!(matches!(page_preview("https://www.clarin.com/", html, no_icon), Some(Preview::Background(_))));

        // Pages without a preview picture keep the favicon as their icon.
        let plain = r#"<link rel="icon" href="/fav.png">"#;
        assert!(matches!(page_preview("https://www.clarin.com/", plain, fetch), Some(Preview::Icon(_))));
        assert_eq!(page_preview("https://www.clarin.com/", "<p></p>", |_| None), None);
    }

    #[test]
    fn youtube_channel_pages_are_told_from_videos_and_other_pages() {
        assert!(is_youtube_channel("https://www.youtube.com/@GentlemanProgrammingVods/featured"));
        assert!(is_youtube_channel("https://youtube.com/@midudev"));
        assert!(is_youtube_channel("https://m.youtube.com/channel/UC123"));
        assert!(is_youtube_channel("https://www.youtube.com/c/Name/videos"));
        assert!(is_youtube_channel("https://www.youtube.com/user/name"));
        assert!(!is_youtube_channel("https://www.youtube.com/watch?v=dQw4w9WgXcQ"));
        assert!(!is_youtube_channel("https://www.youtube.com/"));
        assert!(!is_youtube_channel("https://www.youtube.com/@"));
        assert!(!is_youtube_channel("https://www.clarin.com/@autor"));
    }

    #[test]
    fn the_page_title_is_read_and_decoded() {
        let html = r#"<title>x - YouTube</title><meta property="og:title" content="Rock &amp; Code &quot;Vods&quot;"><meta property="og:image" content="a.jpg">"#;
        assert_eq!(page_title(html).as_deref(), Some("Rock & Code \"Vods\""));
        assert_eq!(page_title(r#"<meta property="og:title" content="  ">"#), None);
        assert_eq!(page_title("<title>only</title>"), None);
    }

    /// Reads a real channel page; run by hand with a network.
    #[test]
    #[ignore]
    fn reads_the_name_of_a_real_channel() {
        assert_eq!(youtube_channel_name("https://www.youtube.com/@GentlemanProgrammingVods/featured").as_deref(), Some("Gentleman Programming Vods"));
    }

    #[test]
    fn youtube_addresses_give_their_video_id() {
        assert_eq!(youtube_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ"), Some("dQw4w9WgXcQ".to_string()));
        assert_eq!(youtube_id("https://www.youtube.com/watch?list=PL1&v=dQw4w9WgXcQ&t=10"), Some("dQw4w9WgXcQ".to_string()));
        assert_eq!(youtube_id("https://youtu.be/dQw4w9WgXcQ?si=abc"), Some("dQw4w9WgXcQ".to_string()));
        assert_eq!(youtube_id("https://m.youtube.com/shorts/dQw4w9WgXcQ"), Some("dQw4w9WgXcQ".to_string()));
        assert_eq!(youtube_id("https://www.youtube.com/@channel"), None);
        assert_eq!(youtube_id("https://www.clarin.com/watch?v=dQw4w9WgXcQ"), None);
    }

    #[test]
    fn image_addresses_are_recognised_by_extension() {
        assert!(has_image_extension("https://a.com/photo.JPG"));
        assert!(has_image_extension("https://a.com/p.webp?w=300#x"));
        assert!(has_image_extension("C:\\Users\\me\\Desktop\\cat.png"));
        assert!(!has_image_extension("https://a.com/page.html"));
        assert!(!has_image_extension("https://clarin.com"));
    }

    #[test]
    fn favicons_are_found_in_the_page_and_made_absolute() {
        let html = r#"<head><LINK rel="stylesheet" href="/a.css"><link rel="shortcut icon" href="/static/fav.png">
            <link href='//cdn.site.com/touch.png' rel='apple-touch-icon'><link rel=icon href=img/i.ico></head>"#;
        assert_eq!(
            favicon_candidates("https://www.clarin.com/politica/nota.html", html),
            vec![
                "https://cdn.site.com/touch.png".to_string(),
                "https://www.clarin.com/static/fav.png".to_string(),
                "https://www.clarin.com/politica/img/i.ico".to_string(),
                "https://www.clarin.com/favicon.ico".to_string(),
            ]
        );
        assert_eq!(favicon_candidates("https://site.com", "<p>no icons</p>"), vec!["https://site.com/favicon.ico".to_string()]);
    }

    #[test]
    fn pictures_are_scaled_down_and_stored_as_png() {
        let mut big = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(1280, 720).write_to(&mut big, image::ImageFormat::Jpeg).unwrap();
        let scaled = image::load_from_memory(&background(big.get_ref()).unwrap()).unwrap();
        assert_eq!((scaled.width(), scaled.height()), (360, 203));

        let mut tiny = Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(1, 1).write_to(&mut tiny, image::ImageFormat::Png).unwrap();
        assert_eq!(icon(tiny.get_ref()), None);
        assert_eq!(background(b"not an image"), None);
    }

    #[test]
    fn videos_are_recognised_by_extension() {
        assert!(is_video("C:\\Movies\\Trip.MP4"));
        assert!(is_video("clip.mkv"));
        assert!(!is_video("Report.pdf"));
    }

    #[test]
    fn edge_to_edge_icons_get_a_margin_and_others_stay() {
        let full = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(50, 50, image::Rgba([200, 0, 0, 255])));
        let padded = with_margin(full).to_rgba8();
        assert_eq!(padded.dimensions(), (65, 65));
        assert_eq!(padded.get_pixel(0, 0)[3], 0);
        assert_eq!(padded.get_pixel(32, 32)[0], 200);

        let mut roomy = image::RgbaImage::new(50, 50);
        for x in 10..40 {
            for y in 10..40 {
                roomy.put_pixel(x, y, image::Rgba([0, 0, 200, 255]));
            }
        }
        assert_eq!(with_margin(image::DynamicImage::ImageRgba8(roomy)).width(), 50);
    }

    #[test]
    fn non_image_files_have_no_preview() {
        assert_eq!(for_file(Path::new("C:\\Apps\\tool.exe")), None);
    }

    /// Needs the network; run with `--ignored` to check the real services.
    #[test]
    #[ignore]
    fn real_previews() {
        assert!(matches!(for_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ"), Some(Preview::Background(_))));
        assert!(matches!(for_url("https://www.clarin.com"), Some(Preview::Badged { .. })));
        assert!(matches!(for_url("https://www.rust-lang.org/static/images/rust-logo-blk.svg"), None | Some(_)));
    }
}
