//! Response models, one for each kind of resource.
//!
//! Each type follows the response schema of the API specification. A field
//! that the specification requires is not an `Option`; if it is missing or
//! `null`, the method returns [`Error::Decode`](crate::Error::Decode).
//! Fields that the specification declares have typed fields, and their JSON
//! types are checked. Members of JSON maps such as `metadata` stay raw
//! JSON. Integers are read exactly, so `3.0` is `3` and `2.5` is an error. Fields that the specification does not declare stay
//! in [`ApiResponse::raw_json`](crate::ApiResponse::raw_json).
use crate::{JsonNumber, number, shape};
use serde::{Deserialize, Serialize};
use serde_json::{Map as JsonMap, Number, Value};

/// A JSON object.
pub type JsonObject = JsonMap<String, Value>;

/// How long the API keeps a stored result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct StorageInfo {
    /// The retention period, such as `"1d"`.
    pub expires_in: String,
}

/// A scrape, from [`Client::create_scrape`](crate::Client::create_scrape)
/// or [`Client::get_scrape`](crate::Client::get_scrape).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Scrape {
    /// The scrape ID.
    pub id: String,
    /// The object type, `"scrape"`.
    pub object: String,
    /// When the API created the scrape, as a Unix timestamp in seconds.
    #[serde(deserialize_with = "number::safe_int")]
    pub created: i64,
    /// The scraped URL.
    pub url: String,
    /// The ID to pass to [`Client::retrieve`](crate::Client::retrieve).
    pub retrieve_id: String,
    /// The scraped content.
    #[serde(deserialize_with = "shape::object")]
    pub result: ScrapeResult,
    /// Your metadata.
    pub metadata: Option<JsonObject>,
}

/// The content of a scrape. Each format is `None` unless you asked for it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ScrapeResult {
    /// The HTML content.
    pub html_content: Option<String>,
    /// The Markdown content.
    pub markdown_content: Option<String>,
    /// The plain text content.
    pub text_content: Option<String>,
    /// The JSON content, as a string.
    pub json_content: Option<String>,
    /// A URL of the HTML content, for large results.
    pub html_hosted_url: Option<String>,
    /// A URL of the Markdown content, for large results.
    pub markdown_hosted_url: Option<String>,
    /// A URL of the text content, for large results.
    pub text_hosted_url: Option<String>,
    /// A URL of the JSON content, for large results.
    pub json_hosted_url: Option<String>,
    /// A URL of the screenshot.
    pub screenshot_hosted_url: Option<String>,
    /// The links on the page, as raw JSON.
    pub links_on_page: Option<Vec<Value>>,
    /// Metadata of the page, such as its title.
    pub page_metadata: Option<JsonObject>,
}

/// A batch, from [`Client::create_batch`](crate::Client::create_batch),
/// [`Client::get_batch`](crate::Client::get_batch), or
/// [`Client::update_batch`](crate::Client::update_batch).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Batch {
    /// The batch ID.
    pub id: String,
    /// The object type, `"batch"`.
    pub object: String,
    /// The job status, such as `"in_progress"` or `"completed"`.
    pub status: String,
    /// When the API created the batch, as a Unix timestamp.
    pub created: Number,
    /// When the batch finished, as a Unix timestamp.
    pub completed_at: Option<Number>,
    /// The number of URLs in the batch.
    #[serde(deserialize_with = "number::safe_int")]
    pub total_urls: i64,
    /// The number of finished URLs.
    #[serde(deserialize_with = "number::safe_int")]
    pub completed_urls: i64,
    /// The number of retried URLs.
    #[serde(default, deserialize_with = "number::option_safe_int")]
    pub number_retried: Option<i64>,
    /// The parser ID, if any.
    pub parser: Option<String>,
    /// The country code, if any.
    pub country: Option<String>,
    /// When the batch started.
    pub start_date: Option<String>,
    /// Your metadata.
    pub metadata: Option<JsonObject>,
    /// The webhook URL, if any.
    pub webhook: Option<String>,
    /// The completion window.
    pub completion_window: Option<String>,
    /// The credits that the batch used.
    pub credits_consumed: Option<Number>,
    /// The cost in US dollars.
    pub cost_usd: Option<Number>,
    /// A warning from the API.
    pub warning: Option<String>,
    /// Set when the API could not write some results to storage.
    #[serde(default, deserialize_with = "shape::option_object")]
    pub error: Option<BatchError>,
}

/// An error on a batch, such as results that the API could not write to
/// storage.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BatchError {
    /// The error type, such as `"storage_write_failed"`. Its JSON name is
    /// `type`.
    #[serde(rename = "type")]
    pub kind: String,
    /// A description of the error.
    pub message: String,
}

/// The result of [`Client::cancel_batch`](crate::Client::cancel_batch).
/// Each count is from 0 to 2^53 - 1; a negative count is a decode error.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BatchCancellation {
    /// The number of items in the batch.
    #[serde(deserialize_with = "number::non_negative_int")]
    pub total_count: i64,
    /// The number of items that were already done.
    #[serde(deserialize_with = "number::non_negative_int")]
    pub done_count: i64,
    /// The number of items that were running and can still finish.
    #[serde(deserialize_with = "number::non_negative_int")]
    pub in_flight_count: i64,
    /// The number of items that the API canceled.
    #[serde(deserialize_with = "number::non_negative_int")]
    pub canceled_count: i64,
}

/// One page of [`Client::list_batch_items`](crate::Client::list_batch_items).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BatchItemList {
    /// The batch ID.
    pub id: String,
    /// The object type, `"batch"`.
    pub object: String,
    /// The batch status.
    pub status: String,
    /// The items on this page.
    #[serde(deserialize_with = "shape::objects")]
    pub items: Vec<BatchItem>,
    /// The number of items on this page.
    #[serde(deserialize_with = "number::safe_int")]
    pub items_count: i64,
    /// The cursor of the next page. `None` on the last page.
    #[serde(default, deserialize_with = "number::option_safe_int")]
    pub cursor: Option<i64>,
}

/// One finished item of a batch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct BatchItem {
    /// Your identifier for the item, always as text: a numeric request ID of
    /// `7` comes back as `"7"`. Items without one get an ID from the API.
    pub custom_id: String,
    /// The ID to pass to [`Client::retrieve`](crate::Client::retrieve).
    pub retrieve_id: String,
    /// The scraped URL.
    pub url: String,
    /// Your metadata for the item.
    pub metadata: Option<JsonObject>,
}

/// A crawl, from [`Client::create_crawl`](crate::Client::create_crawl) or
/// [`Client::get_crawl`](crate::Client::get_crawl).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Crawl {
    /// The crawl ID.
    pub id: String,
    /// The object type, `"crawl"`.
    pub object: String,
    /// The job status, such as `"in_progress"` or `"completed"`.
    pub status: String,
    /// When the API created the crawl, as a Unix timestamp.
    pub created: Number,
    /// When the crawl started.
    pub start_date: Option<String>,
    /// The first URL.
    pub start_url: String,
    /// The page limit.
    pub max_pages: Option<Number>,
    /// The depth limit.
    pub max_depth: Option<Number>,
    /// The URL patterns to skip.
    pub exclude_urls: Option<Vec<String>>,
    /// The URL patterns to crawl.
    pub include_urls: Option<Vec<String>>,
    /// Whether the crawl follows links to other domains.
    pub include_external: Option<bool>,
    /// The query that orders the pages.
    pub search_query: Option<String>,
    /// The number of links per page, with a search query.
    pub top_n: Option<Number>,
    /// The current link depth.
    pub current_depth: Option<Number>,
    /// The number of finished pages.
    pub pages_count: Option<Number>,
    /// The webhook URL, if any.
    pub webhook: Option<String>,
    /// The webhook URL, if any, under its other name.
    pub webhook_url: Option<String>,
    /// Whether the crawl follows `robots.txt`.
    pub follow_robots_txt: Option<bool>,
    /// The credits that the crawl used.
    pub credits_consumed: Option<Number>,
    /// The cost in US dollars.
    pub cost_usd: Option<Number>,
    /// How long the API keeps the results.
    #[serde(default, deserialize_with = "shape::option_object")]
    pub storage: Option<StorageInfo>,
}

/// One page of [`Client::list_crawl_pages`](crate::Client::list_crawl_pages).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CrawlPageList {
    /// The crawl ID.
    pub crawl_id: Option<String>,
    /// The object type, `"crawl"`.
    pub object: String,
    /// The crawl status.
    pub status: String,
    /// The query that orders the pages, if any.
    pub search_query: Option<String>,
    /// The number of pages that the crawl finished.
    pub pages_count: Number,
    /// The pages on this page of results.
    #[serde(deserialize_with = "shape::objects")]
    pub pages: Vec<CrawlPage>,
    /// Lists of external and failed URLs.
    pub metadata: Option<JsonObject>,
    /// The cursor of the next page, as the API wrote it. The API documents it
    /// as a number; [`CrawlPageList::next_cursor`] converts it.
    pub cursor: Option<JsonNumber>,
}

impl CrawlPageList {
    /// Returns the cursor as an integer that
    /// [`CrawlPagesParams::cursor`](crate::CrawlPagesParams::cursor) accepts.
    /// Whole numbers written as `2.0` or `2e0` are accepted. A cursor with a
    /// fraction, even a tiny one such as `2.0000000000000001`, or outside
    /// -(2^53 - 1) to 2^53 - 1, gives [`Error::Pagination`](crate::Error::Pagination)
    /// with [`PaginationStopReason::InvalidCursor`](crate::PaginationStopReason::InvalidCursor).
    pub fn next_cursor(&self) -> crate::Result<Option<i64>> {
        match &self.cursor {
            None => Ok(None),
            Some(cursor) => cursor
                .as_safe_integer()
                .map(Some)
                .ok_or(crate::Error::Pagination {
                    reason: crate::PaginationStopReason::InvalidCursor,
                    next_cursor: None,
                }),
        }
    }
}

/// One page that a crawl finished.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CrawlPage {
    /// The page ID.
    pub id: String,
    /// The ID to pass to [`Client::retrieve`](crate::Client::retrieve).
    pub retrieve_id: String,
    /// The page URL.
    pub url: String,
    /// Whether the page is on another domain.
    pub is_external: Option<bool>,
    /// The HTML content, when requested with the deprecated `formats`.
    pub html_content: Option<String>,
    /// The Markdown content, when requested with the deprecated `formats`.
    pub markdown_content: Option<String>,
}

/// A map of a website, from [`Client::create_map`](crate::Client::create_map)
/// or [`Client::get_map`](crate::Client::get_map).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SiteMap {
    /// The map ID.
    pub id: String,
    /// The number of URLs.
    #[serde(deserialize_with = "number::safe_int")]
    pub urls_count: i64,
    /// The URLs.
    pub urls: Vec<String>,
    /// The cursor for the next URLs, if there are more. Pass it to
    /// [`MapParams::cursor`](crate::MapParams::cursor).
    pub cursor: Option<String>,
    /// The credits that the map used.
    pub credits_consumed: Option<Number>,
    /// The cost in US dollars.
    pub cost_usd: Option<Number>,
    /// The mapped website.
    pub url: Option<String>,
    /// When the API created the map.
    pub created_at: Option<String>,
    /// The number of URLs in each folder.
    #[serde(default, deserialize_with = "shape::option_objects")]
    pub folder_count: Option<Vec<FolderCount>>,
    /// How long the API keeps the result.
    #[serde(default, deserialize_with = "shape::option_object")]
    pub storage: Option<StorageInfo>,
}

/// The number of URLs in one folder of a map.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct FolderCount {
    /// The folder path.
    pub folder: String,
    /// The number of URLs.
    pub count: Number,
}

/// An answer, from [`Client::create_answer`](crate::Client::create_answer)
/// or [`Client::get_answer`](crate::Client::get_answer).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Answer {
    /// The answer ID.
    pub id: String,
    /// The object type.
    pub object: String,
    /// When the API created the answer, as a Unix timestamp.
    pub created: Number,
    /// The question or task.
    pub task: String,
    /// Your metadata.
    pub metadata: Option<JsonObject>,
    /// The answer.
    #[serde(default, deserialize_with = "shape::option_object")]
    pub result: Option<AnswerResult>,
    /// How long the API keeps the result.
    #[serde(default, deserialize_with = "shape::option_object")]
    pub storage: Option<StorageInfo>,
}

/// The content of an answer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct AnswerResult {
    /// The answer as a JSON string, in the shape of `json_format`.
    pub json_content: Option<String>,
    /// A URL of the JSON content, for large results.
    pub json_hosted_url: Option<String>,
    /// The URLs that the answer used.
    pub sources: Option<Vec<String>>,
}

/// A search, from [`Client::create_search`](crate::Client::create_search)
/// or [`Client::get_search`](crate::Client::get_search).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Search {
    /// The search ID.
    pub id: String,
    /// The object type.
    pub object: Option<String>,
    /// When the API created the search, as a Unix timestamp.
    pub created: Number,
    /// Your metadata.
    pub metadata: Option<JsonObject>,
    /// The query. A people or companies search without a query has `""`.
    pub query: String,
    /// The credits that the search used.
    pub credits_consumed: Option<Number>,
    /// How long the API keeps the result.
    #[serde(default, deserialize_with = "shape::option_object")]
    pub storage: Option<StorageInfo>,
    /// The results.
    #[serde(default, deserialize_with = "shape::option_object")]
    pub result: Option<SearchResult>,
}

/// The results of a search.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SearchResult {
    /// The results as a JSON string.
    pub json_content: Option<String>,
    /// A URL of the JSON content, for large results.
    pub json_hosted_url: Option<String>,
    /// Web results. An absent list and `null` are both empty.
    #[serde(default, deserialize_with = "shape::objects_or_null")]
    pub links: Vec<SearchLink>,
    /// People results. Each one is a JSON object. An absent list and `null`
    /// are both empty.
    #[serde(default, deserialize_with = "shape::list_or_null")]
    pub people: Vec<JsonObject>,
    /// Company results. Each one is a JSON object. An absent list and
    /// `null` are both empty.
    #[serde(default, deserialize_with = "shape::list_or_null")]
    pub companies: Vec<JsonObject>,
    /// The people or company filters that the API used.
    pub parameters: Option<JsonObject>,
    /// Whether the results are too large to return inline.
    pub size_exceeded: Option<bool>,
    /// The credits that the search used.
    pub credits_consumed: Option<Number>,
}

/// One web result of a search.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SearchLink {
    /// The result URL.
    pub url: String,
    /// The page title, if known.
    pub title: Option<String>,
    /// A short description of the page, if known.
    pub description: Option<String>,
    /// When the page was published, if known.
    pub published_at: Option<String>,
    /// The Markdown content, when the search scraped the page.
    pub markdown_content: Option<String>,
    /// The HTML content, when the search scraped the page.
    pub html_content: Option<String>,
}

/// Stored content that [`Client::retrieve`](crate::Client::retrieve)
/// returns. JSON content stays a string.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Content {
    /// The Markdown content.
    pub markdown_content: Option<String>,
    /// The HTML content.
    pub html_content: Option<String>,
    /// The JSON content, as a string.
    pub json_content: Option<String>,
    /// A URL of the JSON content.
    pub json_url: Option<String>,
    /// The network calls of the page, as JSON objects.
    pub network_calls: Option<Vec<JsonObject>>,
    /// A URL of the screenshot.
    pub screenshot_hosted_url: Option<String>,
    /// `Some(true)` when the API reports success, or `None` when the
    /// response does not say. The specification allows only `true`, so
    /// `false` or `null` gives [`Error::Decode`](crate::Error::Decode).
    #[serde(
        default,
        deserialize_with = "shape::true_if_present",
        skip_serializing_if = "Option::is_none"
    )]
    pub success: Option<bool>,
    /// A URL of the HTML content, for large results.
    pub html_hosted_url: Option<String>,
    /// A URL of the Markdown content, for large results.
    pub markdown_hosted_url: Option<String>,
    /// A URL of the JSON content, for large results.
    pub json_hosted_url: Option<String>,
    /// The raw bytes of the page, Base64-encoded.
    pub raw_base64_encoded_data: Option<String>,
    /// A URL of the raw bytes.
    pub raw_bytes_hosted_url: Option<String>,
    /// Whether the content is too large to return inline.
    pub size_exceeded: Option<bool>,
}
