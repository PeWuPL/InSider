//! Open Graph extractor: parses the public reel page served to link-preview user agents.
//!
//! NOTE: the live page format is unverified; the fixtures in `tests/fixtures/og_*.html`
//! are reconstructed from memory/docs, not captured from Instagram. Expect to adjust.

// Not called until the fetch chain is wired in (sibling unit); drop then.

use scraper::{Html, Selector};

use crate::ReelInfo;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum OgError {
    #[error("login required")]
    LoginRequired,
    #[error("page has no og:video")]
    NoVideo,
    #[error("page is not a recognizable reel page")]
    Malformed,
}

/// Value of the first `<meta property=name content=...>` with non-empty content.
/// Entities in attributes are already decoded by the HTML parser.
fn meta(doc: &Html, name: &str) -> Option<String> {
    let sel = Selector::parse("meta[property], meta[name]").ok()?;
    doc.select(&sel)
        .filter(|m| {
            ["property", "name"].iter().any(|a| {
                m.value()
                    .attr(a)
                    .is_some_and(|v| v.eq_ignore_ascii_case(name))
            })
        })
        .filter_map(|m| m.value().attr("content"))
        .map(str::trim)
        .find(|c| !c.is_empty())
        .map(str::to_owned)
}

fn is_username(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 30
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
}

/// `1,234 likes, 5 comments - user on March 3, 2024: "caption".`
fn parse_description(desc: &str) -> (Option<String>, Option<String>) {
    let Some((_, rest)) = desc.split_once(" - ") else {
        return (None, None);
    };
    let Some((user, tail)) = rest.split_once(" on ") else {
        return (None, None);
    };
    let author = is_username(user).then(|| user.to_owned());
    let caption = tail.split_once(": ").map(|(_, c)| unquote(c));
    (author, caption.filter(|c| !c.is_empty()))
}

/// Strips the wrapping `"..."` (optionally followed by a period).
fn unquote(s: &str) -> String {
    let s = s.trim();
    let body = s.strip_suffix('.').unwrap_or(s);
    match body.strip_prefix('"').and_then(|b| b.strip_suffix('"')) {
        Some(inner) => inner.trim().to_owned(),
        // Truncated or unquoted caption: drop a lone leading quote.
        None => s.strip_prefix('"').unwrap_or(s).to_owned(),
    }
}

/// Fallbacks from the title: `Name (@user) on Instagram: "caption"` or
/// `Name on Instagram: "caption"` (display name only, so no author).
fn parse_title(title: &str) -> (Option<String>, Option<String>) {
    let author = title.split_once("(@").and_then(|(_, r)| {
        let u = r.split_once(')')?.0;
        is_username(u).then(|| u.to_owned())
    });
    let caption = title
        .split_once(" on Instagram: ")
        .map(|(_, c)| unquote(c))
        .filter(|c| !c.is_empty());
    (author, caption)
}

fn looks_like_login_wall(html: &str, title: Option<&str>) -> bool {
    let t = title.unwrap_or("").to_ascii_lowercase();
    t.starts_with("login \u{2022}")
        || t.starts_with("log in \u{2022}")
        || t == "login"
        || t == "log in"
        || html.contains("id=\"loginForm\"")
}

pub(crate) fn parse_og(html: &str, shortcode: &str) -> Result<ReelInfo, OgError> {
    let doc = Html::parse_document(html);
    let title = meta(&doc, "og:title");
    let is_http =
        |v: &String| url::Url::parse(v).is_ok_and(|u| matches!(u.scheme(), "http" | "https"));
    let video = [meta(&doc, "og:video:secure_url"), meta(&doc, "og:video")]
        .into_iter()
        .flatten()
        .find(is_http);
    let Some(video_url) = video else {
        if looks_like_login_wall(html, title.as_deref()) {
            return Err(OgError::LoginRequired);
        }
        return Err(if title.is_some() || meta(&doc, "og:image").is_some() {
            OgError::NoVideo
        } else {
            OgError::Malformed
        });
    };

    let desc = meta(&doc, "og:description");
    let (d_author, d_caption) = desc.as_deref().map(parse_description).unwrap_or_default();
    let (t_author, t_caption) = title.as_deref().map(parse_title).unwrap_or_default();

    Ok(ReelInfo {
        shortcode: shortcode.to_owned(),
        url: crate::link::Link::Instagram {
            code: shortcode.to_string(),
        }
        .canonical(),
        video_headers: Default::default(),
        video_url,
        thumbnail_url: meta(&doc, "og:image"),
        caption: d_caption.or(t_caption),
        author: d_author.or(t_author),
        duration_ms: None,
        comment_count: None,
        comments: vec![],
        music: None,
        media_id: None,
        comments_cursor: None,
        slides: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REEL: &str = include_str!("../../tests/fixtures/og_reel.html");
    const LOGIN: &str = include_str!("../../tests/fixtures/og_login_wall.html");
    const NO_VIDEO: &str = include_str!("../../tests/fixtures/og_no_video.html");

    #[test]
    fn parses_public_reel() {
        let r = parse_og(REEL, "ABC123").unwrap();
        assert_eq!(r.shortcode, "ABC123");
        assert_eq!(
            r.video_url,
            "https://cdn.example.invalid/v/t50/ABC123_secure.mp4?efg=abc&_nc_ht=example"
        );
        assert_eq!(
            r.thumbnail_url.as_deref(),
            Some("https://cdn.example.invalid/v/t51/thumb_ABC123.jpg?stp=dst-jpg&_nc_ht=example")
        );
        assert_eq!(r.author.as_deref(), Some("sample.creator"));
        assert_eq!(
            r.caption.as_deref(),
            Some("Sunday hike & coffee \u{2615} #trail")
        );
    }

    #[test]
    fn falls_back_to_plain_og_video() {
        let html = r#"<meta property="og:video" content="https://x.invalid/a.mp4">"#;
        let r = parse_og(html, "C").unwrap();
        assert_eq!(r.video_url, "https://x.invalid/a.mp4");
        assert!(r.author.is_none() && r.caption.is_none() && r.thumbnail_url.is_none());
    }

    #[test]
    fn title_fallback_for_author_and_caption() {
        let html = r#"<meta property="og:video" content="https://x.invalid/a.mp4">
            <meta property="og:title" content="Some Name (@some_name) on Instagram: &quot;hi&quot;">"#;
        let r = parse_og(html, "C").unwrap();
        assert_eq!(r.author.as_deref(), Some("some_name"));
        assert_eq!(r.caption.as_deref(), Some("hi"));
    }

    #[test]
    fn display_name_starting_with_login_is_not_a_wall() {
        let html = r#"<meta property="og:title" content="Login Guy on Instagram: &quot;x&quot;">
            <meta property="og:image" content="https://x.invalid/i.jpg">"#;
        assert_eq!(parse_og(html, "C").unwrap_err(), OgError::NoVideo);
    }

    #[test]
    fn rejects_non_http_video() {
        let html = r#"<meta property="og:video" content="/rel.mp4">
            <meta property="og:image" content="https://x.invalid/i.jpg">"#;
        assert_eq!(parse_og(html, "C").unwrap_err(), OgError::NoVideo);
    }

    #[test]
    fn invalid_secure_url_falls_back_to_plain() {
        let html = r#"<meta property="og:video:secure_url" content="//cdn.x/a.mp4">
            <meta name="OG:Video" content="https://cdn.x/a.mp4">"#;
        assert_eq!(
            parse_og(html, "C").unwrap().video_url,
            "https://cdn.x/a.mp4"
        );
    }

    #[test]
    fn truncated_caption_has_no_stray_quote() {
        let html = r#"<meta property="og:video" content="https://x.invalid/a.mp4">
            <meta property="og:description" content="1 likes - user on May 1, 2024: &quot;Long text...">"#;
        assert_eq!(
            parse_og(html, "C").unwrap().caption.as_deref(),
            Some("Long text...")
        );
    }

    #[test]
    fn login_wall() {
        assert_eq!(
            parse_og(LOGIN, "ABC123").unwrap_err(),
            OgError::LoginRequired
        );
    }

    #[test]
    fn missing_video() {
        assert_eq!(parse_og(NO_VIDEO, "XYZ789").unwrap_err(), OgError::NoVideo);
    }

    #[test]
    fn malformed() {
        assert_eq!(parse_og("", "A").unwrap_err(), OgError::Malformed);
        assert_eq!(
            parse_og("<html><body>hi</body></html>", "A").unwrap_err(),
            OgError::Malformed
        );
    }
}
