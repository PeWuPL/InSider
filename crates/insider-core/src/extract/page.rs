//! Extractor for the public reel page `https://www.instagram.com/reel/<code>/`
//! fetched with a desktop-browser User-Agent.
//!
//! Verified live (2026-12-12, logged out): the page embeds media data in
//! `<script type="application/json" data-sjs>` blocks. The media object has
//! `code`, `video_versions[{type,url}]`, `display_uri`, `caption.text` and
//! `user.username`. Photo posts have `image_versions2.candidates[{url}]` instead, per
//! entry of `carousel_media` when there are several. Other User-Agents (Android Chrome,
//! link-preview crawlers) get a generic shell without this data. Expect breakage.

use crate::{Comment, CommentPage, Music, ReelInfo};
use serde_json::Value;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum PageError {
    #[error("no media data in page")]
    Malformed,
}

pub(crate) fn parse_page(html: &str, shortcode: &str) -> Result<ReelInfo, PageError> {
    for block in json_blocks(html) {
        if !block.contains("\"video_versions\"") && !block.contains("\"image_versions2\"") {
            continue;
        }
        let Ok(doc) = serde_json::from_str::<Value>(block) else {
            continue;
        };
        // Photos first: a carousel may hold videos, which are not the post itself.
        let found = find_photos(&doc, shortcode).or_else(|| find_media(&doc, shortcode));
        if let Some(mut info) = found {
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

/// The video post `shortcode`.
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
                return Some(ReelInfo {
                    video_url: video_url.to_string(),
                    duration_ms: o
                        .get("video_dash_manifest")
                        .and_then(Value::as_str)
                        .and_then(super::verify::manifest_duration_ms),
                    ..post_info(v, shortcode)
                });
            }
            o.values().find_map(|c| find_media(c, shortcode))
        }
        Value::Array(a) => a.iter().find_map(|c| find_media(c, shortcode)),
        _ => None,
    }
}

/// The photo post `shortcode`: a carousel, or a single photo as one slide. The code must
/// match exactly, because the page also lists the author's other posts.
fn find_photos(v: &Value, shortcode: &str) -> Option<ReelInfo> {
    match v {
        Value::Object(o) => {
            if o.get("code").and_then(Value::as_str) == Some(shortcode) {
                let slides = slides(v);
                if !slides.is_empty() {
                    return Some(ReelInfo {
                        slides,
                        ..post_info(v, shortcode)
                    });
                }
            }
            o.values().find_map(|c| find_photos(c, shortcode))
        }
        Value::Array(a) => a.iter().find_map(|c| find_photos(c, shortcode)),
        _ => None,
    }
}

/// `media_type` of a single photo (2 is a video, 8 a carousel).
const MEDIA_TYPE_PHOTO: u64 = 1;

/// Image URLs of a post. A video inside a carousel is represented by its cover.
fn slides(post: &Value) -> Vec<String> {
    if let Some(items) = post.get("carousel_media").and_then(Value::as_array) {
        return items
            .iter()
            .filter_map(|i| full_image(i).or_else(|| display_image(i)))
            .map(String::from)
            .collect();
    }
    // A video post without its video must fail, not turn into a still image.
    if post.get("media_type").and_then(Value::as_u64) != Some(MEDIA_TYPE_PHOTO) {
        return Vec::new();
    }
    full_image(post).map(String::from).into_iter().collect()
}

/// The first candidate is the full-size image.
fn full_image(media: &Value) -> Option<&str> {
    media
        .pointer("/image_versions2/candidates/0/url")
        .and_then(Value::as_str)
        .filter(|u| is_http(u))
}

/// A reduced (640 px) image.
fn display_image(media: &Value) -> Option<&str> {
    media
        .get("display_uri")
        .and_then(Value::as_str)
        .filter(|u| is_http(u))
}

/// What video and photo posts have in common; the media itself is left empty.
fn post_info(v: &Value, shortcode: &str) -> ReelInfo {
    let text = |path: &str| v.pointer(path).and_then(Value::as_str).map(String::from);
    ReelInfo {
        shortcode: shortcode.to_string(),
        url: crate::link::Link::Instagram {
            code: shortcode.to_string(),
        }
        .canonical(),
        video_url: String::new(),
        video_headers: Default::default(),
        thumbnail_url: display_image(v).or_else(|| full_image(v)).map(String::from),
        caption: text("/caption/text"),
        author: text("/user/username"),
        duration_ms: None,
        comment_count: v.get("comment_count").and_then(Value::as_u64),
        comments: Vec::new(),
        music: parse_music(v.get("clips_metadata")),
        media_id: text("/pk"),
        comments_cursor: None,
        slides: Vec::new(),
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

    const CAROUSEL: &str = include_str!("../../tests/fixtures/page_carousel.html");

    #[test]
    fn parses_photo_carousel() {
        let r = parse_page(CAROUSEL, "Car123XyZ_9").unwrap();
        assert_eq!(
            r.slides,
            [
                "https://scontent.example.invalid/img/1_full.jpg?a=1&b=2",
                "https://scontent.example.invalid/img/2_cover.jpg",
                "https://scontent.example.invalid/img/3_640.jpg",
            ]
        );
        assert_eq!(r.video_url, "");
        assert_eq!(r.duration_ms, None);
        assert_eq!(r.music, None);
        assert_eq!(r.url, "https://www.instagram.com/reel/Car123XyZ_9/");
        assert_eq!(
            r.thumbnail_url.as_deref(),
            Some("https://scontent.example.invalid/img/1_640.jpg")
        );
        assert_eq!(r.caption.as_deref(), Some("three slides"));
        assert_eq!(r.author.as_deref(), Some("some_user"));
        assert_eq!(r.media_id.as_deref(), Some("77"));
        assert_eq!(r.comment_count, Some(5));
        assert_eq!(r.comments.len(), 1);
        assert_eq!(r.comments_cursor.as_deref(), Some("next"));
    }

    #[test]
    fn carousel_without_any_video_is_parsed() {
        let html = CAROUSEL.replace("video_versions", "other_versions");
        assert_eq!(parse_page(&html, "Car123XyZ_9").unwrap().slides.len(), 3);
    }

    #[test]
    fn listed_posts_without_slides_are_not_opened() {
        // In the author's timeline: only a reduced cover is known.
        assert_eq!(
            parse_page(CAROUSEL, "Listed00001").unwrap_err(),
            PageError::Malformed
        );
    }

    #[test]
    fn single_photo_is_one_slide_but_a_broken_video_is_not() {
        let page = |media_type: u8| {
            format!(
                r#"<script type="application/json" data-sjs>{{"code":"P","media_type":{media_type},
                "image_versions2":{{"candidates":[{{"url":"https://x.invalid/p.jpg"}}]}}}}</script>"#
            )
        };
        let photo = parse_page(&page(1), "P").unwrap();
        assert_eq!(photo.slides, ["https://x.invalid/p.jpg"]);
        assert_eq!(parse_page(&page(2), "P").unwrap_err(), PageError::Malformed);
    }

    #[test]
    fn a_reel_has_no_slides() {
        assert!(parse_page(REEL, "Abc123XyZ_9").unwrap().slides.is_empty());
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
