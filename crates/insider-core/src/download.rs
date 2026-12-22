//! Downloads a post's video (and thumbnail) into an app directory, for offline playback.
//! The link is resolved right before downloading, because CDN URLs expire.

use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::extract::chain::{DESKTOP_UA, ReqwestFetcher, status_error};
use crate::{ReelError, ReelInfo};

/// Limit for a whole file; a stalled transfer fails much sooner. Below the 10 minutes after
/// which Android stops a background job and would restart it from the beginning.
const TOTAL_TIMEOUT: Duration = Duration::from_secs(9 * 60);
const STALL_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_THUMBNAIL: u64 = 10 * 1024 * 1024;

/// Implemented in Kotlin to show how far a download is.
#[uniffi::export(with_foreign)]
pub trait DownloadProgress: Send + Sync {
    /// Called when the whole percentage changes, if the server announced the size.
    fn on_progress(&self, percent: u8);
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct Download {
    /// The post as resolved for this download.
    pub reel: ReelInfo,
    pub video_path: String,
    /// None when the thumbnail could not be fetched.
    pub thumbnail_path: Option<String>,
}

/// Downloads the video of `url` into `dir`. A failed or cancelled download leaves no file.
#[uniffi::export(async_runtime = "tokio")]
pub async fn download_reel(
    url: String,
    dir: String,
    progress: Arc<dyn DownloadProgress>,
) -> Result<Download, ReelError> {
    let reel = crate::fetch_reel(url).await?;
    if !reel.slides.is_empty() {
        return Err(ReelError::Unsupported);
    }
    let stem = file_stem(&reel.shortcode)?;
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir).map_err(storage)?;
    remove_stale_parts(&dir);
    let fetcher = ReqwestFetcher::new()?;
    let video = dir.join(format!("{stem}.mp4"));
    save_to(
        fetcher.client(),
        &reel.video_url,
        &reel.video_headers,
        &video,
        Kind::Video,
        Some(progress.as_ref()),
    )
    .await?;
    // Removed again if the download is cancelled before it is handed over.
    let handover = Part::new(video.clone());
    let thumbnail = match &reel.thumbnail_url {
        Some(t) => thumbnail(&fetcher, t, &dir, &stem).await.ok(),
        None => None,
    };
    handover.keep();
    Ok(Download {
        reel,
        video_path: path_string(&video),
        thumbnail_path: thumbnail,
    })
}

/// Keeps a saved post's thumbnail in `dir`, since CDN thumbnail links expire.
#[uniffi::export(async_runtime = "tokio")]
pub async fn cache_thumbnail(
    thumbnail_url: String,
    dir: String,
    shortcode: String,
) -> Result<String, ReelError> {
    let stem = file_stem(&shortcode)?;
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir).map_err(storage)?;
    thumbnail(&ReqwestFetcher::new()?, &thumbnail_url, &dir, &stem).await
}

async fn thumbnail(
    fetcher: &ReqwestFetcher,
    url: &str,
    dir: &Path,
    stem: &str,
) -> Result<String, ReelError> {
    let dest = dir.join(format!("{stem}.jpg"));
    save_to(
        fetcher.client(),
        url,
        &HashMap::new(),
        &dest,
        Kind::Image,
        None,
    )
    .await?;
    Ok(path_string(&dest))
}

/// File name for a storage key. Keys come from links, so anything that could leave the
/// directory is refused. A TikTok key gets a `.`, which no Instagram shortcode contains.
fn file_stem(key: &str) -> Result<String, ReelError> {
    let (prefix, id) = match key.strip_prefix("tt:") {
        Some(id) => ("tt.", id),
        None => ("", key),
    };
    let safe = !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if safe {
        Ok(format!("{prefix}{id}"))
    } else {
        Err(ReelError::InvalidUrl)
    }
}

fn path_string(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn storage(e: std::io::Error) -> ReelError {
    ReelError::Storage {
        detail: e.to_string(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Video,
    Image,
}

/// A file that is not finished with: removed on drop (also when the future is dropped)
/// unless it is kept.
struct Part(Option<PathBuf>);

impl Part {
    fn new(path: PathBuf) -> Self {
        Self(Some(path))
    }

    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A temporary name of its own for every write: the same file may be written twice at once.
fn part_path(dest: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut name = dest.as_os_str().to_owned();
    name.push(format!(".{}.part", NEXT.fetch_add(1, Ordering::Relaxed)));
    PathBuf::from(name)
}

/// Deletes partial files that a killed process left behind.
fn remove_stale_parts(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        let stale = path.extension().is_some_and(|e| e == "part")
            && std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > TOTAL_TIMEOUT));
        if stale {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// JPEG, PNG, GIF, WebP or HEIF/AVIF, told by the first bytes.
fn is_image(head: &[u8]) -> bool {
    head.starts_with(&[0xFF, 0xD8, 0xFF])
        || head.starts_with(b"\x89PNG")
        || head.starts_with(b"GIF8")
        || (head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP"))
        || head.get(4..8) == Some(b"ftyp")
}

async fn save_to(
    client: &reqwest::Client,
    url: &str,
    headers: &HashMap<String, String>,
    dest: &Path,
    kind: Kind,
    progress: Option<&dyn DownloadProgress>,
) -> Result<(), ReelError> {
    let net = |e: reqwest::Error| ReelError::Network {
        // The signed CDN URL stays out of messages and logs.
        detail: e.without_url().to_string(),
    };
    let stalled = |_| ReelError::Network {
        detail: "the download stalled".to_string(),
    };
    let mut req = client
        .get(url)
        .header(reqwest::header::USER_AGENT, DESKTOP_UA)
        .timeout(TOTAL_TIMEOUT);
    for (k, v) in headers {
        req = req.header(k, v);
    }
    let mut resp = tokio::time::timeout(STALL_TIMEOUT, req.send())
        .await
        .map_err(stalled)?
        .map_err(net)?;
    if let Some(e) = status_error(resp.status().as_u16()) {
        return Err(e);
    }
    let total = resp.content_length();
    let partial = part_path(dest);
    let part = Part::new(partial.clone());
    let mut file = File::create(&partial).map_err(storage)?;
    let mut head = Vec::new();
    let mut written = 0u64;
    let mut percent = 0u8;
    while let Some(chunk) = tokio::time::timeout(STALL_TIMEOUT, resp.chunk())
        .await
        .map_err(stalled)?
        .map_err(net)?
    {
        if head.len() < 12 {
            head.extend(chunk.iter().take(12 - head.len()));
        }
        written += chunk.len() as u64;
        if kind == Kind::Image && written > MAX_THUMBNAIL {
            return Err(ReelError::ParseFailed);
        }
        file.write_all(&chunk).map_err(storage)?;
        if let (Some(p), Some(total)) = (progress, total.filter(|t| *t > 0)) {
            let now = (written.saturating_mul(100) / total).min(100) as u8;
            if now != percent {
                percent = now;
                p.on_progress(now);
            }
        }
    }
    if total.is_some_and(|t| t != written) || written == 0 {
        return Err(ReelError::Network {
            detail: "the download is incomplete".to_string(),
        });
    }
    // An error page answered with 200 must not be kept as a video or thumbnail.
    let expected = match kind {
        Kind::Video => head.get(4..8) == Some(b"ftyp"),
        Kind::Image => is_image(&head),
    };
    if !expected {
        return Err(ReelError::ParseFailed);
    }
    file.sync_all().map_err(storage)?;
    std::fs::rename(&partial, dest).map_err(storage)?;
    part.keep();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Seen(Mutex<Vec<u8>>);
    impl DownloadProgress for Seen {
        fn on_progress(&self, percent: u8) {
            self.0.lock().unwrap().push(percent);
        }
    }

    /// Serves one response and returns its URL and the request it got.
    fn serve(
        status: &str,
        announced: usize,
        body: &[u8],
    ) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v", listener.local_addr().unwrap());
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {announced}\r\nConnection: close\r\n\r\n"
        );
        let body = body.to_vec();
        let handle = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let n = socket.read(&mut request).unwrap();
            socket.write_all(head.as_bytes()).unwrap();
            socket.write_all(&body).unwrap();
            String::from_utf8_lossy(&request[..n]).into_owned()
        });
        (url, handle)
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("insider-dl-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    async fn run(url: &str, dest: &Path, seen: &Seen) -> Result<(), ReelError> {
        let client = ReqwestFetcher::new().unwrap();
        let headers = HashMap::from([("Cookie".to_string(), "a=b".to_string())]);
        save_to(
            client.client(),
            url,
            &headers,
            dest,
            Kind::Video,
            Some(seen),
        )
        .await
    }

    const MP4: &[u8] = b"\0\0\0\x18ftypisom0000000000000000";

    #[tokio::test]
    async fn writes_the_file_with_headers_and_progress() {
        let d = dir("ok");
        let (url, server) = serve("200 OK", MP4.len(), MP4);
        let seen = Seen::default();
        run(&url, &d.join("a.mp4"), &seen).await.unwrap();
        assert_eq!(std::fs::read(d.join("a.mp4")).unwrap(), MP4);
        assert_eq!(seen.0.lock().unwrap().last(), Some(&100));
        assert!(server.join().unwrap().contains("cookie: a=b"));
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1); // no partial file
        std::fs::remove_dir_all(d).ok();
    }

    #[tokio::test]
    async fn bad_downloads_leave_nothing() {
        let d = dir("bad");
        for (status, announced, body) in [
            ("403 Forbidden", 0, &b""[..]),
            ("200 OK", 6, &b"<html>"[..]),
            ("200 OK", MP4.len() + 10, MP4),
            ("200 OK", 0, &b""[..]),
        ] {
            let (url, server) = serve(status, announced, body);
            assert!(
                run(&url, &d.join("a.mp4"), &Seen::default()).await.is_err(),
                "{status} {announced}"
            );
            server.join().unwrap();
            assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0, "{status}");
        }
        std::fs::remove_dir_all(d).ok();
    }

    #[tokio::test]
    async fn a_page_is_not_kept_as_a_thumbnail() {
        let d = dir("image");
        let dest = d.join("a.jpg");
        std::fs::write(&dest, b"old").unwrap();
        let (url, server) = serve("200 OK", 6, b"<html>");
        let fetcher = ReqwestFetcher::new().unwrap();
        let result = save_to(
            fetcher.client(),
            &url,
            &HashMap::new(),
            &dest,
            Kind::Image,
            None,
        )
        .await;
        assert_eq!(result, Err(ReelError::ParseFailed));
        server.join().unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn only_old_partial_files_are_swept() {
        let d = dir("stale");
        let (old, new) = (part_path(&d.join("a.mp4")), part_path(&d.join("a.mp4")));
        assert_ne!(old, new);
        let long_ago = std::time::SystemTime::now() - TOTAL_TIMEOUT * 2;
        File::create(&old).unwrap().set_modified(long_ago).unwrap();
        File::create(&new).unwrap();
        remove_stale_parts(&d);
        assert!(!old.exists() && new.exists());
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn file_names_stay_inside_the_directory() {
        assert_eq!(file_stem("Ab_1-c").unwrap(), "Ab_1-c");
        assert_eq!(file_stem("tt:123").unwrap(), "tt.123");
        assert_ne!(file_stem("tt-123").unwrap(), file_stem("tt:123").unwrap());
        for bad in ["", "..", "a/b", "a.b", "a%2Fb", "x:y"] {
            assert!(file_stem(bad).is_err(), "{bad}");
        }
    }

    /// `INSIDER_LIVE_URL=<reel link> cargo test -p insider-core live_download -- --ignored --nocapture`
    /// (without the variable it downloads a public TikTok video).
    #[tokio::test]
    #[ignore = "hits the network"]
    async fn live_download() {
        let url = std::env::var("INSIDER_LIVE_URL").unwrap_or_else(|_| {
            "https://www.tiktok.com/@void_cats_official/video/7399372831835950366".into()
        });
        let d = dir("live");
        let seen = Arc::new(Seen::default());
        let done = download_reel(url, path_string(&d), seen.clone())
            .await
            .unwrap();
        let size = std::fs::metadata(&done.video_path).unwrap().len();
        println!(
            "{size} bytes, thumbnail: {}, progress calls: {}",
            done.thumbnail_path.is_some(),
            seen.0.lock().unwrap().len()
        );
        assert!(size > 100_000);
        std::fs::remove_dir_all(d).ok();
    }
}
