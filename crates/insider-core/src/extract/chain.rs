//! Extractor chain: try each strategy in order, fall back on failure.

use super::embed::{EmbedError, parse_embed};
use super::og::{OgError, parse_og};
use super::page::parse_page;
use crate::{ReelError, ReelInfo};
use std::time::Duration;

/// One unauthenticated extraction strategy (see docs/EXTRACTION.md).
pub(crate) trait Extractor: Send + Sync {
    fn name(&self) -> &'static str;
    fn url(&self, shortcode: &str) -> String;
    fn user_agent(&self) -> &'static str;
    fn parse(&self, body: &str, shortcode: &str) -> Result<ReelInfo, ReelError>;
}

pub(crate) struct EmbedExtractor;
pub(crate) struct OgExtractor;

/// Reel page fetched as a desktop browser; embeds media JSON (verified live).
pub(crate) struct PageExtractor;

impl Extractor for PageExtractor {
    fn name(&self) -> &'static str {
        "page"
    }
    fn url(&self, shortcode: &str) -> String {
        format!("https://www.instagram.com/reel/{shortcode}/")
    }
    fn user_agent(&self) -> &'static str {
        DESKTOP_UA
    }
    fn parse(&self, body: &str, shortcode: &str) -> Result<ReelInfo, ReelError> {
        parse_page(body, shortcode).map_err(|_| {
            if body.contains(ERROR_ROUTE) {
                ReelError::NotFound
            } else {
                ReelError::ParseFailed
            }
        })
    }
}

/// Instagram answers HTTP 200 for a post it will not show (removed, wrong code, or a
/// redirect to the author's profile) and renders its error page. This marks that page.
const ERROR_ROUTE: &str = r#""canonicalRouteName":"comet.igweb.PolarisErrorRoute""#;

pub(crate) const DESKTOP_UA: &str =
    "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";

impl Extractor for EmbedExtractor {
    fn name(&self) -> &'static str {
        "embed"
    }
    fn url(&self, shortcode: &str) -> String {
        format!("https://www.instagram.com/reel/{shortcode}/embed/captioned/")
    }
    fn user_agent(&self) -> &'static str {
        BROWSER_UA
    }
    fn parse(&self, body: &str, shortcode: &str) -> Result<ReelInfo, ReelError> {
        parse_embed(body, shortcode).map_err(|e| match e {
            EmbedError::LoginRequired => ReelError::LoginRequired,
            EmbedError::NotVideo | EmbedError::Malformed => ReelError::ParseFailed,
        })
    }
}

impl Extractor for OgExtractor {
    fn name(&self) -> &'static str {
        "og"
    }
    fn url(&self, shortcode: &str) -> String {
        format!("https://www.instagram.com/reel/{shortcode}/")
    }
    fn user_agent(&self) -> &'static str {
        // Link-preview crawler UA: Instagram serves og:* tags to these.
        "facebookexternalhit/1.1 (+http://www.facebook.com/externalhit_uagent.php)"
    }
    fn parse(&self, body: &str, shortcode: &str) -> Result<ReelInfo, ReelError> {
        parse_og(body, shortcode).map_err(|e| match e {
            OgError::LoginRequired => ReelError::LoginRequired,
            OgError::NoVideo | OgError::Malformed => ReelError::ParseFailed,
        })
    }
}

const BROWSER_UA: &str = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 \
(KHTML, like Gecko) Chrome/126.0.0.0 Mobile Safari/537.36";

pub(crate) struct HttpResponse {
    pub status: u16,
    /// URL after redirects (login walls redirect to /accounts/login).
    pub final_url: String,
    pub body: String,
}

/// Fetch abstraction so the chain can be tested with fake responses.
pub(crate) trait Fetcher {
    async fn get(&self, url: &str, user_agent: &str) -> Result<HttpResponse, ReelError>;

    /// POST of a urlencoded form with extra headers (comment pagination).
    async fn post_form(
        &self,
        url: &str,
        user_agent: &str,
        headers: &[(&str, &str)],
        body: String,
    ) -> Result<HttpResponse, ReelError>;

    /// Value of a cookie this fetcher would send to `url` (none by default).
    fn cookie(&self, _url: &str, _name: &str) -> Option<String> {
        None
    }
}

/// Maps a non-success HTTP status to an error.
pub(crate) fn status_error(status: u16) -> Option<ReelError> {
    match status {
        200..=299 => None,
        404 => Some(ReelError::NotFound),
        401 | 403 => Some(ReelError::LoginRequired),
        429 => Some(ReelError::RateLimited),
        other => Some(ReelError::Network {
            detail: format!("HTTP {other}"),
        }),
    }
}

/// Default chain, in priority order.
pub(crate) fn default_chain() -> Vec<Box<dyn Extractor>> {
    vec![
        Box::new(PageExtractor),
        Box::new(EmbedExtractor),
        Box::new(OgExtractor),
    ]
}

/// Runs extractors in order; the first success wins. If all fail, returns the
/// most specific error (LoginRequired > RateLimited > NotFound > Network > ParseFailed).
#[cfg(test)]
pub(crate) async fn run_chain<F: Fetcher>(
    extractors: &[Box<dyn Extractor>],
    fetcher: &F,
    shortcode: &str,
) -> Result<ReelInfo, ReelError> {
    run_chain_traced(extractors, fetcher, shortcode)
        .await
        .map_err(|(e, _)| e)
}

/// Like [`run_chain`], but on failure also returns a one-line summary of what each
/// extractor saw (HTTP status, redirect target, error), for diagnosing device-specific
/// failures such as login walls. The summary is `None` when Instagram showed its error
/// page: that is a definitive `NotFound`, whatever the fallbacks saw.
pub(crate) async fn run_chain_traced<F: Fetcher>(
    extractors: &[Box<dyn Extractor>],
    fetcher: &F,
    shortcode: &str,
) -> Result<ReelInfo, (ReelError, Option<String>)> {
    let mut best: Option<ReelError> = None;
    let mut trace: Vec<String> = Vec::new();
    let mut unavailable = false;
    for ex in extractors {
        tracing::debug!(extractor = ex.name(), "trying extractor");
        let mut seen = String::new();
        let result = match fetcher.get(&ex.url(shortcode), ex.user_agent()).await {
            // Instagram answers rate-limited clients with 429 *and* a login redirect:
            // report the rate limit, not a (false) private reel.
            Ok(resp) if resp.status != 429 && resp.final_url.contains("/accounts/login") => {
                seen = format!(
                    "HTTP {} redirected to {}",
                    resp.status,
                    strip_query(&resp.final_url)
                );
                Err(ReelError::LoginRequired)
            }
            Ok(resp) => {
                seen = format!("HTTP {}", resp.status);
                match status_error(resp.status) {
                    Some(e) => Err(e),
                    // `parse` says `NotFound` only for the error page; a 404 status
                    // is handled above and stays an ordinary, traced failure.
                    None => ex
                        .parse(&resp.body, shortcode)
                        .inspect_err(|e| unavailable |= *e == ReelError::NotFound),
                }
            }
            Err(e) => Err(e),
        };
        match result {
            Ok(info) => return Ok(info),
            Err(e) => {
                trace.push(format!(
                    "{}: {}{e}",
                    ex.name(),
                    if seen.is_empty() {
                        String::new()
                    } else {
                        format!("{seen}, ")
                    }
                ));
                tracing::warn!(extractor = ex.name(), "{}", trace.last().unwrap());
                if best
                    .as_ref()
                    .is_none_or(|b| e.specificity() > b.specificity())
                {
                    best = Some(e);
                }
            }
        }
    }
    if unavailable {
        return Err((ReelError::NotFound, None));
    }
    Err((
        best.unwrap_or(ReelError::ParseFailed),
        Some(trace.join("; ")),
    ))
}

/// Drops the query string and fragment (may carry tokens) from a URL for display.
fn strip_query(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

/// TLS with bundled roots and HTTP/2 offered, as used by every request.
pub(crate) fn tls_config() -> Result<rustls::ClientConfig, ReelError> {
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let mut tls = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| ReelError::Network {
        detail: e.to_string(),
    })?
    .with_root_certificates(roots)
    .with_no_client_auth();
    // Offer h2 like a browser: Instagram answers HTTP/1.1-only clients differently (429 + login redirect on some networks).
    tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(tls)
}

pub(crate) struct ReqwestFetcher {
    client: reqwest::Client,
    jar: std::sync::Arc<reqwest::cookie::Jar>,
}

impl ReqwestFetcher {
    pub(crate) fn new() -> Result<Self, ReelError> {
        let tls = tls_config()?;
        let jar = std::sync::Arc::new(reqwest::cookie::Jar::default());
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::limited(5))
            .gzip(true)
            // Keep the anonymous cookies (csrftoken) Instagram sets on a first visit.
            .cookie_provider(jar.clone())
            .build()
            .map_err(|e| ReelError::Network {
                detail: e.to_string(),
            })?;
        Ok(Self { client, jar })
    }
}

impl ReqwestFetcher {
    /// The configured HTTP client, for file downloads.
    pub(crate) fn client(&self) -> &reqwest::Client {
        &self.client
    }

    /// Visits the home page once so Instagram sets its anonymous cookies (csrftoken),
    /// as a browser would before opening a reel. Cookie-less clients get 429 + login
    /// redirects on some networks. Best effort: failures are ignored.
    pub(crate) async fn warm_up(&self) {
        let r = self.get("https://www.instagram.com/", DESKTOP_UA).await;
        tracing::debug!(status = ?r.map(|r| r.status), "cookie warm-up");
    }
}

impl super::verify::RangeFetcher for ReqwestFetcher {
    async fn get_range(&self, url: &str, start: u64, len: u64) -> Result<Vec<u8>, ReelError> {
        let net = |e: reqwest::Error| ReelError::Network {
            detail: e.to_string(),
        };
        let resp = self
            .client
            .get(url)
            .header(
                reqwest::header::RANGE,
                format!("bytes={start}-{}", start + len - 1),
            )
            .send()
            .await
            .map_err(net)?;
        if let Some(e) = status_error(resp.status().as_u16()) {
            return Err(e);
        }
        // A server ignoring Range answers 200 with the whole file: read only a prefix.
        let mut body = Vec::new();
        let mut resp = resp;
        while let Some(chunk) = resp.chunk().await.map_err(net)? {
            body.extend_from_slice(&chunk);
            if body.len() as u64 >= len {
                body.truncate(len as usize);
                break;
            }
        }
        Ok(body)
    }
}

impl Fetcher for ReqwestFetcher {
    fn cookie(&self, url: &str, name: &str) -> Option<String> {
        use reqwest::cookie::CookieStore;
        let url = reqwest::Url::parse(url).ok()?;
        let header = self.jar.cookies(&url)?;
        header.to_str().ok()?.split("; ").find_map(|kv| {
            kv.split_once('=')
                .filter(|(k, _)| *k == name)
                .map(|(_, v)| v.to_string())
        })
    }

    async fn post_form(
        &self,
        url: &str,
        user_agent: &str,
        headers: &[(&str, &str)],
        body: String,
    ) -> Result<HttpResponse, ReelError> {
        let net = |e: reqwest::Error| ReelError::Network {
            detail: e.to_string(),
        };
        let mut req = self
            .client
            .post(url)
            .header(reqwest::header::USER_AGENT, user_agent)
            .header(reqwest::header::ACCEPT, "*/*")
            .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.5")
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .header("Sec-Fetch-Dest", "empty")
            .header("Sec-Fetch-Mode", "cors")
            .header("Sec-Fetch-Site", "same-origin");
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let resp = req.body(body).send().await.map_err(net)?;
        let status = resp.status().as_u16();
        let final_url = resp.url().to_string();
        let body = if status_error(status).is_some() {
            String::new()
        } else {
            resp.text().await.map_err(net)?
        };
        tracing::debug!(
            status,
            %final_url,
            body_len = body.len(),
            "POST finished"
        );
        Ok(HttpResponse {
            status,
            final_url,
            body,
        })
    }

    async fn get(&self, url: &str, user_agent: &str) -> Result<HttpResponse, ReelError> {
        let net = |e: reqwest::Error| ReelError::Network {
            detail: e.to_string(),
        };
        let resp = self
            .client
            .get(url)
            .header(reqwest::header::USER_AGENT, user_agent)
            .header(
                reqwest::header::ACCEPT,
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            .header(reqwest::header::ACCEPT_LANGUAGE, "en-US,en;q=0.5")
            // Browser-like navigation headers: without them Instagram serves a
            // data-less shell.
            .header("Upgrade-Insecure-Requests", "1")
            .header("Sec-Fetch-Dest", "document")
            .header("Sec-Fetch-Mode", "navigate")
            .header("Sec-Fetch-Site", "none")
            .header("Sec-Fetch-User", "?1")
            .send()
            .await
            .map_err(net)?;
        let status = resp.status().as_u16();
        let final_url = resp.url().to_string();
        // Skip reading bodies of error responses.
        let body = if status_error(status).is_some() {
            String::new()
        } else {
            resp.text().await.map_err(net)?
        };
        Ok(HttpResponse {
            status,
            final_url,
            body,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Fake fetcher keyed by user agent (each extractor has its own).
    struct Fake(HashMap<&'static str, Result<(u16, &'static str), ReelError>>);

    impl Fetcher for Fake {
        async fn post_form(
            &self,
            _: &str,
            _: &str,
            _: &[(&str, &str)],
            _: String,
        ) -> Result<HttpResponse, ReelError> {
            unreachable!("not used in these tests")
        }
        async fn get(&self, _url: &str, ua: &str) -> Result<HttpResponse, ReelError> {
            match self.0.get(ua).expect("unexpected ua") {
                Ok((status, body)) => Ok(HttpResponse {
                    status: *status,
                    final_url: String::new(),
                    body: (*body).into(),
                }),
                Err(e) => Err(e.clone()),
            }
        }
    }

    struct Stub {
        ua: &'static str,
        ok: bool,
    }
    impl Extractor for Stub {
        fn name(&self) -> &'static str {
            self.ua
        }
        fn url(&self, s: &str) -> String {
            format!("https://x/{s}")
        }
        fn user_agent(&self) -> &'static str {
            self.ua
        }
        fn parse(&self, body: &str, shortcode: &str) -> Result<ReelInfo, ReelError> {
            if self.ok && body == "good" {
                Ok(ReelInfo {
                    shortcode: shortcode.into(),
                    url: String::new(),
                    video_url: format!("v-{}", self.ua),
                    video_headers: Default::default(),
                    thumbnail_url: None,
                    caption: None,
                    author: None,
                    duration_ms: None,
                    comment_count: None,
                    comments: vec![],
                    music: None,
                    media_id: None,
                    comments_cursor: None,
                    slides: Vec::new(),
                })
            } else {
                Err(ReelError::ParseFailed)
            }
        }
    }

    fn chain() -> Vec<Box<dyn Extractor>> {
        vec![
            Box::new(Stub { ua: "a", ok: true }),
            Box::new(Stub { ua: "b", ok: true }),
        ]
    }

    fn fake(
        a: Result<(u16, &'static str), ReelError>,
        b: Result<(u16, &'static str), ReelError>,
    ) -> Fake {
        Fake(HashMap::from([("a", a), ("b", b)]))
    }

    #[tokio::test]
    async fn first_success_wins() {
        let f = fake(Ok((200, "good")), Ok((200, "good")));
        let r = run_chain(&chain(), &f, "C").await.unwrap();
        assert_eq!(r.video_url, "v-a");
    }

    #[tokio::test]
    async fn falls_back_to_second() {
        let f = fake(Ok((200, "junk")), Ok((200, "good")));
        assert_eq!(run_chain(&chain(), &f, "C").await.unwrap().video_url, "v-b");
        let f = fake(Ok((429, "")), Ok((200, "good")));
        assert_eq!(run_chain(&chain(), &f, "C").await.unwrap().video_url, "v-b");
    }

    #[tokio::test]
    async fn trace_lists_each_extractor() {
        let f = fake(Ok((403, "")), Ok((200, "junk")));
        let (err, trace) = run_chain_traced(&chain(), &f, "C").await.unwrap_err();
        assert_eq!(err, ReelError::LoginRequired);
        let trace = trace.unwrap();
        assert!(trace.contains("HTTP 403"), "{trace}");
        assert!(trace.contains("HTTP 200"), "{trace}");
        assert_eq!(trace.matches("; ").count(), 1, "{trace}");
    }

    #[tokio::test]
    async fn rate_limit_with_login_redirect_is_rate_limited() {
        struct R;
        impl Fetcher for R {
            async fn post_form(
                &self,
                _: &str,
                _: &str,
                _: &[(&str, &str)],
                _: String,
            ) -> Result<HttpResponse, ReelError> {
                unreachable!("not used in these tests")
            }
            async fn get(&self, _: &str, _: &str) -> Result<HttpResponse, ReelError> {
                Ok(HttpResponse {
                    status: 429,
                    final_url: "https://www.instagram.com/accounts/login/".into(),
                    body: String::new(),
                })
            }
        }
        assert_eq!(
            run_chain(&chain(), &R, "C").await.unwrap_err(),
            ReelError::RateLimited
        );
    }

    #[test]
    fn strip_query_drops_tokens() {
        assert_eq!(
            strip_query("https://i.com/accounts/login/?next=%2Freel%2FX#a"),
            "https://i.com/accounts/login/"
        );
    }

    #[tokio::test]
    async fn status_mapping() {
        for (status, want) in [
            (404, ReelError::NotFound),
            (401, ReelError::LoginRequired),
            (403, ReelError::LoginRequired),
            (429, ReelError::RateLimited),
        ] {
            let f = fake(Ok((status, "")), Ok((status, "")));
            assert_eq!(run_chain(&chain(), &f, "C").await.unwrap_err(), want);
        }
        let f = fake(Ok((500, "")), Ok((500, "")));
        assert!(matches!(
            run_chain(&chain(), &f, "C").await.unwrap_err(),
            ReelError::Network { .. }
        ));
    }

    #[tokio::test]
    async fn most_specific_error_wins() {
        let net = || ReelError::Network { detail: "x".into() };
        let cases = [
            (Ok((200, "junk")), Ok((403, "")), ReelError::LoginRequired),
            (Ok((403, "")), Ok((429, "")), ReelError::LoginRequired),
            (Ok((429, "")), Ok((404, "")), ReelError::RateLimited),
            (Ok((404, "")), Err(net()), ReelError::NotFound),
            (Err(net()), Ok((200, "junk")), net()),
            (Ok((200, "junk")), Ok((200, "junk")), ReelError::ParseFailed),
        ];
        for (a, b, want) in cases {
            let f = fake(a, b);
            assert_eq!(run_chain(&chain(), &f, "C").await.unwrap_err(), want);
        }
    }

    #[test]
    fn error_page_means_not_available() {
        let parse = |body: &str| PageExtractor.parse(body, "C").unwrap_err();
        let page = r#"{"canonicalRouteName":"comet.igweb.PolarisErrorRoute"}"#;
        assert_eq!(parse(page), ReelError::NotFound);
        let post = r#"{"canonicalRouteName":"comet.igweb.PolarisLoggedOutDesktopWWWPostRoute"}"#;
        assert_eq!(parse(post), ReelError::ParseFailed);
    }

    #[tokio::test]
    async fn only_the_error_page_is_a_definitive_not_found() {
        let error_page = r#"{"canonicalRouteName":"comet.igweb.PolarisErrorRoute"}"#;
        let answer = |page, other: (u16, &'static str)| {
            Fake(HashMap::from([
                (PageExtractor.user_agent(), Ok(page)),
                (EmbedExtractor.user_agent(), Ok(other)),
                (OgExtractor.user_agent(), Ok(other)),
            ]))
        };
        // A fallback asking to log in does not override the error page.
        let f = answer((200, error_page), (401, ""));
        let got = run_chain_traced(&default_chain(), &f, "C").await;
        assert_eq!(got.unwrap_err(), (ReelError::NotFound, None));
        // A fallback's 404 alone keeps the trace.
        let f = answer((200, "junk"), (404, ""));
        let (e, trace) = run_chain_traced(&default_chain(), &f, "C")
            .await
            .unwrap_err();
        assert_eq!(e, ReelError::NotFound);
        assert!(trace.is_some());
    }

    #[tokio::test]
    async fn login_redirect_maps_to_login_required() {
        struct Redirect;
        impl Fetcher for Redirect {
            async fn post_form(
                &self,
                _: &str,
                _: &str,
                _: &[(&str, &str)],
                _: String,
            ) -> Result<HttpResponse, ReelError> {
                unreachable!("not used in these tests")
            }
            async fn get(&self, _: &str, _: &str) -> Result<HttpResponse, ReelError> {
                Ok(HttpResponse {
                    status: 200,
                    final_url: "https://www.instagram.com/accounts/login/?next=/reel/C/".into(),
                    body: "good".into(),
                })
            }
        }
        assert_eq!(
            run_chain(&chain(), &Redirect, "C").await.unwrap_err(),
            ReelError::LoginRequired
        );
    }

    #[tokio::test]
    async fn empty_chain_fails() {
        let f = fake(Ok((200, "")), Ok((200, "")));
        assert_eq!(
            run_chain(&[], &f, "C").await.unwrap_err(),
            ReelError::ParseFailed
        );
    }

    #[test]
    fn extractor_urls() {
        assert_eq!(
            EmbedExtractor.url("ABC"),
            "https://www.instagram.com/reel/ABC/embed/captioned/"
        );
        assert_eq!(
            OgExtractor.url("ABC"),
            "https://www.instagram.com/reel/ABC/"
        );
    }

    /// Live network check; run with `cargo test -- --ignored`. May fail when
    /// Instagram blocks or changes its markup (and the parsers are placeholders
    /// until M3 integration), so only the error mapping is asserted.
    #[tokio::test]
    #[ignore]
    async fn live_fetch_smoke() {
        let f = ReqwestFetcher::new().unwrap();
        let r = f
            .get(&OgExtractor.url("C0000000000"), OgExtractor.user_agent())
            .await;
        println!("live result: {:?}", r.map(|r| (r.status, r.body.len())));
    }

    /// Live check of photo posts: every slide loads, and more comments of the first post.
    #[tokio::test]
    #[ignore]
    async fn live_photos() {
        let f = ReqwestFetcher::new().unwrap();
        // Photos only, photos mixed with videos (shown as covers), a single photo.
        for (code, slides) in [("DhP7sh0FpUq", 14), ("DBJj88yP90V", 8), ("DgtcDprF1ep", 1)] {
            let url = format!("https://www.instagram.com/p/{code}/");
            let r = crate::fetch_reel(url.clone()).await.unwrap();
            println!("{code}: {} slides", r.slides.len());
            assert_eq!(r.slides.len(), slides, "{code}");
            for s in &r.slides {
                let resp = f.client().get(s).send().await.unwrap();
                assert!(resp.status().is_success());
                let kind = resp.headers()["content-type"].to_str().unwrap();
                assert!(kind.starts_with("image/"), "{code}: {kind}");
            }
            if code == "DhP7sh0FpUq" {
                let (id, cursor) = (r.media_id.unwrap(), r.comments_cursor.unwrap());
                let more = crate::fetch_more_comments(url, id, cursor).await.unwrap();
                assert!(!more.comments.is_empty());
            }
        }
    }

    /// Live end-to-end check against a public reel (needs network; Instagram may
    /// change its markup or remove the reel): `cargo test -- --ignored live_page`.
    #[tokio::test]
    #[ignore]
    async fn live_page() {
        let f = ReqwestFetcher::new().unwrap();
        let r = run_chain(&default_chain(), &f, "Dgx01AvN394")
            .await
            .unwrap();
        println!("{r:?}");
        assert!(r.video_url.starts_with("https://"));
        // Full path incl. the duration check on the real file.
        let full = crate::fetch_reel("https://www.instagram.com/reel/Dgx01AvN394/?avpt=x".into())
            .await
            .unwrap();
        let actual = super::super::verify::probe_duration_ms(&f, &full.video_url)
            .await
            .unwrap();
        println!(
            "DURATION advertised {:?} ms, file {actual} ms",
            full.duration_ms
        );
        assert!(full.duration_ms.is_some());
    }
}
