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
#![allow(dead_code)]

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
    let Some(root) = find_json(html) else {
        return Err(if looks_gated(html) {
            EmbedError::LoginRequired
        } else {
            EmbedError::Malformed
        });
    };
    let media = find_key(&root, "shortcode_media").ok_or(EmbedError::Malformed)?;
    if media.is_null() {
        // Gated/removed posts come back with a null media object.
        return Err(EmbedError::LoginRequired);
    }
    let is_video = media.get("is_video").and_then(Value::as_bool);
    let video_url = media
        .get("video_url")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let video_url = match (is_video, video_url) {
        (Some(false), _) | (None, None) => return Err(EmbedError::NotVideo),
        (_, Some(u)) => u.to_string(),
        (Some(true), None) => return Err(EmbedError::Malformed),
    };
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_string);
    let thumbnail_url = text(media.get("display_url")).or_else(|| text(media.get("thumbnail_src")));
    let caption =
        text(media.pointer("/edge_media_to_caption/edges/0/node/text")).filter(|s| !s.is_empty());
    let author = text(media.pointer("/owner/username"));
    Ok(ReelInfo {
        shortcode: shortcode.to_string(),
        video_url,
        thumbnail_url,
        caption,
        author,
    })
}

fn looks_gated(html: &str) -> bool {
    html.contains("/accounts/login") || html.contains("Log in to see")
}

/// Locate the embedded JSON document, trying each known shape.
fn find_json(html: &str) -> Option<Value> {
    const CTX: &str = "\"contextJSON\":";
    if let Some(i) = html.find(CTX) {
        let rest = html[i + CTX.len()..].trim_start();
        if let Some(Ok(Value::String(s))) = first_value(rest)
            && let Ok(v) = serde_json::from_str(&s)
        {
            return Some(v);
        }
    }
    const ADD: &str = "__additionalDataLoaded(";
    if let Some(i) = html.find(ADD) {
        let rest = &html[i + ADD.len()..];
        // Skip the `'extra',` first argument.
        if let Some(c) = rest.find(',')
            && let Some(Ok(v)) = first_value(rest[c + 1..].trim_start())
        {
            return Some(v);
        }
    }
    None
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
}
