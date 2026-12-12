//! Error type shared with Kotlin through UniFFI.

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum ReelError {
    #[error("not a valid Instagram reel URL")]
    InvalidUrl,
    #[error("reel not found (deleted or wrong link)")]
    NotFound,
    #[error("reel is private or requires login")]
    LoginRequired,
    #[error("rate limited by Instagram, try again later")]
    RateLimited,
    #[error("network error: {detail}")]
    Network { detail: String },
    #[error("could not extract media from the response")]
    ParseFailed,
    /// Every extractor failed; `detail` lists what each one saw (status, redirect, error).
    #[error("{reason} ({detail})")]
    Diagnosed { reason: String, detail: String },
    #[error(
        "video length ({actual_ms} ms) differs from the advertised {advertised_ms} ms; it may be cut short or carry a login prompt"
    )]
    DurationMismatch { advertised_ms: u64, actual_ms: u64 },
}

impl ReelError {
    /// Higher is more specific; the chain reports the highest-ranked failure.
    pub(crate) fn specificity(&self) -> u8 {
        match self {
            Self::LoginRequired => 5,
            Self::RateLimited => 4,
            Self::NotFound => 3,
            Self::Network { .. } => 2,
            Self::DurationMismatch { .. } => 1,
            Self::ParseFailed => 1,
            Self::Diagnosed { .. } => 1,
            Self::InvalidUrl => 0,
        }
    }
}

/// A host-implemented callback (see `HttpClient`) threw something other than a `ReelError`.
impl From<uniffi::UnexpectedUniFFICallbackError> for ReelError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Network {
            detail: e.reason.to_string(),
        }
    }
}
