//! More comments for a post, loaded the way Instagram's logged-out web page does when
//! you open the full list: a Relay query posted to `/api/graphql`
//! (`PolarisLoggedOutDesktopWWWPostCommentsPaginationQuery`, request and response
//! captured from a desktop browser, see docs/EXTRACTION.md). No login. The `doc_id`
//! changes with Instagram's deployments; expect breakage.

use super::chain::{Fetcher, status_error};
use crate::{CommentPage, ReelError};
use serde_json::Value;

const DOC_ID: &str = "29066632289630283";
const FRIENDLY_NAME: &str = "PolarisLoggedOutDesktopWWWPostCommentsPaginationQuery";
const ENDPOINT: &str = "https://www.instagram.com/api/graphql";
/// Instagram web's own app id (public, in the page's JS config).
const WEB_APP_ID: &str = "936619743392459";
const PAGE_SIZE: u32 = 24;

/// Text after `marker` up to the next `"`.
fn after_marker(html: &str, marker: &str) -> Option<String> {
    let rest = html.split_once(marker)?.1;
    let end = rest.find('"')?;
    (end > 0).then(|| rest[..end].to_string())
}

/// The web app's tokens from the start page, found like instaloader does
/// (`"LSD",[],{..."token":"..."}`; `av` is `"IG_USER_EIMU"`, 0 when logged out).
fn lsd_token(html: &str) -> Option<String> {
    let obj = html.split_once("\"LSD\",[],{")?.1.split_once('}')?.0;
    after_marker(obj, "\"token\":\"")
}

fn csrf_token(html: &str) -> Option<String> {
    after_marker(html, "\"csrf_token\":\"")
}

pub(crate) fn form_body(lsd: &str, media_id: &str, after: &str) -> String {
    let variables = serde_json::json!({
        "after": after,
        "first": PAGE_SIZE,
        "media_id": media_id,
    })
    .to_string();
    url::form_urlencoded::Serializer::new(String::new())
        .append_pair("av", "0")
        .append_pair("__d", "www")
        .append_pair("__user", "0")
        .append_pair("__a", "1")
        .append_pair("__comet_req", "7")
        .append_pair("lsd", lsd)
        .append_pair("__crn", "comet.igweb.PolarisLoggedOutDesktopWWWPostRoute")
        .append_pair("fb_api_caller_class", "RelayModern")
        .append_pair("fb_api_req_friendly_name", FRIENDLY_NAME)
        .append_pair("server_timestamps", "true")
        .append_pair("variables", &variables)
        .append_pair("doc_id", DOC_ID)
        .finish()
}

/// Parses the response body of the pagination query.
pub(crate) fn parse_response(body: &str) -> Result<CommentPage, ReelError> {
    // Instagram sometimes prefixes JSON with `for (;;);`.
    let body = body.trim_start().trim_start_matches("for (;;);");
    let doc: Value = serde_json::from_str(body).map_err(|_| ReelError::ParseFailed)?;
    let Some(conn) = doc.pointer("/data/xig_polaris_media/comments_connection") else {
        return Err(error_body(&doc).unwrap_or(ReelError::ParseFailed));
    };
    Ok(super::page::parse_connection(conn))
}

/// Loads the comment page that starts at `after`. Like instaloader's web-api GraphQL
/// call, it first loads the Instagram start page in the same session (the same
/// client keeps the cookies), so the `lsd` and CSRF tokens belong to the cookies used
/// for the POST. The post URL is only the Referer.
pub(crate) async fn fetch_page<F: Fetcher>(
    f: &F,
    shortcode: &str,
    media_id: &str,
    after: &str,
) -> Result<CommentPage, ReelError> {
    let page_url = format!("https://www.instagram.com/p/{shortcode}/");
    let page = f
        .get("https://www.instagram.com/", super::chain::DESKTOP_UA)
        .await?;
    if let Some(e) = status_error(page.status) {
        return Err(e);
    }
    if page.final_url.contains("/accounts/login") {
        return Err(ReelError::LoginRequired);
    }
    let lsd = lsd_token(&page.body).ok_or(ReelError::ParseFailed)?;
    // The cookie is what Instagram checks the header against; the page copy is a fallback.
    let csrf = f
        .cookie("https://www.instagram.com/", "csrftoken")
        .or_else(|| csrf_token(&page.body))
        .unwrap_or_else(|| {
            tracing::warn!("no csrf token in the cookies or the start page; sending an empty one");
            String::new()
        });
    let headers = [
        ("X-IG-App-ID", WEB_APP_ID),
        ("X-FB-LSD", lsd.as_str()),
        ("X-CSRFToken", csrf.as_str()),
        ("Origin", "https://www.instagram.com"),
        ("Referer", page_url.as_str()),
    ];
    let resp = f
        .post_form(
            ENDPOINT,
            super::chain::DESKTOP_UA,
            &headers,
            form_body(&lsd, media_id, after),
        )
        .await?;
    if let Some(e) = status_error(resp.status) {
        return Err(e);
    }
    if resp.final_url.contains("/accounts/login") {
        return Err(ReelError::LoginRequired);
    }
    parse_response(&resp.body)
}

/// A 200 answer that carries an error instead of data: login walls and throttling.
/// Only Instagram's own codes count (`require_login`, `login_required`, the "Please
/// wait a few minutes" notice); anything else stays a parse failure so a changed
/// query is not mistaken for a login wall or a rate limit.
fn error_body(doc: &Value) -> Option<ReelError> {
    let field = |k: &str| doc.get(k).and_then(Value::as_str).unwrap_or("");
    let codes = [field("message"), field("error_type"), field("error")];
    if doc.get("require_login").and_then(Value::as_bool) == Some(true)
        || codes.contains(&"login_required")
    {
        Some(ReelError::LoginRequired)
    } else if codes.contains(&"rate_limit_error")
        || codes
            .iter()
            .any(|c| c.starts_with("Please wait a few minutes"))
    {
        Some(ReelError::RateLimited)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::chain::HttpResponse;
    use std::sync::Mutex;

    // Same shape as a captured response, with invented data.
    const RESPONSE: &str = r#"{"data":{"xig_polaris_media":{"__typename":"XIGPolarisCarouselMedia","comments_connection":{"edges":[
      {"node":{"pk":"1","created_at":1789661804,"user":{"username":"first_fan","pk":"2","is_verified":true},"child_comment_count":null,"text":"Carousels always do really well 🙌","giphy_media_info":null,"parent_comment_id":null,"comment_like_count":3,"id":"1","__typename":"XIGComment"},"cursor":null},
      {"node":{"pk":"3","created_at":1789661549,"user":{"username":"second_fan","pk":"4"},"text":"❤️","comment_like_count":0,"id":"3"},"cursor":null}
    ],"geoblocked_comment_notices":[],"page_info":{"end_cursor":"{\"is_server_cursor_inverse\":true,\"server_cursor\":\"abc\"}","has_next_page":true}},"id":"POLARIS_1"}},"extensions":{"is_final":true}}"#;

    #[test]
    fn parses_pagination_response() {
        let p = parse_response(RESPONSE).unwrap();
        assert_eq!(p.comments.len(), 2);
        assert_eq!(p.comments[0].author.as_deref(), Some("first_fan"));
        assert_eq!(p.comments[0].like_count, 3);
        assert_eq!(p.comments[1].text, "\u{2764}\u{fe0f}");
        assert_eq!(
            p.next_cursor.as_deref(),
            Some("{\"is_server_cursor_inverse\":true,\"server_cursor\":\"abc\"}")
        );
    }

    #[test]
    fn last_page_has_no_cursor() {
        let last = RESPONSE.replace("\"has_next_page\":true", "\"has_next_page\":false");
        assert_eq!(parse_response(&last).unwrap().next_cursor, None);
        assert_eq!(
            parse_response(&format!("for (;;);{last}"))
                .unwrap()
                .comments
                .len(),
            2
        );
    }

    #[test]
    fn error_bodies_are_parse_failures() {
        for body in [
            "",
            "<html>",
            "{\"errors\":[{\"message\":\"x\"}]}",
            "{\"data\":null}",
        ] {
            assert_eq!(parse_response(body).unwrap_err(), ReelError::ParseFailed);
        }
    }

    #[test]
    fn unrelated_words_are_not_mistaken_for_errors() {
        assert_eq!(
            parse_response("{\"message\":\"Could not generate a moderate separate await\"}")
                .unwrap_err(),
            ReelError::ParseFailed
        );
        // Free text inside a generic error is not a login or rate-limit signal.
        assert_eq!(
            parse_response("{\"errors\":[{\"message\":\"Too many arguments, please log in\"}]}")
                .unwrap_err(),
            ReelError::ParseFailed
        );
    }

    #[test]
    fn error_bodies_map_to_specific_errors() {
        assert_eq!(
            parse_response("{\"message\":\"Please wait a few minutes before you try again.\",\"status\":\"fail\"}")
                .unwrap_err(),
            ReelError::RateLimited
        );
        assert_eq!(
            parse_response("{\"message\":\"login_required\",\"require_login\":true}").unwrap_err(),
            ReelError::LoginRequired
        );
    }

    #[test]
    fn form_carries_query_cursor_and_media() {
        let b = form_body("TOK", "123", "{\"c\":1}");
        let pairs: std::collections::HashMap<_, _> = url::form_urlencoded::parse(b.as_bytes())
            .into_owned()
            .collect();
        assert_eq!(pairs["doc_id"], DOC_ID);
        assert_eq!(pairs["lsd"], "TOK");
        assert_eq!(pairs["fb_api_req_friendly_name"], FRIENDLY_NAME);
        let vars: Value = serde_json::from_str(&pairs["variables"]).unwrap();
        assert_eq!(vars["after"], "{\"c\":1}");
        assert_eq!(vars["media_id"], "123");
        assert_eq!(vars["first"], 24);
    }

    type Posted = (String, Vec<(String, String)>, String);

    struct Fake {
        page: &'static str,
        post_status: u16,
        posted: Mutex<Vec<Posted>>,
    }

    impl Fetcher for Fake {
        async fn get(&self, _url: &str, _ua: &str) -> Result<HttpResponse, ReelError> {
            Ok(HttpResponse {
                status: 200,
                final_url: "https://www.instagram.com/p/X/".into(),
                body: self.page.into(),
            })
        }
        async fn post_form(
            &self,
            url: &str,
            _ua: &str,
            headers: &[(&str, &str)],
            body: String,
        ) -> Result<HttpResponse, ReelError> {
            self.posted.lock().unwrap().push((
                url.into(),
                headers
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                body,
            ));
            Ok(HttpResponse {
                status: self.post_status,
                final_url: url.into(),
                body: if self.post_status == 200 {
                    RESPONSE.into()
                } else {
                    String::new()
                },
            })
        }
    }

    const PAGE: &str =
        r#"<script>{"csrf_token":"CSRF1","x":1}</script>["LSD",[],{"token":"LSD1"}]"#;

    #[tokio::test]
    async fn fetches_a_page_with_page_tokens() {
        let f = Fake {
            page: PAGE,
            post_status: 200,
            posted: Mutex::default(),
        };
        let p = fetch_page(&f, "X", "55", "cur").await.unwrap();
        assert_eq!(p.comments.len(), 2);
        let posted = f.posted.lock().unwrap();
        let (url, headers, body) = &posted[0];
        assert_eq!(url, ENDPOINT);
        assert!(headers.contains(&("X-FB-LSD".into(), "LSD1".into())));
        assert!(headers.contains(&("X-CSRFToken".into(), "CSRF1".into())));
        assert!(body.contains("lsd=LSD1"));
    }

    #[tokio::test]
    async fn maps_errors() {
        let blocked = Fake {
            page: PAGE,
            post_status: 403,
            posted: Mutex::default(),
        };
        assert_eq!(
            fetch_page(&blocked, "X", "1", "c").await.unwrap_err(),
            ReelError::LoginRequired
        );
        let shell = Fake {
            page: "<html></html>",
            post_status: 200,
            posted: Mutex::default(),
        };
        assert_eq!(
            fetch_page(&shell, "X", "1", "c").await.unwrap_err(),
            ReelError::ParseFailed
        );
    }

    /// Live check (needs network; Instagram may change the query): loads a post with
    /// many comments, then its next page. Run it yourself:
    /// `cargo test -p insider-core live_more_comments -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn live_more_comments() {
        let first = crate::fetch_reel("https://www.instagram.com/reel/DhGBGtfwfwv/".into())
            .await
            .unwrap();
        let (media_id, cursor) = (first.media_id.unwrap(), first.comments_cursor.unwrap());
        let more = crate::fetch_more_comments(
            "https://www.instagram.com/reel/DhGBGtfwfwv/".into(),
            media_id,
            cursor,
        )
        .await
        .unwrap();
        println!(
            "first {} + next {} (more: {})",
            first.comments.len(),
            more.comments.len(),
            more.next_cursor.is_some()
        );
        // A repeat of the first page must not count as loading more.
        assert!(
            more.comments
                .iter()
                .any(|m| first.comments.iter().all(|f| f.id != m.id))
        );
    }
}
