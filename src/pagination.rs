//! Walking the pages of batch items and crawl pages.
use crate::{
    ApiResponse, BatchItemList, BatchItemsParams, Client, CrawlPageList, CrawlPagesParams, Error,
    PaginationStopReason, Result,
};
use std::{collections::HashSet, future::Future};

/// The default page budget of a page walk.
pub const DEFAULT_MAX_PAGES: usize = 100;

/// Limits for [`Client::for_each_batch_page`] and [`Client::for_each_crawl_page`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PaginationOptions {
    /// The most pages to read. It must be more than zero. The default is
    /// [`DEFAULT_MAX_PAGES`].
    pub max_pages: usize,
}

impl PaginationOptions {
    /// Reads at most this many pages.
    pub fn max_pages(max_pages: usize) -> Self {
        Self { max_pages }
    }
}

impl Default for PaginationOptions {
    fn default() -> Self {
        Self {
            max_pages: DEFAULT_MAX_PAGES,
        }
    }
}

/// A page with a cursor to the next page.
trait Page {
    /// Whether this page ends the walk although it has a cursor.
    fn is_last(&self) -> bool;
    fn next_cursor(&self) -> Result<Option<i64>>;
}

/// With a status filter that matches nothing, the API returns no items and
/// the cursor 0. An empty page with any other cursor continues.
const EMPTY_FILTER_CURSOR: i64 = 0;

impl Page for BatchItemList {
    fn is_last(&self) -> bool {
        self.items.is_empty() && self.cursor == Some(EMPTY_FILTER_CURSOR)
    }

    fn next_cursor(&self) -> Result<Option<i64>> {
        Ok(self.cursor)
    }
}

impl Page for CrawlPageList {
    fn is_last(&self) -> bool {
        false
    }

    fn next_cursor(&self) -> Result<Option<i64>> {
        CrawlPageList::next_cursor(self)
    }
}

/// Reads pages from a start cursor. A page without a cursor is the last
/// page, and so is an empty batch page with the cursor `0`. The next cursor
/// is read before the visitor runs. A repeated cursor, an invalid cursor, or
/// the end of the budget stops the walk with [`Error::Pagination`].
async fn walk<P, Fetch, Fut, Visit>(
    start: Option<i64>,
    options: PaginationOptions,
    mut fetch: Fetch,
    mut visit: Visit,
) -> Result<()>
where
    P: Page,
    Fetch: FnMut(Option<i64>) -> Fut,
    Fut: Future<Output = Result<ApiResponse<P>>>,
    Visit: FnMut(&ApiResponse<P>) -> Result<()>,
{
    if options.max_pages == 0 {
        return Err(Error::invalid("max_pages must be positive"));
    }
    let mut cursor = start;
    let mut seen: HashSet<i64> = start.into_iter().collect();
    for _ in 0..options.max_pages {
        let response = fetch(cursor).await?;
        let next = response.data.next_cursor();
        let last = response.data.is_last();
        visit(&response)?;
        let Some(next) = next? else {
            return Ok(());
        };
        if last {
            return Ok(());
        }
        if !seen.insert(next) {
            return Err(Error::Pagination {
                reason: PaginationStopReason::RepeatedCursor,
                next_cursor: Some(next),
            });
        }
        cursor = Some(next);
    }
    Err(Error::Pagination {
        reason: PaginationStopReason::BudgetExhausted,
        next_cursor: cursor,
    })
}

impl Client {
    /// Calls `visit` for each page of the finished items of a batch, from
    /// `params.cursor` to the last page.
    ///
    /// In practice, the API lists only completed items without a status
    /// filter. To find failed items, walk again with
    /// [`BatchItemStatus::Failed`](crate::BatchItemStatus::Failed).
    ///
    /// A page without a cursor is the last page. An empty page with the
    /// cursor `0` is also the last page: the API returns it when a status
    /// filter matches nothing. An empty page with another cursor continues
    /// to that cursor. The walk reads the items that exist now and does not
    /// wait for the batch; call
    /// [`Client::wait_for_batch`] first for a stable list. To stop the walk,
    /// return an error from `visit`, such as `Err(Error::visitor(...))`; the
    /// walk returns it. A repeated cursor or the end of the page budget
    /// returns [`Error::Pagination`] with the cursor to continue from. The
    /// visitor is synchronous: to do async work, send the items to a bounded
    /// channel. To cancel the walk, drop the future.
    pub async fn for_each_batch_page<F>(
        &self,
        id: &str,
        params: BatchItemsParams,
        options: PaginationOptions,
        visit: F,
    ) -> Result<()>
    where
        F: FnMut(&ApiResponse<BatchItemList>) -> Result<()>,
    {
        let start = params.cursor;
        let fetch = |cursor| {
            let mut page = params.clone();
            page.cursor = cursor;
            async move { self.list_batch_items(id, &page).await }
        };
        walk(start, options, fetch, visit).await
    }

    /// Calls `visit` for each page of the pages that a crawl finished. It
    /// works like [`Client::for_each_batch_page`]. A cursor that is not a
    /// whole number stops the walk with
    /// [`PaginationStopReason::InvalidCursor`], after `visit` saw that page.
    pub async fn for_each_crawl_page<F>(
        &self,
        id: &str,
        params: CrawlPagesParams,
        options: PaginationOptions,
        visit: F,
    ) -> Result<()>
    where
        F: FnMut(&ApiResponse<CrawlPageList>) -> Result<()>,
    {
        let start = params.cursor;
        let fetch = |cursor| {
            let mut page = params.clone();
            page.cursor = cursor;
            async move { self.list_crawl_pages(id, &page).await }
        };
        walk(start, options, fetch, visit).await
    }
}
