# Extraction

Instagram has no public reel API. Candidate unauthenticated strategies (each behind `trait Extractor`, tried in order, tested on saved fixtures):

1. `/reel/<code>/embed/captioned/` — parse embedded JSON.
2. Public page with link-preview UA — `og:video`, `og:image`, `og:description`.
3. yt-dlp's Instagram extractor as a *reference* for currently-working endpoints (port to Rust; not bundled).

Which one still works without login is **unverified** and must be tested live first. Expect breakage and rate limits.
Private or login-gated reels must fail with a clear error; the app does not bypass authentication.

**Legal:** automated access likely violates Instagram's Terms of Use. Personal use only; do not redistribute media.
