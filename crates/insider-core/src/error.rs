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
    #[error("network error: {message}")]
    Network { message: String },
    #[error("could not extract media from the response")]
    ParseFailed,
}

impl ReelError {
    /// Higher is more specific; the chain reports the highest-ranked failure.
    pub(crate) fn specificity(&self) -> u8 {
        match self {
            Self::LoginRequired => 5,
            Self::RateLimited => 4,
            Self::NotFound => 3,
            Self::Network { .. } => 2,
            Self::ParseFailed => 1,
            Self::InvalidUrl => 0,
        }
    }
}
