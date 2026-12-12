//! Extractor for the public reel page `https://www.instagram.com/reel/<code>/`
//! fetched with a desktop-browser User-Agent.
//!
//! Verified live (2026-12-12, logged out): the page embeds media data in
//! `<script type="application/json" data-sjs>` blocks. The media object has
//! `code`, `video_versions[{type,url}]`, `display_uri`, `caption.text` and
//! `user.username`. Other User-Agents (Android Chrome, link-preview crawlers)
//! get a generic shell without this data. Expect breakage.

use crate::{Comment, ReelInfo};
use serde_json::Value;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum PageError {
    #[error("no media data in page")]
    Malformed,
}

pub(crate) fn parse_page(html: &str, shortcode: &str) -> Result<ReelInfo, PageError> {
    for block in json_blocks(html) {
        if !block.contains("\"video_versions\"") {
            continue;
        }
        let Ok(doc) = serde_json::from_str::<Value>(block) else {
            continue;
        };
        if let Some(mut info) = find_media(&doc, shortcode) {
            // The comments sit next to the media object, in the same block.
            info.comments = find_comments(&doc, shortcode);
            return Ok(info);
        }
    }
    Err(PageError::Malformed)
}

/// Contents of every `<script type="application/json" ... data-sjs>` element.
fn json_blocks(html: &str) -> impl Iterator<Item = &str> {
    html.split("<script type=\"application/json\"")
        .skip(1)
        .filter_map(|chunk| {
            let (attrs, rest) = chunk.split_once('>')?;
            if !attrs.contains("data-sjs") {
                return None;
            }
            rest.split_once("</script>").map(|(body, _)| body)
        })
}

fn is_http(u: &str) -> bool {
    url::Url::parse(u).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}

fn find_media(v: &Value, shortcode: &str) -> Option<ReelInfo> {
    match v {
        Value::Object(o) => {
            if let Some(Value::Array(versions)) = o.get("video_versions")
                && o.get("code")
                    .and_then(Value::as_str)
                    .is_none_or(|c| c == shortcode)
                && let Some(video_url) = versions
                    .iter()
                    .filter_map(|x| x.get("url").and_then(Value::as_str))
                    .find(|u| is_http(u))
            {
                let thumb = o
                    .get("display_uri")
                    .and_then(Value::as_str)
                    .or_else(|| {
                        v.pointer("/image_versions2/candidates/0/url")
                            .and_then(Value::as_str)
                    })
                    .filter(|u| is_http(u));
                return Some(ReelInfo {
                    shortcode: shortcode.to_string(),
                    video_url: video_url.to_string(),
                    thumbnail_url: thumb.map(String::from),
                    caption: v
                        .pointer("/caption/text")
                        .and_then(Value::as_str)
                        .map(String::from),
                    author: v
                        .pointer("/user/username")
                        .and_then(Value::as_str)
                        .map(String::from),
                    duration_ms: o
                        .get("video_dash_manifest")
                        .and_then(Value::as_str)
                        .and_then(super::verify::manifest_duration_ms),
                    comment_count: o.get("comment_count").and_then(Value::as_u64),
                    comments: Vec::new(),
                });
            }
            o.values().find_map(|c| find_media(c, shortcode))
        }
        Value::Array(a) => a.iter().find_map(|c| find_media(c, shortcode)),
        _ => None,
    }
}

/// Top-level comments of the first `comments_connection` that belongs to `shortcode`
/// (or carries no `code`). Entries without text are skipped.
fn find_comments(v: &Value, shortcode: &str) -> Vec<Comment> {
    match v {
        Value::Object(o) => {
            if let Some(edges) = o
                .get("comments_connection")
                .and_then(|c| c.get("edges"))
                .and_then(Value::as_array)
                && o.get("code")
                    .and_then(Value::as_str)
                    .is_none_or(|c| c == shortcode)
            {
                return edges
                    .iter()
                    .filter_map(|e| parse_comment(e.get("node")?))
                    .collect();
            }
            o.values()
                .map(|c| find_comments(c, shortcode))
                .find(|c| !c.is_empty())
                .unwrap_or_default()
        }
        Value::Array(a) => a
            .iter()
            .map(|c| find_comments(c, shortcode))
            .find(|c| !c.is_empty())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn parse_comment(n: &Value) -> Option<Comment> {
    let text = n.get("text").and_then(Value::as_str)?.trim();
    if text.is_empty() {
        return None;
    }
    Some(Comment {
        author: n
            .pointer("/user/username")
            .and_then(Value::as_str)
            .map(String::from),
        text: text.to_string(),
        like_count: n
            .get("comment_like_count")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        created_at: n.get("created_at").and_then(Value::as_u64),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Same shape as a real page, with invented data.
    const REEL: &str = include_str!("../../tests/fixtures/page_reel.html");

    #[test]
    fn parses_reel() {
        let r = parse_page(REEL, "Abc123XyZ_9").unwrap();
        assert_eq!(
            r.video_url,
            "https://scontent.example.invalid/v/hd.mp4?a=1&b=2"
        );
        assert_eq!(
            r.thumbnail_url.as_deref(),
            Some("https://scontent.example.invalid/img/thumb.jpg")
        );
        assert_eq!(r.caption.as_deref(), Some("hello \u{1F634}\n#tag"));
        assert_eq!(r.author.as_deref(), Some("some_user"));
        assert_eq!(r.duration_ms, Some(5633));
    }

    #[test]
    fn parses_comments() {
        let r = parse_page(REEL, "Abc123XyZ_9").unwrap();
        assert_eq!(r.comment_count, Some(3));
        // The empty-text entry is skipped.
        assert_eq!(
            r.comments,
            vec![
                Comment {
                    author: Some("fan_one".into()),
                    text: "so good \u{1F602}".into(),
                    like_count: 9,
                    created_at: Some(1_797_009_942),
                },
                Comment {
                    author: None,
                    text: "@some_user".into(),
                    like_count: 0,
                    created_at: None,
                },
            ]
        );
    }

    #[test]
    fn reel_without_comments_has_empty_list() {
        let html = REEL.replace("comments_connection", "other_connection");
        let r = parse_page(&html, "Abc123XyZ_9").unwrap();
        assert!(r.comments.is_empty());
    }

    #[test]
    fn wrong_shortcode_is_rejected() {
        assert_eq!(
            parse_page(REEL, "Other000000").unwrap_err(),
            PageError::Malformed
        );
    }

    #[test]
    fn shell_page_is_malformed() {
        let shell = "<html><title>Instagram</title><script type=\"application/json\" data-sjs>{\"a\":1}</script></html>";
        assert_eq!(
            parse_page(shell, "Abc123XyZ_9").unwrap_err(),
            PageError::Malformed
        );
        assert_eq!(parse_page("", "x").unwrap_err(), PageError::Malformed);
    }
}
