//! The typed operations on scrapes, batches, crawls, maps, answers, and
//! stored content.
use crate::{
    Answer, AnswerParams, ApiResponse, Batch, BatchCancellation, BatchItemList, BatchItemsParams,
    BatchParams, BatchUpdateParams, Client, Content, Crawl, CrawlPageList, CrawlPagesParams,
    CrawlParams, MapParams, Result, RetrieveParams, Scrape, ScrapeParams, SiteMap,
    client::{Call, collection_path, resource_path},
};
use reqwest::Method;
use serde::{Serialize, de::DeserializeOwned};

pub(crate) const SCRAPES: &str = "scrapes";
pub(crate) const BATCHES: &str = "batches";
pub(crate) const CRAWLS: &str = "crawls";
pub(crate) const MAPS: &str = "maps";
pub(crate) const ANSWERS: &str = "answers";
pub(crate) const SEARCHES: &str = "searches";
const RETRIEVE: &str = "retrieve";
const ITEMS_SUFFIX: &str = "/items";
const PAGES_SUFFIX: &str = "/pages";
const CANCEL_SUFFIX: &str = "/cancel";

const QUERY_STATUS: &str = "status";
const QUERY_CURSOR: &str = "cursor";
const QUERY_LIMIT: &str = "limit";
const QUERY_FORMATS: &str = "formats";
const QUERY_SEARCH: &str = "search_query";
const QUERY_RETRIEVE_ID: &str = "retrieve_id";

impl Client {
    async fn create<P: Serialize, T: DeserializeOwned>(
        &self,
        collection: &str,
        params: &P,
    ) -> Result<ApiResponse<T>> {
        let path = collection_path(collection);
        self.call(Call::send(Method::POST, &path, Some(params))?)
            .await
    }

    async fn get_by_id<T: DeserializeOwned>(
        &self,
        collection: &str,
        id: &str,
    ) -> Result<ApiResponse<T>> {
        let path = resource_path(collection, id, "")?;
        self.call(Call::get(&path, &[])).await
    }

    /// Scrapes one URL and returns the result.
    pub async fn create_scrape(&self, params: &ScrapeParams) -> Result<ApiResponse<Scrape>> {
        params.validate()?;
        self.create(SCRAPES, params).await
    }

    /// Reads a scrape by its ID.
    pub async fn get_scrape(&self, id: &str) -> Result<ApiResponse<Scrape>> {
        self.get_by_id(SCRAPES, id).await
    }

    /// Starts a batch of URLs. It returns when the API accepted the batch;
    /// use [`Client::wait_for_batch`] to wait for the result.
    pub async fn create_batch(&self, params: &BatchParams) -> Result<ApiResponse<Batch>> {
        params.validate()?;
        self.create(BATCHES, params).await
    }

    /// Reads a batch by its ID.
    pub async fn get_batch(&self, id: &str) -> Result<ApiResponse<Batch>> {
        self.get_by_id(BATCHES, id).await
    }

    /// Changes the metadata of a batch. An empty string value deletes that key.
    pub async fn update_batch(
        &self,
        id: &str,
        params: &BatchUpdateParams,
    ) -> Result<ApiResponse<Batch>> {
        params.validate()?;
        let path = resource_path(BATCHES, id, "")?;
        self.call(Call::send(Method::PATCH, &path, Some(params))?)
            .await
    }

    /// Cancels the items of a batch that have not started. Items that are
    /// running can still finish. The client sends this POST once and never
    /// retries it.
    pub async fn cancel_batch(&self, id: &str) -> Result<ApiResponse<BatchCancellation>> {
        let path = resource_path(BATCHES, id, CANCEL_SUFFIX)?;
        self.call(Call::send(Method::POST, &path, None::<&()>)?)
            .await
    }

    /// Reads one page of the finished items of a batch. See
    /// [`Client::for_each_batch_page`] to read every page.
    pub async fn list_batch_items(
        &self,
        id: &str,
        params: &BatchItemsParams,
    ) -> Result<ApiResponse<BatchItemList>> {
        params.validate()?;
        let path = resource_path(BATCHES, id, ITEMS_SUFFIX)?;
        let mut query = Vec::new();
        if let Some(status) = params.status {
            query.push((QUERY_STATUS.into(), status.as_str().into()));
        }
        if let Some(cursor) = params.cursor {
            query.push((QUERY_CURSOR.into(), cursor.to_string()));
        }
        if let Some(limit) = params.limit {
            query.push((QUERY_LIMIT.into(), limit.to_string()));
        }
        self.call(Call::get(&path, &query)).await
    }

    /// Starts a crawl. It returns when the API accepted the crawl; use
    /// [`Client::wait_for_crawl`] to wait for the result.
    pub async fn create_crawl(&self, params: &CrawlParams) -> Result<ApiResponse<Crawl>> {
        params.validate()?;
        self.create(CRAWLS, params).await
    }

    /// Reads a crawl by its ID.
    pub async fn get_crawl(&self, id: &str) -> Result<ApiResponse<Crawl>> {
        self.get_by_id(CRAWLS, id).await
    }

    /// Reads one page of the pages that a crawl finished. See
    /// [`Client::for_each_crawl_page`] to read every page.
    pub async fn list_crawl_pages(
        &self,
        id: &str,
        params: &CrawlPagesParams,
    ) -> Result<ApiResponse<CrawlPageList>> {
        params.validate()?;
        let path = resource_path(CRAWLS, id, PAGES_SUFFIX)?;
        let mut query = Vec::new();
        if let Some(cursor) = params.cursor {
            query.push((QUERY_CURSOR.into(), cursor.to_string()));
        }
        if let Some(limit) = params.limit {
            query.push((QUERY_LIMIT.into(), limit.to_string()));
        }
        if let Some(search) = &params.search_query {
            query.push((QUERY_SEARCH.into(), search.clone()));
        }
        for format in &params.formats {
            query.push((QUERY_FORMATS.into(), format.as_str().into()));
        }
        self.call(Call::get(&path, &query)).await
    }

    /// Lists the URLs of a website.
    pub async fn create_map(&self, params: &MapParams) -> Result<ApiResponse<SiteMap>> {
        params.validate()?;
        self.create(MAPS, params).await
    }

    /// Reads a map by its ID.
    pub async fn get_map(&self, id: &str) -> Result<ApiResponse<SiteMap>> {
        self.get_by_id(MAPS, id).await
    }

    /// Asks the API to research and answer a task.
    pub async fn create_answer(&self, params: &AnswerParams) -> Result<ApiResponse<Answer>> {
        params.validate()?;
        self.create(ANSWERS, params).await
    }

    /// Reads an answer by its ID.
    pub async fn get_answer(&self, id: &str) -> Result<ApiResponse<Answer>> {
        self.get_by_id(ANSWERS, id).await
    }

    /// Reads stored content by its `retrieve_id`.
    pub async fn retrieve(&self, params: &RetrieveParams) -> Result<ApiResponse<Content>> {
        params.validate()?;
        let path = collection_path(RETRIEVE);
        let mut query = vec![(QUERY_RETRIEVE_ID.into(), params.retrieve_id.clone())];
        for format in &params.formats {
            query.push((QUERY_FORMATS.into(), format.as_str().into()));
        }
        self.call(Call::get(&path, &query)).await
    }
}
