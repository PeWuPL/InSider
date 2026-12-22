//! Extractor for `https://www.instagram.com/reel/<code>/embed/captioned/`.
//!
//! NOTE: the real page format is unverified live. The fixtures in
//! `tests/fixtures/embed_*.html` are hand-reconstructed from memory of the
//! known shapes (redacted, invented data). Two shapes are supported:
//! - `"contextJSON":"<JSON-escaped string>"` holding `{"gql_data":{"shortcode_media":{..}}}`
//! - `__additionalDataLoaded('extra', {"shortcode_media":{..}})`
//!
//! Expect breakage; update the fixtures once the live format is checked.

// Wired into the extractor chain by a later unit.

use crate::ReelInfo;
use serde_json::Value;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum EmbedError {
    #[error("login required")]
    LoginRequired,
    #[error("post is not a video")]
    NotVideo,
    #[error("malformed embed page")]
    Malformed,
}

pub(crate) fn parse_embed(html: &str, shortcode: &str) -> Result<ReelInfo, EmbedError> {
    let docs = find_json(html);
    let Some(media) = docs.iter().find_map(|d| find_key(d, "shortcode_media")) else {
        return Err(if looks_gated(html) {
            EmbedError::LoginRequired
        } else {
            EmbedError::Malformed
        });
    };
    if media.is_null() {
        // Gated/removed posts come back with a null media object.
        return Err(EmbedError::LoginRequired);
    }
    // Guard against a cached/redirected page for a different post.
    if let Some(code) = media.get("shortcode").and_then(Value::as_str)
        && code != shortcode
    {
        return Err(EmbedError::Malformed);
    }
    let video_url = media
        .get("video_url")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let video_url = match (media.get("is_video").and_then(Value::as_bool), video_url) {
        (Some(false), _) => return Err(EmbedError::NotVideo),
        (Some(true), Some(u)) => u.to_string(),
        _ => return Err(EmbedError::Malformed),
    };
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_string);
    let thumbnail_url = text(media.get("thumbnail_src")).or_else(|| text(media.get("display_url")));
    let caption =
        text(media.pointer("/edge_media_to_caption/edges/0/node/text")).filter(|s| !s.is_empty());
    let author = text(media.pointer("/owner/username"));
    Ok(ReelInfo {
        shortcode: shortcode.to_string(),
        url: crate::link::Link::Instagram {
            code: shortcode.to_string(),
        }
        .canonical(),
        video_headers: Default::default(),
        video_url,
        thumbnail_url,
        caption,
        author,
        duration_ms: None,
        comment_count: None,
        comments: vec![],
        music: None,
        media_id: None,
        comments_cursor: None,
        slides: Vec::new(),
    })
}

fn looks_gated(html: &str) -> bool {
    html.contains("/accounts/login") || html.contains("Log in to see")
}

/// Collect every embedded JSON document, trying each known shape.
fn find_json(html: &str) -> Vec<Value> {
    let mut out = Vec::new();
    const CTX: &str = "\"contextJSON\":";
    for (i, _) in html.match_indices(CTX) {
        let rest = html[i + CTX.len()..].trim_start();
        if let Some(Ok(Value::String(s))) = first_value(rest)
            && let Ok(v) = serde_json::from_str(&s)
        {
            out.push(v);
        }
    }
    const ADD: &str = "__additionalDataLoaded(";
    for (i, _) in html.match_indices(ADD) {
        let rest = &html[i + ADD.len()..];
        // Skip the first (quoted name) argument; the payload starts at the next `{`.
        if let Some(c) = rest.find(',')
            && let Some(Ok(v)) = first_value(rest[c + 1..].trim_start())
        {
            out.push(v);
        }
    }
    out
}

fn first_value(s: &str) -> Option<Result<Value, serde_json::Error>> {
    serde_json::Deserializer::from_str(s)
        .into_iter::<Value>()
        .next()
}

/// Depth-first search for `key`, so small layout changes above it don't matter.
fn find_key<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m
            .get(key)
            .or_else(|| m.values().find_map(|c| find_key(c, key))),
        Value::Array(a) => a.iter().find_map(|c| find_key(c, key)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REEL: &str = include_str!("../../tests/fixtures/embed_reel.html");
    const REEL_ADDITIONAL: &str = include_str!("../../tests/fixtures/embed_reel_additional.html");
    const IMAGE: &str = include_str!("../../tests/fixtures/embed_image.html");
    const LOGIN: &str = include_str!("../../tests/fixtures/embed_login.html");
    const GARBLED: &str = include_str!("../../tests/fixtures/embed_garbled.html");

    #[test]
    fn public_reel() {
        let r = parse_embed(REEL, "Cabc123").unwrap();
        assert_eq!(r.shortcode, "Cabc123");
        assert_eq!(
            r.video_url,
            "https://scontent.example-cdn.net/v/t50/reel_abc123.mp4?_nc_ht=x&oe=1"
        );
        assert_eq!(
            r.thumbnail_url.as_deref(),
            Some("https://scontent.example-cdn.net/v/t51/thumb_abc123.jpg?_nc_ht=x&oe=1")
        );
        assert_eq!(
            r.caption.as_deref(),
            Some("Sunset over the pier \u{1F305} \"no filter\"\nsecond line")
        );
        assert_eq!(r.author.as_deref(), Some("example_user"));
    }

    #[test]
    fn additional_data_shape() {
        let r = parse_embed(REEL_ADDITIONAL, "Cabc123").unwrap();
        assert_eq!(
            r.video_url,
            "https://scontent.example-cdn.net/v/t50/reel_abc123.mp4"
        );
        assert_eq!(r.author.as_deref(), Some("example_user"));
        assert_eq!(r.caption, None);
    }

    #[test]
    fn image_post_is_not_video() {
        assert_eq!(
            parse_embed(IMAGE, "Cimg").unwrap_err(),
            EmbedError::NotVideo
        );
    }

    #[test]
    fn login_wall() {
        assert_eq!(
            parse_embed(LOGIN, "Cx").unwrap_err(),
            EmbedError::LoginRequired
        );
    }

    #[test]
    fn garbled_and_empty() {
        assert_eq!(
            parse_embed(GARBLED, "Cx").unwrap_err(),
            EmbedError::Malformed
        );
        assert_eq!(parse_embed("", "Cx").unwrap_err(), EmbedError::Malformed);
    }

    #[test]
    fn null_media_and_missing_media_are_gated() {
        let null = "<script>__additionalDataLoaded('extra',{\"shortcode_media\":null});</script>";
        assert_eq!(
            parse_embed(null, "C").unwrap_err(),
            EmbedError::LoginRequired
        );
        let none = "<script>__additionalDataLoaded('extra',null);</script><a href=\"/accounts/login/\">x</a>";
        assert_eq!(
            parse_embed(none, "C").unwrap_err(),
            EmbedError::LoginRequired
        );
    }

    #[test]
    fn skips_unrelated_blocks_and_wrong_shortcode() {
        let html = format!(
            "<script>__additionalDataLoaded('other',{{\"a\":1}});</script>{REEL_ADDITIONAL}"
        );
        assert!(parse_embed(&html, "Cabc123").is_ok());
        assert_eq!(
            parse_embed(REEL, "Cother").unwrap_err(),
            EmbedError::Malformed
        );
    }
}
