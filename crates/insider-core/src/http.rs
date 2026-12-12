//! HTTP access implemented by the host app (OkHttp on Android) and called from Rust.
//!
//! Instagram answers rustls-based clients with 429 + login redirects on some mobile
//! networks while the platform stack gets through, so the app supplies the transport.
//! Calls are blocking (they run on tokio's blocking pool). The implementation must
//! follow redirects, keep cookies between calls and decompress bodies.

use crate::ReelError;

/// Response of [`HttpClient::get`].
#[derive(Debug, Clone, uniffi::Record)]
pub struct HttpReply {
    pub status: u16,
    /// URL after redirects (login walls redirect to /accounts/login).
    pub final_url: String,
    /// Body as text; may be empty for non-2xx statuses.
    pub body: String,
}

/// Response of [`HttpClient::get_range`].
#[derive(Debug, Clone, uniffi::Record)]
pub struct RangeReply {
    pub status: u16,
    /// At most the requested number of bytes.
    pub body: Vec<u8>,
}

#[uniffi::export(with_foreign)]
pub trait HttpClient: Send + Sync {
    /// GET `url` as a browser navigation (the implementation adds the usual
    /// `Accept*`/`Sec-Fetch-*` headers) with the given `User-Agent`.
    /// A transport failure is `ReelError::Network`.
    fn get(&self, url: String, user_agent: String) -> Result<HttpReply, ReelError>;
    /// GET bytes `start..start+len` of `url` with a `Range` header; reads only that prefix.
    fn get_range(&self, url: String, start: u64, len: u64) -> Result<RangeReply, ReelError>;
}
