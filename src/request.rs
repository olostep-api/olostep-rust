//! Request models.
//!
//! Each type has a `new` function for its required fields, or a `Default`,
//! and a chainable setter for each optional field. `None` leaves a field out
//! of the request, so `Some(false)`, `Some(0)`, and empty lists are sent as
//! given.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// A string-valued metadata map. It can have at most 50 keys, keys of at
/// most 40 characters, and values of at most 500 characters. The client
/// counts the keys when you create a scrape, a batch, or an item, but not on
/// [`BatchUpdateParams`], because an update can delete keys.
pub type Metadata = BTreeMap<String, String>;

fn metadata<K: Into<String>, V: Into<String>>(pairs: impl IntoIterator<Item = (K, V)>) -> Metadata {
    pairs
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect()
}

/// An output format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Format {
    /// Markdown, `"markdown"`.
    Markdown,
    /// HTML, `"html"`.
    Html,
    /// Plain text, `"text"`. Scrapes only.
    Text,
    /// JSON from a parser or an extraction, `"json"`. Scrapes only.
    Json,
    /// The raw bytes of the page, such as a PDF file, `"raw_bytes"`. Scrapes only.
    RawBytes,
    /// A screenshot, `"screenshot"`. Scrapes only.
    Screenshot,
}

impl Format {
    /// The value sent to the API.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Markdown => "markdown",
            Self::Html => "html",
            Self::Text => "text",
            Self::Json => "json",
            Self::RawBytes => "raw_bytes",
            Self::Screenshot => "screenshot",
        }
    }
}

/// Sets how long the API keeps a stored result.
///
/// The OpenAPI specification lists this field on batches, with periods from
/// `"1d"` to `"365d"` and a default of `"7d"`. On scrapes, crawls, maps,
/// answers, and searches, the field follows the Olostep API reference.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Storage {
    /// A retention period such as `"1d"`. An empty string leaves the API default.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub expires_in: String,
}

impl Storage {
    /// Keeps the result for a period such as `"1d"`.
    pub fn expires_in(period: impl Into<String>) -> Self {
        Self {
            expires_in: period.into(),
        }
    }
}

/// Selects a parser by its ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Parser {
    /// The parser ID.
    pub id: String,
}

impl Parser {
    /// Selects the parser with this ID.
    pub fn new(id: impl Into<String>) -> Self {
        Self { id: id.into() }
    }
}

/// Asks for structured data, described by a JSON schema or a prompt.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LlmExtract {
    /// A JSON schema for the data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schema: Option<Value>,
    /// A prompt that describes the data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
}

setters!(LlmExtract {
    schema: value Value,
    prompt: value String,
});

/// Filters and orders the links found on a page.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct LinksOnPage {
    /// Keep only links that match these patterns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_links: Option<Vec<String>>,
    /// Drop links that match these patterns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclude_links: Option<Vec<String>>,
    /// Order the links by their relevance to this query.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query_to_order_links_by: Option<String>,
}

setters!(LinksOnPage {
    include_links: strings String,
    exclude_links: strings String,
    query_to_order_links_by: value String,
});

/// The CSS selectors that a scrape removes from the page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum RemoveCssSelectors {
    /// The API's default list of selectors. Sent as `"default"`.
    Default,
    /// Remove nothing. Sent as `"none"`.
    None,
    /// Remove the elements that match these selectors. Sent as a JSON array.
    #[serde(untagged)]
    Selectors(Vec<String>),
}

impl RemoveCssSelectors {
    /// Removes the elements that match these selectors.
    pub fn selectors<S: Into<String>>(selectors: impl IntoIterator<Item = S>) -> Self {
        Self::Selectors(selectors.into_iter().map(Into::into).collect())
    }
}

/// The inputs of [`Client::create_scrape`](crate::Client::create_scrape).
///
/// Use [`Client::raw_request`](crate::Client::raw_request) for fields that
/// this type does not model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ScrapeParams {
    /// The page to scrape: an absolute URL that starts with `https://` or
    /// `http://`. Required.
    pub url_to_scrape: String,
    /// Output formats. Must not be empty when set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub formats: Option<Vec<Format>>,
    /// Milliseconds to wait after the page loads, before the scrape.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait_before_scraping: Option<u64>,
    /// A two-letter ISO 3166-1 country code to scrape from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    /// CSS selectors to remove from the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remove_css_selectors: Option<RemoveCssSelectors>,
    /// Removes images from the output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remove_images: Option<bool>,
    /// Class names whose elements are removed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remove_class_names: Option<Vec<String>>,
    /// Page actions. Each one must be a JSON object with a string `type`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<Value>>,
    /// A parser for structured output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parser: Option<Parser>,
    /// Structured extraction with a language model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub llm_extract: Option<LlmExtract>,
    /// Link filters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub links_on_page: Option<LinksOnPage>,
    /// Screenshot settings: a JSON boolean or a JSON object.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screenshot: Option<Value>,
    /// Screen size settings: a JSON object.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen_size: Option<Value>,
    /// A transformer name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transformer: Option<String>,
    /// Your metadata for the scrape.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Metadata>,
    /// How long the API keeps the result. This field follows the Olostep API
    /// reference; the OpenAPI specification does not list it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage: Option<Storage>,
}

impl ScrapeParams {
    /// Scrapes this URL with the default settings.
    pub fn new(url_to_scrape: impl Into<String>) -> Self {
        Self {
            url_to_scrape: url_to_scrape.into(),
            formats: None,
            wait_before_scraping: None,
            country: None,
            remove_css_selectors: None,
            remove_images: None,
            remove_class_names: None,
            actions: None,
            parser: None,
            llm_extract: None,
            links_on_page: None,
            screenshot: None,
            screen_size: None,
            transformer: None,
            metadata: None,
            storage: None,
        }
    }
}

setters!(ScrapeParams {
    formats: list Format,
    wait_before_scraping: number u64,
    country: value String,
    remove_css_selectors: value RemoveCssSelectors,
    remove_images: value bool,
    remove_class_names: strings String,
    actions: list Value,
    parser: value Parser,
    llm_extract: value LlmExtract,
    links_on_page: value LinksOnPage,
    screenshot: value Value,
    screen_size: value Value,
    transformer: value String,
    metadata: pairs Metadata,
    storage: value Storage,
});

/// Your identifier for a batch item: a nonempty string, or any JSON number.
/// The API returns a number as its text, so `7` comes back as `"7"`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
#[non_exhaustive]
pub enum CustomId {
    /// A text identifier. It must not be empty.
    Text(String),
    /// A numeric identifier, such as `7` or `1.25`.
    Number(serde_json::Number),
}

impl From<&str> for CustomId {
    fn from(value: &str) -> Self {
        Self::Text(value.into())
    }
}

impl From<String> for CustomId {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<i64> for CustomId {
    fn from(value: i64) -> Self {
        Self::Number(value.into())
    }
}

impl From<u64> for CustomId {
    fn from(value: u64) -> Self {
        Self::Number(value.into())
    }
}

/// Lets a plain integer literal, such as `custom_id(2)`, select the number form.
///
/// ```
/// let item = olostep::BatchInputItem::new("https://example.com").custom_id(2);
/// # let _ = item;
/// ```
impl From<i32> for CustomId {
    fn from(value: i32) -> Self {
        Self::Number(value.into())
    }
}

impl From<u32> for CustomId {
    fn from(value: u32) -> Self {
        Self::Number(value.into())
    }
}

/// Lets an index from `enumerate()` be a numeric custom ID.
///
/// ```
/// use olostep::{BatchInputItem, BatchParams};
///
/// let urls = ["https://example.com", "https://example.org"];
/// let items = urls
///     .iter()
///     .enumerate()
///     .map(|(i, url)| BatchInputItem::new(*url).custom_id(i));
/// let params = BatchParams::new(items);
/// let body = serde_json::to_value(&params).unwrap();
/// assert_eq!(body["items"][1]["custom_id"], 1);
/// ```
impl From<usize> for CustomId {
    fn from(value: usize) -> Self {
        Self::Number(value.into())
    }
}

/// Lets a signed index or offset be a numeric custom ID.
///
/// ```
/// let item = olostep::BatchInputItem::new("https://example.com").custom_id(-1_isize);
/// assert_eq!(serde_json::to_value(&item).unwrap()["custom_id"], -1);
/// ```
impl From<isize> for CustomId {
    fn from(value: isize) -> Self {
        Self::Number(value.into())
    }
}

impl From<serde_json::Number> for CustomId {
    fn from(value: serde_json::Number) -> Self {
        Self::Number(value)
    }
}

/// One URL of a batch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BatchInputItem {
    /// Your identifier for the item, unique within the batch. `None` lets
    /// the API assign one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_id: Option<CustomId>,
    /// The page to scrape: an absolute URL that starts with `https://` or
    /// `http://`. Required.
    pub url: String,
    /// Your metadata for the item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Metadata>,
}

impl BatchInputItem {
    /// An item for this URL.
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            custom_id: None,
            url: url.into(),
            metadata: None,
        }
    }
}

setters!(BatchInputItem {
    custom_id: value CustomId,
    metadata: pairs Metadata,
});

/// A batch event that a webhook can receive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum WebhookEvent {
    /// The batch finished, `"batch.completed"`.
    #[serde(rename = "batch.completed")]
    BatchCompleted,
    /// The batch made progress, `"batch.progress"`.
    #[serde(rename = "batch.progress")]
    BatchProgress,
}

/// Where the API reports batch events.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
#[non_exhaustive]
pub enum Webhook {
    /// Sends the default events to this URL. Sent as a string.
    Url(String),
    /// Sends the listed events to a URL. Sent as `{"url": ..., "events": [...]}`.
    /// Build it with [`Webhook::events`].
    #[non_exhaustive]
    Events {
        /// The URL that receives the events.
        url: String,
        /// The events to send.
        events: Vec<WebhookEvent>,
    },
}

impl Webhook {
    /// Sends the default events to this URL.
    pub fn url(url: impl Into<String>) -> Self {
        Self::Url(url.into())
    }

    /// Sends the listed events to this URL.
    pub fn events(url: impl Into<String>, events: impl IntoIterator<Item = WebhookEvent>) -> Self {
        Self::Events {
            url: url.into(),
            events: events.into_iter().collect(),
        }
    }
}

/// The inputs of [`Client::create_batch`](crate::Client::create_batch).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BatchParams {
    /// The URLs to scrape. Must not be empty.
    pub items: Vec<BatchInputItem>,
    /// A two-letter ISO 3166-1 country code to scrape from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    /// A parser for structured output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parser: Option<Parser>,
    /// Link filters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub links_on_page: Option<LinksOnPage>,
    /// Your metadata for the batch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Metadata>,
    /// Where the API reports batch events.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webhook: Option<Webhook>,
    /// How long the API keeps the batch results, from `"1d"` to `"365d"`.
    /// The API default is `"7d"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage: Option<Storage>,
}

impl BatchParams {
    /// A batch of these items.
    pub fn new(items: impl IntoIterator<Item = BatchInputItem>) -> Self {
        Self {
            items: items.into_iter().collect(),
            country: None,
            parser: None,
            links_on_page: None,
            metadata: None,
            webhook: None,
            storage: None,
        }
    }
}

setters!(BatchParams {
    country: value String,
    parser: value Parser,
    links_on_page: value LinksOnPage,
    metadata: pairs Metadata,
    webhook: value Webhook,
    storage: value Storage,
});

/// The inputs of [`Client::update_batch`](crate::Client::update_batch): a
/// merge patch for the batch metadata. An empty string value deletes that key.
/// The client checks the length of each key and value, but not the number of
/// keys, because the patch can delete keys. It leaves the key count to the API.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BatchUpdateParams {
    /// The keys to set or, with an empty string, to delete.
    pub metadata: Metadata,
}

impl BatchUpdateParams {
    /// A patch with these key and value pairs.
    pub fn new<K: Into<String>, V: Into<String>>(pairs: impl IntoIterator<Item = (K, V)>) -> Self {
        Self {
            metadata: metadata(pairs),
        }
    }
}

/// The inputs of [`Client::create_crawl`](crate::Client::create_crawl).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CrawlParams {
    /// The first page: an absolute URL that starts with `https://` or
    /// `http://`. Required.
    pub start_url: String,
    /// The most pages to crawl, from 1 to 2^53 - 1. `None` leaves the API default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_pages: Option<u64>,
    /// The most link levels to follow, from 1 to 2^53 - 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_depth: Option<u64>,
    /// Crawl only URLs that match these patterns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_urls: Option<Vec<String>>,
    /// Skip URLs that match these patterns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclude_urls: Option<Vec<String>>,
    /// Follows links to other domains.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_external: Option<bool>,
    /// Follows links to subdomains.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_subdomain: Option<bool>,
    /// Orders pages by their relevance to this query.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_query: Option<String>,
    /// With `search_query`, keeps only the most relevant links per page,
    /// from 1 to 2^53 - 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_n: Option<u64>,
    /// A URL that the API calls when the crawl ends.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webhook: Option<String>,
    /// Ends the crawl after this many seconds, with the pages finished by
    /// then. From 1 to 2^53 - 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
    /// Follows the site's `robots.txt` rules.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follow_robots_txt: Option<bool>,
    /// Scrape settings for each page: a JSON object, such as
    /// `{"formats": ["markdown"]}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scrape_options: Option<Value>,
    /// How long the API keeps the results. This field follows the Olostep
    /// API reference; the OpenAPI specification does not list it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage: Option<Storage>,
}

impl CrawlParams {
    /// Crawls from this URL with the default settings.
    pub fn new(start_url: impl Into<String>) -> Self {
        Self {
            start_url: start_url.into(),
            max_pages: None,
            max_depth: None,
            include_urls: None,
            exclude_urls: None,
            include_external: None,
            include_subdomain: None,
            search_query: None,
            top_n: None,
            webhook: None,
            timeout: None,
            follow_robots_txt: None,
            scrape_options: None,
            storage: None,
        }
    }
}

setters!(CrawlParams {
    max_pages: number u64,
    max_depth: number u64,
    include_urls: strings String,
    exclude_urls: strings String,
    include_external: value bool,
    include_subdomain: value bool,
    search_query: value String,
    top_n: number u64,
    webhook: value String,
    timeout: number u64,
    follow_robots_txt: value bool,
    scrape_options: value Value,
    storage: value Storage,
});

/// The inputs of [`Client::create_map`](crate::Client::create_map).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct MapParams {
    /// The website: an absolute URL that starts with `https://` or
    /// `http://`. Required.
    pub url: String,
    /// Orders URLs by their relevance to this query.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_query: Option<String>,
    /// With `search_query`, keeps only the most relevant URLs, from 1 to 2^53 - 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_n: Option<u64>,
    /// Includes subdomains.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_subdomain: Option<bool>,
    /// Keep only URLs that match these patterns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_urls: Option<Vec<String>>,
    /// Skip URLs that match these patterns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclude_urls: Option<Vec<String>>,
    /// The cursor of a previous map response, to read the next URLs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// How long the API keeps the result. This field follows the Olostep API
    /// reference; the OpenAPI specification does not list it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage: Option<Storage>,
}

impl MapParams {
    /// Maps this website with the default settings.
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            search_query: None,
            top_n: None,
            include_subdomain: None,
            include_urls: None,
            exclude_urls: None,
            cursor: None,
            storage: None,
        }
    }
}

setters!(MapParams {
    search_query: value String,
    top_n: number u64,
    include_subdomain: value bool,
    include_urls: strings String,
    exclude_urls: strings String,
    cursor: value String,
    storage: value Storage,
});

/// The inputs of [`Client::create_answer`](crate::Client::create_answer).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AnswerParams {
    /// The question or task. Required.
    pub task: String,
    /// The shape of the answer: a JSON object, such as `{"capital": ""}`, or
    /// a string that describes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub json_format: Option<Value>,
    /// How long the API keeps the result. This field follows the Olostep API
    /// reference; the OpenAPI specification does not list it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage: Option<Storage>,
}

impl AnswerParams {
    /// Asks this question or task.
    pub fn new(task: impl Into<String>) -> Self {
        Self {
            task: task.into(),
            json_format: None,
            storage: None,
        }
    }
}

setters!(AnswerParams {
    json_format: value Value,
    storage: value Storage,
});

/// A status filter for [`Client::list_batch_items`](crate::Client::list_batch_items).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum BatchItemStatus {
    /// Items that the API scraped. Without a filter, the API also lists only
    /// these.
    Completed,
    /// Items that failed. Only this filter lists them.
    Failed,
}

impl BatchItemStatus {
    /// The value sent in the query string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}

/// The query parameters of [`Client::list_batch_items`](crate::Client::list_batch_items).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct BatchItemsParams {
    /// Lists only items with this status. In practice, `None` lists only
    /// completed items, like [`BatchItemStatus::Completed`]. To find failed
    /// items, list them with [`BatchItemStatus::Failed`].
    pub status: Option<BatchItemStatus>,
    /// The cursor of the previous page. `None` starts at the first page.
    pub cursor: Option<i64>,
    /// The page size, from -(2^53 - 1) to 2^53 - 1, as the specification
    /// allows. The API decides how it treats values below 1.
    pub limit: Option<i64>,
}

setters!(BatchItemsParams {
    status: value BatchItemStatus,
    cursor: number i64,
    limit: number i64,
});

/// The query parameters of [`Client::list_crawl_pages`](crate::Client::list_crawl_pages).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CrawlPagesParams {
    /// The cursor of the previous page. `None` starts at the first page.
    pub cursor: Option<i64>,
    /// The page size, from -(2^53 - 1) to 2^53 - 1, as the specification
    /// allows. The API decides how it treats values below 1.
    pub limit: Option<i64>,
    /// Orders pages by their relevance to this query.
    pub search_query: Option<String>,
    /// Content to include: [`Format::Html`] or [`Format::Markdown`]. The
    /// API deprecates this parameter: use
    /// [`Client::retrieve`](crate::Client::retrieve) with each page's
    /// `retrieve_id` instead.
    pub formats: Vec<Format>,
}

setters!(CrawlPagesParams {
    cursor: number i64,
    limit: number i64,
    search_query: value String,
});

impl CrawlPagesParams {
    /// Sets the `formats` field.
    #[must_use]
    pub fn formats(mut self, formats: impl IntoIterator<Item = Format>) -> Self {
        self.formats = formats.into_iter().collect();
        self
    }
}

/// The inputs of [`Client::retrieve`](crate::Client::retrieve).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RetrieveParams {
    /// The `retrieve_id` of a scrape, batch item, or crawl page. Required.
    pub retrieve_id: String,
    /// The formats to return. Empty returns the API default.
    pub formats: Vec<Format>,
}

impl RetrieveParams {
    /// Reads the content with this `retrieve_id`.
    pub fn new(retrieve_id: impl Into<String>) -> Self {
        Self {
            retrieve_id: retrieve_id.into(),
            formats: Vec::new(),
        }
    }

    /// Sets the `formats` field.
    #[must_use]
    pub fn formats(mut self, formats: impl IntoIterator<Item = Format>) -> Self {
        self.formats = formats.into_iter().collect();
        self
    }
}
