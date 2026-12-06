use crate::error::{ApiError, DecodeError, Error, Result, TransportError};
use reqwest::{
    Method, Url,
    header::{
        ACCEPT, AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE, HOST, HeaderMap, HeaderName,
        HeaderValue, PROXY_AUTHORIZATION, TRANSFER_ENCODING,
    },
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{fmt, net::IpAddr, time::Duration};

/// The version of this crate. The `User-Agent` header reports it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The origin of the Olostep API.
pub const DEFAULT_BASE_URL: &str = "https://api.olostep.com";
/// The default time limit for one HTTP exchange, including reading the body.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(90);
/// The default size limit for one response body, in bytes (32 MiB).
pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 32 * 1024 * 1024;
/// The environment variable that [`Client::from_env`] reads for the API key.
pub const API_KEY_ENV: &str = "OLOSTEP_API_KEY";

const USER_AGENT: &str = concat!("olostep-rust/", env!("CARGO_PKG_VERSION"));
const REDACTED: &str = "[REDACTED]";
const INVALID: &str = "[INVALID]";
const JSON_MEDIA_TYPE: &str = "application/json";
const BEARER_PREFIX: &str = "Bearer ";
const API_PREFIX: &str = "/v1/";
const MAX_PATH_DECODE_ROUNDS: usize = 8;
/// Headers that the client or the transport sets. A caller cannot override
/// them: the framing headers must match the body that the client sends.
const RESERVED_HEADERS: [HeaderName; 5] = [
    AUTHORIZATION,
    PROXY_AUTHORIZATION,
    HOST,
    CONTENT_LENGTH,
    TRANSFER_ENCODING,
];
/// The methods that [`Client::raw_request`] accepts.
const ALLOWED_METHODS: [&str; 7] = ["GET", "POST", "PATCH", "PUT", "DELETE", "HEAD", "OPTIONS"];
/// Characters that a resource ID must not contain, because a server or a
/// proxy that decodes the path can read them as part of the path.
const FORBIDDEN_ID_CHARACTERS: [char; 6] = ['/', '\\', '?', '#', '%', ';'];

/// Settings for a [`Client`].
///
/// Start from `Config::default()` and chain the setters:
///
/// ```
/// use std::time::Duration;
///
/// let config = olostep::Config::default()
///     .api_key("my-key")
///     .timeout(Duration::from_secs(30));
/// ```
#[derive(Clone)]
#[non_exhaustive]
pub struct Config {
    /// The API key. When it is `None`, the client reads the
    /// `OLOSTEP_API_KEY` environment variable.
    pub api_key: Option<String>,
    /// The API origin, such as `https://api.olostep.com`, with no path,
    /// query, fragment, or user name. It must use HTTPS. Plain HTTP is
    /// allowed only for a loopback IP address, such as `http://127.0.0.1:8080`
    /// for a local test server.
    pub base_url: String,
    /// The time limit for one HTTP exchange, including reading the response
    /// body. It must be more than zero.
    pub timeout: Duration,
    /// The size limit for one response body, in bytes. It must be more than zero.
    pub max_response_bytes: usize,
    /// Whether HTTPS requests use the proxy from the environment variables
    /// `HTTPS_PROXY`, `ALL_PROXY`, and `NO_PROXY` (or their lowercase
    /// forms). The default is `true`. Set it to `false` with
    /// [`Config::no_proxy`] to connect to the API directly. Plain HTTP
    /// requests to a loopback address never use a proxy.
    pub use_proxy: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            api_key: None,
            base_url: DEFAULT_BASE_URL.into(),
            timeout: DEFAULT_TIMEOUT,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            use_proxy: true,
        }
    }
}

impl Config {
    /// Sets the API key.
    #[must_use]
    pub fn api_key(mut self, api_key: impl Into<String>) -> Self {
        self.api_key = Some(api_key.into());
        self
    }

    /// Sets the API origin. See [`Config::base_url`](Config#structfield.base_url).
    #[must_use]
    pub fn base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// Sets the time limit for one HTTP exchange.
    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Sets the size limit for one response body, in bytes.
    #[must_use]
    pub fn max_response_bytes(mut self, max_response_bytes: usize) -> Self {
        self.max_response_bytes = max_response_bytes;
        self
    }

    /// Connects to the API directly, without a proxy, whatever the
    /// environment variables or the system settings say.
    #[must_use]
    pub fn no_proxy(mut self) -> Self {
        self.use_proxy = false;
        self
    }
}

impl fmt::Debug for Config {
    // The base URL is shown only when it is a valid origin, so that a key
    // pasted into it by mistake does not appear.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let base_url = base_origin(&self.base_url).map(|origin| origin.origin);
        f.debug_struct("Config")
            .field("api_key", &self.api_key.as_ref().map(|_| REDACTED))
            .field("base_url", &base_url.as_deref().unwrap_or(INVALID))
            .field("timeout", &self.timeout)
            .field("max_response_bytes", &self.max_response_bytes)
            .field("use_proxy", &self.use_proxy)
            .finish()
    }
}

/// An Olostep API client.
///
/// Create one client and reuse it: clones share one connection pool. The
/// client never retries a request, never follows a redirect, and never shows
/// its API key in `Debug` output.
///
/// The client needs a Tokio runtime with the I/O and time drivers enabled,
/// such as the one that `#[tokio::main]` creates. On a runtime built without
/// `enable_time()` or `enable_all()`, requests and waits panic.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
    auth: HeaderValue,
    max_bytes: usize,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("base_url", &self.base)
            .finish_non_exhaustive()
    }
}

/// A successful response.
///
/// `data` is the typed view. `raw_json` and `raw_body` keep the whole
/// response, including fields that `data` does not model. `Debug` shows
/// only the status and the body size, never the body or the headers.
#[derive(Clone)]
#[non_exhaustive]
pub struct ApiResponse<T> {
    /// The typed view of the response body.
    pub data: T,
    /// The whole response body as JSON. It is `Value::Null` when a raw
    /// request got an empty body.
    pub raw_json: Value,
    /// The response body, byte for byte as received. The client does not
    /// decompress bodies.
    pub raw_body: Vec<u8>,
    /// The HTTP status code.
    pub status: u16,
    /// The response headers.
    pub headers: HeaderMap,
}

impl<T> fmt::Debug for ApiResponse<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApiResponse")
            .field("status", &self.status)
            .field("body_bytes", &self.raw_body.len())
            .finish_non_exhaustive()
    }
}

/// One HTTP request that the client sends.
pub(crate) struct Call<'a> {
    pub(crate) method: Method,
    pub(crate) path: &'a str,
    pub(crate) query: &'a [(String, String)],
    pub(crate) body: Option<Value>,
    pub(crate) headers: HeaderMap,
}

impl<'a> Call<'a> {
    pub(crate) fn get(path: &'a str, query: &'a [(String, String)]) -> Self {
        Self {
            method: Method::GET,
            path,
            query,
            body: None,
            headers: HeaderMap::new(),
        }
    }

    pub(crate) fn send(
        method: Method,
        path: &'a str,
        body: Option<&impl Serialize>,
    ) -> Result<Self> {
        let body = body
            .map(serde_json::to_value)
            .transpose()
            .map_err(|_| Error::invalid("request body must be JSON serializable"))?;
        Ok(Self {
            method,
            path,
            query: &[],
            body,
            headers: HeaderMap::new(),
        })
    }
}

/// A response with a success status, read in full.
struct Exchange {
    status: u16,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Client {
    /// Creates a client with an explicit API key and the default settings.
    pub fn new(api_key: impl Into<String>) -> Result<Self> {
        Self::with_config(Config::default().api_key(api_key))
    }

    /// Creates a client with the key in the `OLOSTEP_API_KEY` environment
    /// variable and the default settings.
    pub fn from_env() -> Result<Self> {
        Self::with_config(Config::default())
    }

    /// Creates a client from a [`Config`]. It checks the key, the base URL,
    /// and the limits. It does not send a request.
    pub fn with_config(config: Config) -> Result<Self> {
        let key = match config.api_key {
            Some(key) => key,
            None => std::env::var(API_KEY_ENV).unwrap_or_default(),
        };
        if key.is_empty() || key.trim() != key || key.chars().any(char::is_control) {
            return Err(Error::invalid(
                "a nonempty API key without spaces around it or control characters is required",
            ));
        }
        let origin = base_origin(&config.base_url)?;
        if config.timeout.is_zero() || config.max_response_bytes == 0 {
            return Err(Error::invalid(
                "timeout and response-byte limit must be positive",
            ));
        }
        let mut auth = HeaderValue::from_str(&format!("{BEARER_PREFIX}{key}")).map_err(|_| {
            Error::invalid("the API key has characters that HTTP headers do not allow")
        })?;
        auth.set_sensitive(true);
        // Pin the transport, so that Reqwest features that another crate
        // enables cannot change it: Rustls, HTTP/1.1, and bodies exactly as
        // received.
        let mut builder = reqwest::Client::builder()
            .tls_backend_rustls()
            .http1_only()
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(config.timeout)
            .user_agent(USER_AGENT);
        if origin.loopback_http || !config.use_proxy {
            // On plain HTTP, a proxy would see the API key in plain text.
            builder = builder.no_proxy();
        }
        let http = builder
            .build()
            .map_err(|e| Error::Transport(TransportError::new(e)))?;
        Ok(Self {
            http,
            base: origin.origin,
            auth,
            max_bytes: config.max_response_bytes,
        })
    }

    /// Sends a JSON request to the client's origin, for operations and fields
    /// that the typed methods do not cover.
    ///
    /// `path` is an absolute path such as `/v1/schedules`. To put an ID in
    /// the path, encode it with [`path_segment`](crate::path_segment). The
    /// client refuses absolute URLs, `//` paths, dot segments (also when
    /// percent-encoded), whitespace, `?` and `#` in the path, and the
    /// `Authorization`, `Proxy-Authorization`, `Host`, `Content-Length`,
    /// and `Transfer-Encoding` headers, which the client sets itself. Put
    /// query parameters in `query`; repeated keys are kept. The methods are GET, POST, PATCH,
    /// PUT, DELETE, HEAD, and OPTIONS.
    ///
    /// The response body can be any JSON value or empty. An empty body gives
    /// `Value::Null` in `data` and `raw_json`; check `raw_body` to tell it
    /// apart from a JSON `null`.
    pub async fn raw_request(
        &self,
        method: Method,
        path: &str,
        query: &[(String, String)],
        body: Option<Value>,
        headers: HeaderMap,
    ) -> Result<ApiResponse<Value>> {
        validate_path(path)?;
        let exchange = self
            .exchange(Call {
                method,
                path,
                query,
                body,
                headers,
            })
            .await?;
        decode_raw(exchange)
    }

    /// Sends a typed call. The response must be a JSON object that `T` can
    /// decode. `T` has a field without `Option` for each field that the API
    /// specification requires.
    pub(crate) async fn call<T: DeserializeOwned>(&self, call: Call<'_>) -> Result<ApiResponse<T>> {
        let exchange = self.exchange(call).await?;
        decode_typed(exchange)
    }

    async fn exchange(&self, call: Call<'_>) -> Result<Exchange> {
        check_call(&call)?;
        let request = self.build_request(call)?;
        let response = request
            .send()
            .await
            .map_err(|e| Error::Transport(TransportError::new(e)))?;
        self.read_response(response).await
    }

    fn build_request(&self, call: Call<'_>) -> Result<reqwest::RequestBuilder> {
        let mut url = Url::parse(&format!("{}{}", self.base, call.path))
            .map_err(|_| Error::invalid("invalid request path"))?;
        if url.origin().ascii_serialization() != self.base {
            return Err(Error::invalid("request origin cannot change"));
        }
        if !call.query.is_empty() {
            url.query_pairs_mut()
                .extend_pairs(call.query.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        }
        let mut headers = call.headers;
        headers.insert(AUTHORIZATION, self.auth.clone());
        headers
            .entry(ACCEPT)
            .or_insert(HeaderValue::from_static(JSON_MEDIA_TYPE));
        let mut request = self.http.request(call.method, url);
        if let Some(body) = call.body {
            let bytes = serde_json::to_vec(&body)
                .map_err(|_| Error::invalid("request body must be JSON serializable"))?;
            headers.insert(CONTENT_TYPE, HeaderValue::from_static(JSON_MEDIA_TYPE));
            request = request.body(bytes);
        }
        Ok(request.headers(headers))
    }

    /// Reads the body up to the size limit. An error status keeps its status,
    /// headers, and the start of the body, also when reading the body fails.
    async fn read_response(&self, mut response: reqwest::Response) -> Result<Exchange> {
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let success = (200..300).contains(&status);
        let too_large = Error::ResponseTooLarge {
            limit: self.max_bytes,
            status,
        };
        if success
            && response
                .content_length()
                .is_some_and(|n| n > self.max_bytes as u64)
        {
            return Err(too_large);
        }
        let mut body = Vec::new();
        let mut truncated = false;
        let mut body_error = None;
        loop {
            let chunk = match response.chunk().await {
                Ok(Some(chunk)) => chunk,
                Ok(None) => break,
                Err(error) => {
                    body_error = Some(TransportError::new(error));
                    break;
                }
            };
            let room = self.max_bytes - body.len();
            if chunk.len() > room {
                body.extend_from_slice(&chunk[..room]);
                truncated = true;
                break;
            }
            body.extend_from_slice(&chunk);
        }
        if !success {
            return Err(Error::Api(Box::new(ApiError {
                status,
                headers,
                body,
                truncated,
                body_error,
            })));
        }
        if let Some(error) = body_error {
            return Err(Error::Transport(error));
        }
        if truncated {
            return Err(too_large);
        }
        Ok(Exchange {
            status,
            headers,
            body,
        })
    }
}

fn check_call(call: &Call<'_>) -> Result<()> {
    if !ALLOWED_METHODS.contains(&call.method.as_str()) {
        return Err(Error::invalid(format!(
            "the HTTP method must be one of {}",
            ALLOWED_METHODS.join(", ")
        )));
    }
    if call.method == Method::HEAD && call.body.is_some() {
        return Err(Error::invalid("a HEAD request cannot have a body"));
    }
    if let Some(name) = RESERVED_HEADERS
        .iter()
        .find(|name| call.headers.contains_key(*name))
    {
        return Err(Error::invalid(format!(
            "the client sets the {name} header itself"
        )));
    }
    Ok(())
}

fn decode_error(exchange: Exchange, cause: serde_json::Error) -> Error {
    Error::Decode(Box::new(DecodeError {
        status: exchange.status,
        headers: exchange.headers,
        body: exchange.body,
        cause,
    }))
}

/// Typed calls need a JSON object, whatever the status. An empty body is a
/// decode error. The typed view is read from the bytes, not from `raw_json`,
/// so that integers are checked exactly as the API wrote them.
fn decode_typed<T: DeserializeOwned>(exchange: Exchange) -> Result<ApiResponse<T>> {
    let raw_json: Value = match serde_json::from_slice(&exchange.body) {
        Ok(value) => value,
        Err(cause) => return Err(decode_error(exchange, cause)),
    };
    if !raw_json.is_object() {
        let cause = <serde_json::Error as serde::de::Error>::custom(
            "the response body is not a JSON object",
        );
        return Err(decode_error(exchange, cause));
    }
    let data = match serde_json::from_slice(&exchange.body) {
        Ok(data) => data,
        Err(cause) => return Err(decode_error(exchange, cause)),
    };
    Ok(ApiResponse {
        data,
        raw_json,
        raw_body: exchange.body,
        status: exchange.status,
        headers: exchange.headers,
    })
}

/// Raw requests accept any JSON value, or an empty body as `Value::Null`.
fn decode_raw(exchange: Exchange) -> Result<ApiResponse<Value>> {
    let raw_json = if exchange.body.is_empty() {
        Value::Null
    } else {
        match serde_json::from_slice(&exchange.body) {
            Ok(value) => value,
            Err(cause) => return Err(decode_error(exchange, cause)),
        }
    };
    Ok(ApiResponse {
        data: raw_json.clone(),
        raw_json,
        raw_body: exchange.body,
        status: exchange.status,
        headers: exchange.headers,
    })
}

struct Origin {
    origin: String,
    loopback_http: bool,
}

fn base_origin(base_url: &str) -> Result<Origin> {
    // The URL parser would turn a backslash into a slash and trim spaces,
    // so the checks below would not see the text that it parsed.
    if base_url.contains('\\')
        || base_url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(Error::invalid(
            "base URL must not contain backslashes, spaces, or control characters",
        ));
    }
    let url = Url::parse(base_url).map_err(|_| Error::invalid("invalid base URL"))?;
    let authority_and_path = base_url
        .split_once("://")
        .ok_or(Error::invalid("base URL needs a scheme"))?
        .1;
    let authority = authority_and_path.split('/').next().unwrap_or("");
    let raw_path = authority_and_path
        .find('/')
        .map(|n| &authority_and_path[n..])
        .unwrap_or("");
    if url.host_str().is_none()
        || authority.contains('@')
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(raw_path, "" | "/")
    {
        return Err(Error::invalid(
            "base URL must be an origin without credentials, path, query, or fragment",
        ));
    }
    let loopback_http = url.scheme() == "http" && is_loopback_ip(url.host_str().unwrap_or(""));
    if url.scheme() != "https" && !loopback_http {
        return Err(Error::invalid(
            "HTTPS is required, except for a loopback IP address",
        ));
    }
    Ok(Origin {
        origin: url.origin().ascii_serialization(),
        loopback_http,
    })
}

/// Only IP literals count. A host name such as `localhost` can resolve to
/// any address.
fn is_loopback_ip(host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_loopback(),
        Ok(IpAddr::V6(ip)) => {
            ip.is_loopback() || ip.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
        Err(_) => false,
    }
}

/// Checks a resource ID and percent-encodes it as one path segment, for a
/// path that you pass to [`Client::raw_request`].
///
/// The ID must not be empty, `.`, or `..`. It must not contain `/`, a
/// backslash, `?`, `#`, `%`, `;`, or a control character, because a server
/// or a proxy that decodes the path can read them as part of the path.
/// Letters, digits, `-`, `_`, `.`, and `~` stay as they are; other
/// characters are percent-encoded.
///
/// ```
/// let path = format!("/v1/schedules/{}", olostep::path_segment("schedule_1")?);
/// assert_eq!(path, "/v1/schedules/schedule_1");
/// assert!(olostep::path_segment("a/b").is_err());
/// # Ok::<(), olostep::Error>(())
/// ```
pub fn path_segment(id: &str) -> Result<String> {
    if id.is_empty() || matches!(id, "." | "..") {
        return Err(Error::invalid(
            "resource ID must be nonempty and not a dot segment",
        ));
    }
    if id.contains(FORBIDDEN_ID_CHARACTERS) || id.chars().any(char::is_control) {
        return Err(Error::invalid(format!(
            "resource ID must not contain control characters or any of {}",
            FORBIDDEN_ID_CHARACTERS.iter().collect::<String>()
        )));
    }
    let mut encoded = String::with_capacity(id.len());
    for b in id.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    Ok(encoded)
}

/// Builds `/v1/{collection}`.
pub(crate) fn collection_path(collection: &str) -> String {
    format!("{API_PREFIX}{collection}")
}

/// Builds `/v1/{collection}/{id}` and appends `suffix`, such as `/items`.
pub(crate) fn resource_path(collection: &str, id: &str, suffix: &str) -> Result<String> {
    let path = format!("{API_PREFIX}{collection}/{}{suffix}", path_segment(id)?);
    validate_path(&path)?;
    Ok(path)
}

/// Accepts an absolute path on the client's origin, with no traversal at any
/// level of percent-encoding.
fn validate_path(path: &str) -> Result<()> {
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.contains(['\\', '?', '#'])
        || path.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(Error::invalid(
            "path must be own-origin, without spaces; supply query separately",
        ));
    }
    let mut decoded = path.to_owned();
    for _ in 0..MAX_PATH_DECODE_ROUNDS {
        if decoded.starts_with("//")
            || decoded.contains('\\')
            || decoded.chars().any(char::is_control)
            || decoded.split('/').any(|s| matches!(s, "." | ".."))
        {
            return Err(Error::invalid("unsafe or traversal path"));
        }
        let next = percent_decode(&decoded)?;
        if next == decoded {
            return Ok(());
        }
        decoded = next;
    }
    Err(Error::invalid("excessively nested path escaping"))
}

fn percent_decode(path: &str) -> Result<String> {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'%' {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        let digit = |n: usize| bytes.get(n).and_then(|b| (*b as char).to_digit(16));
        match (digit(i + 1), digit(i + 2)) {
            (Some(high), Some(low)) => out.push((high * 16 + low) as u8),
            _ => return Err(Error::invalid("invalid path escaping")),
        }
        i += 3;
    }
    String::from_utf8(out).map_err(|_| Error::invalid("invalid UTF-8 path"))
}

#[cfg(test)]
mod tests {
    //! Unit tests for the decode and path rules. They need no sockets.
    use super::*;
    use crate::{Batch, BatchItemList};

    fn exchange(status: u16, body: &str) -> Exchange {
        Exchange {
            status,
            headers: HeaderMap::new(),
            body: body.as_bytes().to_vec(),
        }
    }

    const BATCH: &str = r#"{"id":"b","object":"batch","status":"s","created":1,"total_urls":3.0,"completed_urls":0,"new":1}"#;

    #[test]
    fn typed_bodies_must_be_objects_with_the_required_fields() {
        let batch = decode_typed::<Batch>(exchange(200, BATCH)).unwrap();
        assert_eq!(batch.data.total_urls, 3);
        assert_eq!(batch.raw_json["new"], 1);
        for body in ["", "null", "[]", "1", "{}", r#"{"id":"b"}"#] {
            for status in [200, 204] {
                let error = decode_typed::<Batch>(exchange(status, body)).unwrap_err();
                assert!(matches!(error, Error::Decode(_)), "{status} {body:?}");
            }
        }
        let fraction = BATCH.replace("3.0", "3.0000000000000001");
        assert!(decode_typed::<Batch>(exchange(200, &fraction)).is_err());
        let page =
            r#"{"id":"b","object":"batch","status":"s","items":[],"items_count":0,"cursor":2e0}"#;
        assert_eq!(
            decode_typed::<BatchItemList>(exchange(200, page))
                .unwrap()
                .data
                .cursor,
            Some(2)
        );
    }

    #[test]
    fn raw_bodies_can_be_any_json_or_empty() {
        assert_eq!(decode_raw(exchange(200, "")).unwrap().data, Value::Null);
        assert_eq!(decode_raw(exchange(204, "")).unwrap().raw_body, b"");
        assert_eq!(
            decode_raw(exchange(200, "[1]")).unwrap().data,
            serde_json::json!([1])
        );
        assert!(decode_raw(exchange(200, "not json")).is_err());
    }

    #[test]
    fn paths_and_origins_are_checked() {
        assert_eq!(
            resource_path("maps", "a b", "/x").unwrap(),
            "/v1/maps/a%20b/x"
        );
        assert!(resource_path("maps", "a/b", "").is_err());
        assert!(validate_path("/%252e%252e/x").is_err());
        assert!(validate_path("/v1/maps").is_ok());
        assert!(base_origin("http://localhost").is_err());
        assert!(base_origin("http://127.0.0.1:9").unwrap().loopback_http);
        assert!(
            !base_origin("https://api.olostep.com")
                .unwrap()
                .loopback_http
        );
    }
}
