//! Public TikTok videos, logged out: the video page embeds the item as JSON and the web
//! comment list answers without a signature (see docs/EXTRACTION.md). The video file is
//! served only with the anonymous `tt_chain_token` cookie the page sets and a Referer.
//! No login and no request signing; expect breakage.

use super::chain::{DESKTOP_UA, Fetcher, HttpResponse, status_error};
use crate::link::{Link, tiktok_key};
use crate::{Comment, CommentPage, Music, ReelError, ReelInfo};
use serde_json::Value;
use std::collections::HashMap;

const ORIGIN: &str = "https://www.tiktok.com/";
const DATA_SCRIPT: &str = "id=\"__UNIVERSAL_DATA_FOR_REHYDRATION__\"";
const CHAIN_COOKIE: &str = "tt_chain_token";
const COMMENT_PAGE_SIZE: u32 = 20;
/// `statusCode` of a video that exists but is not public (private video or account).
const PRIVATE_CODES: [u64; 2] = [10216, 10222];

/// Loads a video page (following a share link) and, best effort, its first comments.
pub(crate) async fn fetch<F: Fetcher>(f: &F, link: &Link) -> Result<ReelInfo, ReelError> {
    if matches!(link, Link::TikTokPhoto { .. }) {
        return Err(ReelError::Unsupported);
    }
    let page = checked(f.get(&link.canonical(), DESKTOP_UA).await?)?;
    // A share link redirects to the video; an unknown one ends on the home page.
    let target = Link::parse(&page.final_url).unwrap_or_else(|_| link.clone());
    let id = match &target {
        Link::TikTok { id, .. } => id.clone(),
        Link::TikTokPhoto { .. } => return Err(ReelError::Unsupported),
        _ => return Err(ReelError::NotFound),
    };
    // It may redirect to the encoded-id form, whose page has no video: ask for the numeric one.
    let path = page.final_url.split(['?', '#']).next().unwrap_or("");
    let page = if path.contains(&id) {
        page
    } else {
        checked(f.get(&target.canonical(), DESKTOP_UA).await?)?
    };
    let mut info = parse_video(&page.body, &id)?;
    info.video_headers = HashMap::from([("Referer".to_string(), ORIGIN.to_string())]);
    if let Some(token) = f.cookie(&info.video_url, CHAIN_COOKIE) {
        info.video_headers
            .insert("Cookie".to_string(), format!("{CHAIN_COOKIE}={token}"));
    }
    if info.comment_count != Some(0) {
        match fetch_comments(f, &id, "0").await {
            Ok(first) => {
                info.comments = first.comments;
                info.comments_cursor = first.next_cursor;
            }
            // Keep the video; the sheet offers to load the comments again.
            Err(e) => {
                tracing::warn!("first comment page failed: {e}");
                info.comments_cursor = Some("0".to_string());
            }
        }
    }
    Ok(info)
}

fn checked(resp: HttpResponse) -> Result<HttpResponse, ReelError> {
    if let Some(e) = status_error(resp.status) {
        return Err(e);
    }
    if resp.final_url.contains("/login") {
        return Err(ReelError::LoginRequired);
    }
    Ok(resp)
}

fn page_data(html: &str) -> Option<Value> {
    let rest = html.split_once(DATA_SCRIPT)?.1;
    let body = rest.split_once('>')?.1.split_once("</script>")?.0;
    serde_json::from_str(body).ok()
}

fn text(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

fn https(v: Option<&Value>) -> Option<String> {
    text(v).filter(|u| url::Url::parse(u).is_ok_and(|u| u.scheme() == "https"))
}

/// The video item of a page. `id` must match, so another video is never shown for it.
fn parse_video(html: &str, id: &str) -> Result<ReelInfo, ReelError> {
    let data = page_data(html).ok_or(ReelError::ParseFailed)?;
    let detail = data
        .pointer("/__DEFAULT_SCOPE__/webapp.video-detail")
        .ok_or(ReelError::ParseFailed)?;
    match detail.get("statusCode").and_then(Value::as_u64) {
        Some(0) | None => {}
        Some(c) if PRIVATE_CODES.contains(&c) => return Err(ReelError::LoginRequired),
        Some(_) => return Err(ReelError::NotFound),
    }
    let item = detail
        .pointer("/itemInfo/itemStruct")
        .filter(|i| i.get("id").and_then(Value::as_str) == Some(id))
        .ok_or(ReelError::ParseFailed)?;
    if item.get("imagePost").is_some() {
        return Err(ReelError::Unsupported);
    }
    let video = item.get("video").ok_or(ReelError::ParseFailed)?;
    let author = text(item.pointer("/author/uniqueId"));
    let link = Link::TikTok {
        user: author.clone().unwrap_or_default(),
        id: id.to_string(),
    };
    Ok(ReelInfo {
        shortcode: tiktok_key(id),
        url: link.canonical(),
        video_url: video_url(video).ok_or(ReelError::ParseFailed)?,
        video_headers: HashMap::new(),
        thumbnail_url: https(video.get("originCover")).or_else(|| https(video.get("cover"))),
        caption: text(item.get("desc")),
        author,
        // TikTok gives whole seconds, too coarse for the duration check.
        duration_ms: None,
        comment_count: item.pointer("/stats/commentCount").and_then(Value::as_u64),
        comments: Vec::new(),
        music: parse_music(item.get("music")),
        media_id: Some(id.to_string()),
        comments_cursor: None,
        slides: Vec::new(),
    })
}

/// An H.264 stream when there is one (every device decodes it), else the default one.
fn video_url(video: &Value) -> Option<String> {
    let default = https(video.get("playAddr"));
    if video.get("codecType").and_then(Value::as_str) == Some("h264") && default.is_some() {
        return default;
    }
    video
        .get("bitrateInfo")
        .and_then(Value::as_array)
        .and_then(|all| {
            all.iter()
                .filter(|b| b.get("CodecType").and_then(Value::as_str) == Some("h264"))
                .find_map(|b| https(b.pointer("/PlayAddr/UrlList/0")))
        })
        .or(default)
}

fn parse_music(music: Option<&Value>) -> Option<Music> {
    let music = music?;
    Some(Music {
        title: text(music.get("title"))?,
        artist: text(music.get("authorName")),
        is_original: music.get("original").and_then(Value::as_bool) == Some(true),
    })
}

/// One page of top-level comments, starting at `cursor` ("0" for the first).
pub(crate) async fn fetch_comments<F: Fetcher>(
    f: &F,
    id: &str,
    cursor: &str,
) -> Result<CommentPage, ReelError> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(id) || !digits(cursor) {
        return Err(ReelError::ParseFailed);
    }
    let url = format!(
        "{ORIGIN}api/comment/list/?aid=1988&aweme_id={id}&count={COMMENT_PAGE_SIZE}&cursor={cursor}"
    );
    let resp = checked(f.get(&url, DESKTOP_UA).await?)?;
    parse_comments(&resp.body)
}

fn parse_comments(body: &str) -> Result<CommentPage, ReelError> {
    // A blocked request is answered with an empty body.
    let doc: Value = serde_json::from_str(body).map_err(|_| ReelError::ParseFailed)?;
    if doc.get("status_code").and_then(Value::as_u64) != Some(0) {
        return Err(ReelError::ParseFailed);
    }
    let comments = doc
        .get("comments")
        .and_then(Value::as_array)
        .map(|all| all.iter().filter_map(parse_comment).collect())
        .unwrap_or_default();
    let next_cursor = (doc.get("has_more").and_then(Value::as_u64) == Some(1))
        .then(|| doc.get("cursor").and_then(Value::as_u64))
        .flatten()
        .map(|c| c.to_string());
    Ok(CommentPage {
        comments,
        next_cursor,
    })
}

fn parse_comment(c: &Value) -> Option<Comment> {
    Some(Comment {
        id: text(c.get("cid")),
        author: text(c.pointer("/user/unique_id")),
        text: text(c.get("text"))?,
        like_count: c.get("digg_count").and_then(Value::as_u64).unwrap_or(0),
        created_at: c.get("create_time").and_then(Value::as_u64),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // Same shape as a real page, with invented data.
    const PAGE: &str = include_str!("../../tests/fixtures/tiktok_video.html");
    const ID: &str = "7000000000000000123";
    const COMMENTS: &str = r#"{"status_code":0,"has_more":1,"cursor":20,"total":3,"comments":[
      {"cid":"1","text":"so soft","digg_count":4,"create_time":1700000000,"user":{"unique_id":"fan_one"}},
      {"cid":"2","text":"","digg_count":0,"create_time":1700000001,"user":{"unique_id":"sticker_only"}}]}"#;

    /// Answers requests in order and records the URLs.
    struct Fake {
        responses: Mutex<Vec<(u16, String, String)>>,
        seen: Mutex<Vec<String>>,
    }

    impl Fake {
        fn new(responses: &[(u16, &str, &str)]) -> Self {
            Self {
                responses: Mutex::new(
                    responses
                        .iter()
                        .map(|(s, u, b)| (*s, u.to_string(), b.to_string()))
                        .collect(),
                ),
                seen: Mutex::default(),
            }
        }
    }

    impl Fetcher for Fake {
        async fn get(&self, url: &str, _: &str) -> Result<HttpResponse, ReelError> {
            self.seen.lock().unwrap().push(url.to_string());
            let (status, final_url, body) = self.responses.lock().unwrap().remove(0);
            Ok(HttpResponse {
                status,
                final_url: if final_url.is_empty() {
                    url.to_string()
                } else {
                    final_url
                },
                body,
            })
        }
        async fn post_form(
            &self,
            _: &str,
            _: &str,
            _: &[(&str, &str)],
            _: String,
        ) -> Result<HttpResponse, ReelError> {
            unreachable!("TikTok needs no POST")
        }
        fn cookie(&self, _: &str, name: &str) -> Option<String> {
            (name == CHAIN_COOKIE).then(|| "abc==".to_string())
        }
    }

    fn link(s: &str) -> Link {
        Link::parse(s).unwrap()
    }

    #[test]
    fn parses_a_video_page() {
        let v = parse_video(PAGE, ID).unwrap();
        assert_eq!(v.shortcode, "tt:7000000000000000123");
        assert_eq!(
            v.url,
            "https://www.tiktok.com/@some.cats_1/video/7000000000000000123"
        );
        assert_eq!(
            v.video_url,
            "https://v16-webapp-prime.tiktok.com/video/play"
        );
        assert_eq!(v.author.as_deref(), Some("some.cats_1"));
        assert_eq!(v.caption.as_deref(), Some("a cat in a box #cats"));
        assert_eq!(
            v.thumbnail_url.as_deref(),
            Some("https://p16.example/origin.jpg")
        );
        assert_eq!(v.comment_count, Some(3));
        assert_eq!(v.duration_ms, None);
        assert!(v.music.unwrap().is_original);
    }

    #[test]
    fn prefers_h264_when_the_default_is_not() {
        let page = PAGE.replace("\"codecType\":\"h264\"", "\"codecType\":\"h265_hvc1\"");
        let v = parse_video(&page, ID).unwrap();
        assert_eq!(
            v.video_url,
            "https://v16-webapp-prime.tiktok.com/video/h264"
        );
    }

    #[test]
    fn page_errors() {
        let code = |c: &str| PAGE.replace("\"statusCode\":0", &format!("\"statusCode\":{c}"));
        assert_eq!(
            parse_video(&code("10204"), ID).unwrap_err(),
            ReelError::NotFound
        );
        assert_eq!(
            parse_video(&code("10222"), ID).unwrap_err(),
            ReelError::LoginRequired
        );
        let photo = PAGE.replace("\"desc\":", "\"imagePost\":{},\"desc\":");
        assert_eq!(parse_video(&photo, ID).unwrap_err(), ReelError::Unsupported);
        assert_eq!(
            parse_video(PAGE, "999").unwrap_err(),
            ReelError::ParseFailed
        );
        assert_eq!(
            parse_video("<html>captcha</html>", ID).unwrap_err(),
            ReelError::ParseFailed
        );
    }

    #[test]
    fn parses_comments() {
        let p = parse_comments(COMMENTS).unwrap();
        assert_eq!(p.comments.len(), 1); // the sticker-only one has no text
        assert_eq!(p.comments[0].author.as_deref(), Some("fan_one"));
        assert_eq!(p.comments[0].like_count, 4);
        assert_eq!(p.next_cursor.as_deref(), Some("20"));
        let last = COMMENTS.replace("\"has_more\":1", "\"has_more\":0");
        assert_eq!(parse_comments(&last).unwrap().next_cursor, None);
        assert_eq!(parse_comments("").unwrap_err(), ReelError::ParseFailed);
    }

    #[tokio::test]
    async fn loads_video_headers_and_first_comments() {
        let f = Fake::new(&[(200, "", PAGE), (200, "", COMMENTS)]);
        let url = format!("https://www.tiktok.com/@some.cats_1/video/{ID}");
        let v = fetch(&f, &link(&url)).await.unwrap();
        assert_eq!(v.video_headers["Referer"], ORIGIN);
        assert_eq!(v.video_headers["Cookie"], "tt_chain_token=abc==");
        assert_eq!(v.comments.len(), 1);
        assert_eq!(v.comments_cursor.as_deref(), Some("20"));
        assert!(f.seen.lock().unwrap()[1].contains("cursor=0"));
    }

    #[tokio::test]
    async fn a_failed_comment_page_does_not_fail_the_video() {
        let f = Fake::new(&[(200, "", PAGE), (200, "", "")]);
        let url = format!("https://www.tiktok.com/@some.cats_1/video/{ID}");
        let v = fetch(&f, &link(&url)).await.unwrap();
        assert!(v.comments.is_empty());
        assert_eq!(v.comments_cursor.as_deref(), Some("0"));
    }

    #[tokio::test]
    async fn share_links_follow_the_redirect() {
        let target = format!("https://www.tiktok.com/@some.cats_1/video/{ID}?_r=1");
        let f = Fake::new(&[(200, &target, PAGE), (200, "", COMMENTS)]);
        let v = fetch(&f, &link("https://vm.tiktok.com/ZMabc/"))
            .await
            .unwrap();
        assert_eq!(v.media_id.as_deref(), Some(ID));

        let f = Fake::new(&[(200, "https://www.tiktok.com/?_r=1", "<html>")]);
        assert_eq!(
            fetch(&f, &link("https://vm.tiktok.com/gone/"))
                .await
                .unwrap_err(),
            ReelError::NotFound
        );
    }

    #[tokio::test]
    async fn a_redirect_to_an_encoded_id_loads_the_numeric_page() {
        let target =
            format!("https://www.tiktok.com/@some.cats_1/video/e1abc?share_item_id={ID}&u_code=x");
        let f = Fake::new(&[
            (200, &target, "<html>no video here</html>"),
            (200, "", PAGE),
            (200, "", COMMENTS),
        ]);
        let v = fetch(&f, &link("https://vm.tiktok.com/ZMabc/"))
            .await
            .unwrap();
        assert_eq!(v.media_id.as_deref(), Some(ID));
        assert_eq!(
            f.seen.lock().unwrap()[1],
            format!("https://www.tiktok.com/@some.cats_1/video/{ID}")
        );
    }

    #[tokio::test]
    async fn photo_links_are_refused_without_a_request() {
        let f = Fake::new(&[]);
        assert_eq!(
            fetch(&f, &link("https://www.tiktok.com/@a/photo/1"))
                .await
                .unwrap_err(),
            ReelError::Unsupported
        );
    }

    /// `cargo test -p insider-core live_tiktok -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "hits the network"]
    async fn live_tiktok() {
        use super::super::chain::ReqwestFetcher;
        let url = "https://www.tiktok.com/@void_cats_official/video/7399372831835950366";
        let f = ReqwestFetcher::new().unwrap();
        let v = fetch(&f, &link(url)).await.unwrap();
        println!(
            "author={:?} comments={}/{:?} next={:?} headers={:?}",
            v.author,
            v.comments.len(),
            v.comment_count,
            v.comments_cursor,
            v.video_headers.keys()
        );
        assert!(!v.comments.is_empty());
        // Exactly the headers the player gets, on a client without the page's cookies.
        let bare = reqwest::Client::builder()
            .tls_backend_preconfigured(super::super::chain::tls_config().unwrap())
            .build()
            .unwrap();
        let mut req = bare.get(&v.video_url).header("Range", "bytes=0-99");
        for (k, val) in &v.video_headers {
            req = req.header(k, val);
        }
        assert_eq!(req.send().await.unwrap().status().as_u16(), 206);
        // Comments must also load on a fresh client (the "Load more" path).
        let fresh = ReqwestFetcher::new().unwrap();
        let page = fetch_comments(&fresh, v.media_id.as_deref().unwrap(), "0")
            .await
            .unwrap();
        assert!(!page.comments.is_empty());
    }
}
