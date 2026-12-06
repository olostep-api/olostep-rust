#![doc = include_str!("../README.md")]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[macro_use]
mod setters;
mod client;
mod error;
mod number;
mod operations;
mod pagination;
mod request;
mod response;
mod search;
mod shape;
mod validate;
mod wait;

pub use client::{
    API_KEY_ENV, ApiResponse, Client, Config, DEFAULT_BASE_URL, DEFAULT_MAX_RESPONSE_BYTES,
    DEFAULT_TIMEOUT, VERSION, path_segment,
};
pub use error::{
    ApiError, DecodeError, Error, PaginationStopReason, Result, TransportError, VisitorError,
};
pub use number::JsonNumber;
pub use pagination::{DEFAULT_MAX_PAGES, PaginationOptions};
pub use request::{
    AnswerParams, BatchInputItem, BatchItemStatus, BatchItemsParams, BatchParams,
    BatchUpdateParams, CrawlPagesParams, CrawlParams, CustomId, Format, LinksOnPage, LlmExtract,
    MapParams, Metadata, Parser, RemoveCssSelectors, RetrieveParams, ScrapeParams, Storage,
    Webhook, WebhookEvent,
};
pub use reqwest::{
    Method,
    header::{HeaderMap, HeaderName, HeaderValue},
};
pub use response::{
    Answer, AnswerResult, Batch, BatchCancellation, BatchError, BatchItem, BatchItemList, Content,
    Crawl, CrawlPage, CrawlPageList, FolderCount, JsonObject, Scrape, ScrapeResult, Search,
    SearchLink, SearchResult, SiteMap, StorageInfo,
};
pub use search::{
    CompanySearchParameters, PeopleSearchParameters, SearchCategory, SearchParams,
    SearchScrapeOptions,
};
pub use wait::WaitOptions;
