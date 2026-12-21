//! Extractor for the public reel page `https://www.instagram.com/reel/<code>/`
//! fetched with a desktop-browser User-Agent.
//!
//! Verified live (2026-12-12, logged out): the page embeds media data in
//! `<script type="application/json" data-sjs>` blocks. The media object has
//! `code`, `video_versions[{type,url}]`, `display_uri`, `caption.text` and
//! `user.username`. Other User-Agents (Android Chrome, link-preview crawlers)
//! get a generic shell without this data. Expect breakage.

use crate::{Comment, CommentPage, Music, ReelInfo};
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
            let page = find_comments(&doc, shortcode);
            info.comments = page.comments;
            info.comments_cursor = page.next_cursor;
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
                    url: crate::link::Link::Instagram {
                        code: shortcode.to_string(),
                    }
                    .canonical(),
                    video_headers: Default::default(),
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
                    media_id: o.get("pk").and_then(Value::as_str).map(String::from),
                    comments_cursor: None,
                    music: parse_music(o.get("clips_metadata")),
                });
            }
            o.values().find_map(|c| find_media(c, shortcode))
        }
        Value::Array(a) => a.iter().find_map(|c| find_media(c, shortcode)),
        _ => None,
    }
}

/// Sound of the reel. A licensed song is `music_info.music_asset_info{title,display_artist}`
/// (shape from Instagram's API, not yet seen live); otherwise `original_sound_info`
/// (verified live) names the author's own audio.
fn parse_music(clips: Option<&Value>) -> Option<Music> {
    let clips = clips?;
    let text = |v: Option<&Value>| {
        v.and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    if let Some(title) = text(clips.pointer("/music_info/music_asset_info/title")) {
        return Some(Music {
            title,
            artist: text(clips.pointer("/music_info/music_asset_info/display_artist")),
            is_original: false,
        });
    }
    let original = clips.get("original_sound_info")?;
    Some(Music {
        title: text(original.get("original_audio_title"))?,
        artist: text(original.pointer("/ig_artist/username")),
        is_original: true,
    })
}

/// Comments and the next cursor of the `comments_connection` that belongs to
/// `shortcode`. A connection next to an object with that `code` wins. Connections
/// whose parent has no `code` are used only when the block holds exactly one
/// connection, so another post's comments are never attached to this reel.
/// Entries without text are skipped.
fn find_comments(v: &Value, shortcode: &str) -> CommentPage {
    let mut own = None;
    let mut anonymous = Vec::new();
    collect_connections(v, shortcode, &mut own, &mut anonymous);
    match (own, anonymous.as_slice()) {
        (Some(conn), _) => parse_connection(conn),
        (None, [conn]) => parse_connection(conn),
        _ => CommentPage::default(),
    }
}

fn collect_connections<'a>(
    v: &'a Value,
    shortcode: &str,
    own: &mut Option<&'a Value>,
    anonymous: &mut Vec<&'a Value>,
) {
    match v {
        Value::Object(o) => {
            if let Some(conn) = o.get("comments_connection")
                && conn.get("edges").is_some_and(Value::is_array)
            {
                match o.get("code").and_then(Value::as_str) {
                    Some(c) if c == shortcode => {
                        own.get_or_insert(conn);
                    }
                    Some(_) => {}
                    None => anonymous.push(conn),
                }
            }
            for c in o.values() {
                collect_connections(c, shortcode, own, anonymous);
            }
        }
        Value::Array(a) => {
            for c in a {
                collect_connections(c, shortcode, own, anonymous);
            }
        }
        _ => {}
    }
}

/// Parses a `comments_connection` object (embedded in the page and returned by the
/// pagination query alike).
pub(crate) fn parse_connection(conn: &Value) -> CommentPage {
    let comments = conn
        .get("edges")
        .and_then(Value::as_array)
        .map(|edges| {
            edges
                .iter()
                .filter_map(|e| parse_comment(e.get("node")?))
                .collect()
        })
        .unwrap_or_default();
    let next_cursor = conn
        .pointer("/page_info/has_next_page")
        .and_then(Value::as_bool)
        .filter(|more| *more)
        .and_then(|_| conn.pointer("/page_info/end_cursor"))
        .and_then(Value::as_str)
        .filter(|c| !c.is_empty())
        .map(String::from);
    CommentPage {
        comments,
        next_cursor,
    }
}

fn parse_comment(n: &Value) -> Option<Comment> {
    let text = n.get("text").and_then(Value::as_str)?.trim();
    if text.is_empty() {
        return None;
    }
    Some(Comment {
        id: n.get("pk").or_else(|| n.get("id")).and_then(|i| {
            i.as_str()
                .map(String::from)
                .or_else(|| i.as_u64().map(|u| u.to_string()))
        }),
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
                    id: Some("1".into()),
                    author: Some("fan_one".into()),
                    text: "so good \u{1F602}".into(),
                    like_count: 9,
                    created_at: Some(1_797_009_942),
                },
                Comment {
                    id: Some("3".into()),
                    author: None,
                    text: "@some_user".into(),
                    like_count: 0,
                    created_at: None,
                },
            ]
        );
    }

    #[test]
    fn comments_of_another_post_are_not_attached() {
        let doc = r#"{"a":{"code":"OTHER","comments_connection":{"edges":[{"node":{"pk":"9","text":"x"}}]}},
            "b":{"comments_connection":{"edges":[{"node":{"pk":"8","text":"y"}}]}}}"#;
        let doc: Value = serde_json::from_str(doc).unwrap();
        // One code-less connection is the only candidate besides another post's.
        assert_eq!(find_comments(&doc, "MINE").comments.len(), 1);
        let two = r#"{"a":{"comments_connection":{"edges":[]}},"b":{"comments_connection":{"edges":[]}}}"#;
        let two: Value = serde_json::from_str(two).unwrap();
        assert_eq!(find_comments(&two, "MINE"), CommentPage::default());
    }

    #[test]
    fn parses_original_sound() {
        let r = parse_page(REEL, "Abc123XyZ_9").unwrap();
        assert_eq!(
            r.music,
            Some(Music {
                title: "Original audio".into(),
                artist: Some("some_user".into()),
                is_original: true,
            })
        );
    }

    #[test]
    fn parses_licensed_song_and_missing_music() {
        let clips = serde_json::json!({"music_info": {"music_asset_info":
            {"title": " Song ", "display_artist": "Band"}}, "original_sound_info": null});
        assert_eq!(
            parse_music(Some(&clips)),
            Some(Music {
                title: "Song".into(),
                artist: Some("Band".into()),
                is_original: false
            })
        );
        assert_eq!(parse_music(None), None);
        assert_eq!(
            parse_music(Some(&serde_json::json!({"music_info": null}))),
            None
        );
    }

    #[test]
    fn exposes_cursor_for_more_comments() {
        let more = REEL.replace(
            "\"end_cursor\":null,\"has_next_page\":false",
            "\"end_cursor\":\"{\\\"c\\\":1}\",\"has_next_page\":true",
        );
        let r = parse_page(&more, "Abc123XyZ_9").unwrap();
        assert_eq!(r.comments_cursor.as_deref(), Some("{\"c\":1}"));
        assert_eq!(
            parse_page(REEL, "Abc123XyZ_9").unwrap().comments_cursor,
            None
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
