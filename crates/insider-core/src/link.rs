//! Recognizes reel and video links and rebuilds their canonical form.

use crate::ReelError;

const TIKTOK_ID_MAX: usize = 25;

/// A supported link, with everything except what identifies the post dropped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Link {
    Instagram {
        code: String,
    },
    TikTok {
        user: String,
        id: String,
    },
    /// A `/photo/` post (slideshow): recognized only to give a clear error.
    TikTokPhoto {
        user: String,
        id: String,
    },
    /// A share link (`vm.`, `vt.`, `/t/`); only a request tells which video it is.
    TikTokShort {
        url: String,
    },
}

impl Link {
    pub(crate) fn parse(input: &str) -> Result<Self, ReelError> {
        let url = url::Url::parse(input.trim()).map_err(|_| ReelError::InvalidUrl)?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(ReelError::InvalidUrl);
        }
        let host = url.host_str().unwrap_or("");
        let is = |domain: &str| {
            host == domain
                || host
                    .strip_suffix(domain)
                    .is_some_and(|sub| sub.ends_with('.'))
        };
        let seg: Vec<&str> = url.path_segments().ok_or(ReelError::InvalidUrl)?.collect();
        let link = if is("instagram.com") {
            instagram(&seg)
        } else if is("tiktok.com") {
            // The one query value that is read: some share links name the video only there.
            let share_item_id = url
                .query_pairs()
                .find(|(k, _)| k == "share_item_id")
                .map(|(_, v)| v.into_owned());
            tiktok(host, &seg, share_item_id.as_deref())
        } else {
            None
        };
        link.ok_or(ReelError::InvalidUrl)
    }

    /// The canonical HTTPS link: no query string, fragment or tracking parameters.
    pub(crate) fn canonical(&self) -> String {
        match self {
            Self::Instagram { code } => format!("https://www.instagram.com/reel/{code}/"),
            Self::TikTok { user, id } => format!("https://www.tiktok.com/@{user}/video/{id}"),
            Self::TikTokPhoto { user, id } => format!("https://www.tiktok.com/@{user}/photo/{id}"),
            Self::TikTokShort { url } => url.clone(),
        }
    }

    /// The key a post is stored under. Instagram keys are the bare shortcode; TikTok keys
    /// carry a `tt:` prefix, which a shortcode cannot contain. Short links have none.
    pub(crate) fn key(&self) -> Option<String> {
        match self {
            Self::Instagram { code } => Some(code.clone()),
            Self::TikTok { id, .. } | Self::TikTokPhoto { id, .. } => Some(tiktok_key(id)),
            Self::TikTokShort { .. } => None,
        }
    }
}

pub(crate) fn tiktok_key(id: &str) -> String {
    format!("tt:{id}")
}

fn instagram(seg: &[&str]) -> Option<Link> {
    // `/<kind>/<code>` or the profile-scoped `/<user>/<kind>/<code>`.
    let code = match seg {
        ["reel" | "reels" | "p", code, ..] => code,
        [user, "reel" | "p", code, ..] if !user.is_empty() => code,
        _ => return None,
    };
    let valid = !code.is_empty()
        && code
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    valid.then(|| Link::Instagram {
        code: code.to_string(),
    })
}

/// A numeric TikTok video id.
fn is_tiktok_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= TIKTOK_ID_MAX && id.chars().all(|c| c.is_ascii_digit())
}

fn tiktok(host: &str, seg: &[&str], share_item_id: Option<&str>) -> Option<Link> {
    let is_code = |c: &str| !c.is_empty() && c.chars().all(|c| c.is_ascii_alphanumeric());
    if let "vm.tiktok.com" | "vt.tiktok.com" = host {
        return match seg {
            [code, rest @ ..] if is_code(code) && rest.iter().all(|s| s.is_empty()) => {
                Some(Link::TikTokShort {
                    url: format!("https://{host}/{code}/"),
                })
            }
            _ => None,
        };
    }
    match seg {
        ["t", code, ..] if is_code(code) => Some(Link::TikTokShort {
            url: format!("https://www.tiktok.com/t/{code}/"),
        }),
        [user, kind @ ("video" | "photo"), id, ..] => {
            let user = user.strip_prefix('@')?;
            let user_ok = user
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
            // The path holds the id, or (in links copied from the mobile share page) an
            // encoded form of it that TikTok's desktop page does not accept.
            let id = if is_tiktok_id(id) {
                *id
            } else {
                share_item_id.filter(|s| is_code(id) && is_tiktok_id(s))?
            };
            if !user_ok {
                return None;
            }
            let (user, id) = (user.to_string(), id.to_string());
            Some(if *kind == "video" {
                Link::TikTok { user, id }
            } else {
                Link::TikTokPhoto { user, id }
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canonical(s: &str) -> String {
        Link::parse(s).unwrap().canonical()
    }

    #[test]
    fn tiktok_video_links_lose_tracking() {
        let want = "https://www.tiktok.com/@void_cats_official/video/7399372831835950366";
        for input in [
            want,
            "https://www.tiktok.com/@void_cats_official/video/7399372831835950366?is_from_webapp=1&sender_device=pc",
            "https://tiktok.com/@void_cats_official/video/7399372831835950366/#x",
            "https://m.tiktok.com/@void_cats_official/video/7399372831835950366",
            "http://www.tiktok.com/@void_cats_official/video/7399372831835950366",
        ] {
            assert_eq!(canonical(input), want, "{input}");
        }
        assert_eq!(
            Link::parse(want).unwrap().key().unwrap(),
            "tt:7399372831835950366"
        );
    }

    #[test]
    fn an_encoded_id_is_replaced_by_the_shared_item_id() {
        let input = "https://www.tiktok.com/@_some.one_/video/e1abc09xyz?_r=1&share_item_id=7000000000000000123&u_code=x&utm_source=copy";
        assert_eq!(
            canonical(input),
            "https://www.tiktok.com/@_some.one_/video/7000000000000000123"
        );
        // A numeric id in the path wins over the query.
        assert_eq!(
            canonical("https://www.tiktok.com/@a/video/1?share_item_id=2"),
            "https://www.tiktok.com/@a/video/1"
        );
        for bad in [
            "https://www.tiktok.com/@a/video/e1abc?share_item_id=xyz",
            "https://www.tiktok.com/@a/video/e1abc?share_item_id=",
            "https://www.tiktok.com/@a/video/e1%2Fabc?share_item_id=2",
        ] {
            assert!(Link::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn tiktok_short_links_have_no_key() {
        for (input, want) in [
            (
                "https://vm.tiktok.com/ZMabc123/?x=1",
                "https://vm.tiktok.com/ZMabc123/",
            ),
            (
                "https://vt.tiktok.com/ZSabc123",
                "https://vt.tiktok.com/ZSabc123/",
            ),
            (
                "https://www.tiktok.com/t/ZTabc123/",
                "https://www.tiktok.com/t/ZTabc123/",
            ),
        ] {
            let link = Link::parse(input).unwrap();
            assert_eq!(link.canonical(), want, "{input}");
            assert_eq!(link.key(), None);
        }
    }

    #[test]
    fn photo_posts_are_recognized() {
        assert!(matches!(
            Link::parse("https://www.tiktok.com/@a/photo/123").unwrap(),
            Link::TikTokPhoto { .. }
        ));
    }

    #[test]
    fn rejects_other_links() {
        for input in [
            "https://www.tiktok.com/",
            "https://www.tiktok.com/@someone",
            "https://www.tiktok.com/@someone/video/abc",
            "https://www.tiktok.com/someone/video/123",
            "https://vm.tiktok.com/",
            "https://eviltiktok.com/@a/video/123",
            "https://tiktok.com.evil.com/@a/video/123",
            "https://evilinstagram.com/reel/ABC/",
            "https://www.instagram.com/reel/AB%2FC/",
            "ftp://www.tiktok.com/@a/video/123",
        ] {
            assert!(Link::parse(input).is_err(), "{input}");
        }
    }
}
