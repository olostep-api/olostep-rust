use reqwest::header::HeaderMap;
use std::{error::Error as StdError, fmt};

/// A response with an HTTP status outside 200 to 299.
///
/// `Display` and `Debug` show only the status. Call [`ApiError::raw_body`]
/// to read the body, and read [`ApiError::headers`] for the headers. Both can
/// hold sensitive server content.
#[non_exhaustive]
pub struct ApiError {
    /// The HTTP status code.
    pub status: u16,
    /// The response headers, such as `Retry-After`.
    pub headers: HeaderMap,
    pub(crate) body: Vec<u8>,
    pub(crate) truncated: bool,
    pub(crate) body_error: Option<TransportError>,
}

impl ApiError {
    /// Returns the response body. It can hold sensitive server content.
    pub fn raw_body(&self) -> &[u8] {
        &self.body
    }

    /// Returns `true` when the body was larger than
    /// [`Config::max_response_bytes`](crate::Config::max_response_bytes).
    /// Then [`ApiError::raw_body`] holds only the start of the body.
    pub fn body_truncated(&self) -> bool {
        self.truncated
    }

    /// Returns the error that stopped reading the body, such as a timeout or
    /// a closed connection. The status and the headers are still the ones
    /// that the API sent, and [`ApiError::raw_body`] holds the bytes read
    /// before the error.
    pub fn body_error(&self) -> Option<&TransportError> {
        self.body_error.as_ref()
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Olostep API returned HTTP {}", self.status)
    }
}

impl fmt::Debug for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApiError")
            .field("status", &self.status)
            .field("body_truncated", &self.truncated)
            .field("body_read_failed", &self.body_error.is_some())
            .finish_non_exhaustive()
    }
}

impl StdError for ApiError {}

/// A successful response whose body does not have the expected shape.
///
/// `Display` and `Debug` show only the status. The body, the headers, and
/// the decoding cause are available through explicit calls, because they can
/// hold or quote sensitive server content.
#[non_exhaustive]
pub struct DecodeError {
    /// The HTTP status code.
    pub status: u16,
    /// The response headers.
    pub headers: HeaderMap,
    pub(crate) body: Vec<u8>,
    pub(crate) cause: serde_json::Error,
}

impl DecodeError {
    /// Returns the response body. It can hold sensitive server content.
    pub fn raw_body(&self) -> &[u8] {
        &self.body
    }

    /// Returns the JSON error that stopped the decoding. Its message can quote
    /// parts of the response body, so this error is not in the source chain.
    pub fn json_error(&self) -> &serde_json::Error {
        &self.cause
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Olostep response with HTTP {} could not be decoded",
            self.status
        )
    }
}

impl fmt::Debug for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DecodeError")
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl StdError for DecodeError {}

/// A failed HTTP exchange: for example, the connection failed or the request
/// timed out. The request may or may not have reached the API.
///
/// The client removes the request URL from the underlying Reqwest error,
/// because a raw request can carry secrets in its query. `Display`,
/// `Debug`, and the source chain show no URL.
pub struct TransportError {
    inner: reqwest::Error,
}

impl TransportError {
    pub(crate) fn new(error: reqwest::Error) -> Self {
        Self {
            inner: error.without_url(),
        }
    }

    /// Returns `true` when the request timed out.
    pub fn is_timeout(&self) -> bool {
        self.inner.is_timeout()
    }

    /// Returns `true` when the connection to the API failed.
    pub fn is_connect(&self) -> bool {
        self.inner.is_connect()
    }
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.is_timeout() {
            "Olostep HTTP request timed out"
        } else if self.is_connect() {
            "Olostep HTTP connection failed"
        } else {
            "Olostep HTTP transport failed"
        })
    }
}

impl fmt::Debug for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransportError")
            .field("timeout", &self.is_timeout())
            .field("connect", &self.is_connect())
            .finish_non_exhaustive()
    }
}

impl StdError for TransportError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        Some(&self.inner)
    }
}

/// Why a page walk stopped before the last page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PaginationStopReason {
    /// The API returned a cursor that the walk had already used.
    RepeatedCursor,
    /// The walk read [`PaginationOptions::max_pages`](crate::PaginationOptions::max_pages) pages.
    BudgetExhausted,
    /// The API returned a cursor that is not a whole number from
    /// -(2^53 - 1) to 2^53 - 1, so the walk cannot send it back.
    InvalidCursor,
}

impl fmt::Display for PaginationStopReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::RepeatedCursor => "repeated cursor",
            Self::BudgetExhausted => "page budget exhausted",
            Self::InvalidCursor => "invalid cursor",
        })
    }
}

/// The error type of a page visitor, for [`Error::Visitor`].
pub type VisitorError = Box<dyn StdError + Send + Sync>;

/// Every error that this crate returns.
///
/// `Display` and `Debug` never show the API key, request URLs, headers, or
/// response bodies. Neither does the source chain, except for the error that
/// your own page visitor returns.
#[non_exhaustive]
pub enum Error {
    /// The configuration or the request is not valid. The client sent nothing.
    Validation(String),
    /// The HTTP exchange failed. The request may or may not have reached the API.
    Transport(TransportError),
    /// The API answered with an HTTP status outside 200 to 299.
    Api(Box<ApiError>),
    /// The API answered with a success status, but the body does not have the
    /// expected shape.
    Decode(Box<DecodeError>),
    /// A success response body is larger than
    /// [`Config::max_response_bytes`](crate::Config::max_response_bytes).
    /// A larger error body gives [`Error::Api`] with a truncated body.
    #[non_exhaustive]
    ResponseTooLarge {
        /// The configured limit, in bytes.
        limit: usize,
        /// The HTTP status code.
        status: u16,
    },
    /// The wait reached [`WaitOptions::max_wait`](crate::WaitOptions::max_wait).
    /// The job can still be running on the server.
    #[non_exhaustive]
    WaitTimeout {
        /// The ID of the batch or crawl.
        job_id: String,
    },
    /// A wait read a job status other than `completed` or `in_progress`.
    #[non_exhaustive]
    UnexpectedJobState {
        /// The ID of the batch or crawl.
        job_id: String,
        /// The status that the API returned.
        state: String,
        /// The body of the status response that stopped the wait, byte for
        /// byte. Read the job from it without another request, for example
        /// with `serde_json::from_slice::<Batch>(&raw_body)`, to see the
        /// [`error`](crate::Batch::error) of a failed batch. It can hold
        /// sensitive server content, so `Display` and `Debug` never show it.
        raw_body: Vec<u8>,
    },
    /// A page walk stopped before the last page.
    #[non_exhaustive]
    Pagination {
        /// Why the walk stopped.
        reason: PaginationStopReason,
        /// The cursor to continue from, when there is one.
        next_cursor: Option<i64>,
    },
    /// Your page visitor returned this error and stopped the walk.
    Visitor(VisitorError),
}

impl Error {
    /// Wraps an error of your page visitor, to stop a page walk.
    pub fn visitor(error: impl Into<VisitorError>) -> Self {
        Self::Visitor(error.into())
    }

    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::Validation(message.into())
    }

    /// Returns `true` for an HTTP request timeout and for an expired wait.
    pub fn is_timeout(&self) -> bool {
        match self {
            Self::WaitTimeout { .. } => true,
            Self::Transport(error) => error.is_timeout(),
            _ => false,
        }
    }

    /// Returns the HTTP status of an API, decode, or response-size error.
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Api(error) => Some(error.status),
            Self::Decode(error) => Some(error.status),
            Self::ResponseTooLarge { status, .. } => Some(*status),
            _ => None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation(reason) => {
                write!(f, "Invalid Olostep configuration or request: {reason}")
            }
            Self::Transport(error) => fmt::Display::fmt(error, f),
            Self::Api(error) => fmt::Display::fmt(error, f),
            Self::Decode(error) => fmt::Display::fmt(error, f),
            Self::ResponseTooLarge { .. } => {
                f.write_str("Olostep response exceeds the configured byte limit")
            }
            Self::WaitTimeout { .. } => {
                f.write_str("Local Olostep wait budget exhausted; the remote job may still run")
            }
            Self::UnexpectedJobState { .. } => {
                f.write_str("Unexpected Olostep job state; stopped waiting")
            }
            Self::Pagination { reason, .. } => write!(f, "Olostep pagination stopped: {reason}"),
            Self::Visitor(_) => f.write_str("The Olostep page visitor stopped the walk"),
        }
    }
}

// Debug is the same as Display, so that it cannot show bodies or headers.
// Read the variant fields to get the details.
impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Transport(error) => Some(error),
            Self::Api(error) => Some(error.as_ref()),
            Self::Decode(error) => Some(error.as_ref()),
            Self::Visitor(error) => Some(error.as_ref()),
            _ => None,
        }
    }
}

/// The result type of this crate.
pub type Result<T> = std::result::Result<T, Error>;
