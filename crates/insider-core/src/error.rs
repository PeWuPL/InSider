//! Error type shared with Kotlin through UniFFI.

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum ReelError {
    #[error("not a valid reel or video link")]
    InvalidUrl,
    #[error("reel is not available (removed, restricted or wrong link)")]
    NotFound,
    #[error("reel is private or requires login")]
    LoginRequired,
    #[error("rate limited, try again later")]
    RateLimited,
    #[error("network error: {detail}")]
    Network { detail: String },
    #[error("could not extract media from the response")]
    ParseFailed,
    /// Not possible for a photo post: opening one from TikTok, or downloading one.
    #[error("this kind of post is not supported yet")]
    Unsupported,
    /// A download could not be written (for example, the storage is full).
    #[error("could not write the file: {detail}")]
    Storage { detail: String },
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
            Self::Unsupported => 1,
            Self::Storage { .. } => 1,
            Self::Diagnosed { .. } => 1,
            Self::InvalidUrl => 0,
        }
    }
}

/// Errors of the local database (saved reels and collections).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum StoreError {
    #[error("the name must not be empty")]
    EmptyName,
    #[error("a collection with that name already exists")]
    DuplicateName,
    #[error("reel or collection not found")]
    NotFound,
    #[error("database error: {detail}")]
    Db { detail: String },
}
