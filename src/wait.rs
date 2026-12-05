//! Waiting for batches and crawls.
use crate::{ApiResponse, Batch, Client, Crawl, Error, Result};
use std::{future::Future, time::Duration};

const STATUS_COMPLETED: &str = "completed";
const STATUS_IN_PROGRESS: &str = "in_progress";

/// Local limits for [`Client::wait_for_batch`] and [`Client::wait_for_crawl`].
///
/// Both values must be more than zero. They do not change how long the job
/// runs on the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct WaitOptions {
    /// The deadline of the whole wait, counted from the first poll of the
    /// future (normally when you `.await` it). It covers every status
    /// request and every pause. See [`Client::wait_for_batch`].
    pub max_wait: Duration,
    /// The pause between two status requests.
    pub poll_interval: Duration,
}

impl WaitOptions {
    /// Creates wait options with a deadline and a pause between requests.
    pub fn new(max_wait: Duration, poll_interval: Duration) -> Self {
        Self {
            max_wait,
            poll_interval,
        }
    }
}

/// A job whose status a wait reads.
trait Job {
    fn status(&self) -> &str;
}

impl Job for Batch {
    fn status(&self) -> &str {
        &self.status
    }
}

impl Job for Crawl {
    fn status(&self) -> &str {
        &self.status
    }
}

impl Client {
    /// Reads the batch until its status is `completed`.
    ///
    /// It sends only GET requests. It returns [`Error::WaitTimeout`] when
    /// [`WaitOptions::max_wait`] passes, [`Error::UnexpectedJobState`] for a
    /// status other than `completed` or `in_progress`, and the request error
    /// when a status request fails.
    ///
    /// The deadline is cooperative. Tokio checks it while the wait waits for
    /// the network or a pause, and then stops the wait at once, even during a
    /// request. Decoding a response is synchronous, so a wait can end a little
    /// after the deadline with a result.
    ///
    /// To cancel the wait, drop the future, for example with
    /// `tokio::time::timeout` or `tokio::select!`. Neither an error nor a
    /// dropped future cancels the batch on the server. Use
    /// [`Client::cancel_batch`] for that.
    pub async fn wait_for_batch(
        &self,
        id: &str,
        options: WaitOptions,
    ) -> Result<ApiResponse<Batch>> {
        wait_for(id, options, || self.get_batch(id)).await
    }

    /// Reads the crawl until its status is `completed`. It works like
    /// [`Client::wait_for_batch`].
    pub async fn wait_for_crawl(
        &self,
        id: &str,
        options: WaitOptions,
    ) -> Result<ApiResponse<Crawl>> {
        wait_for(id, options, || self.get_crawl(id)).await
    }
}

async fn wait_for<J, Get, Fut>(
    id: &str,
    options: WaitOptions,
    mut get: Get,
) -> Result<ApiResponse<J>>
where
    J: Job,
    Get: FnMut() -> Fut,
    Fut: Future<Output = Result<ApiResponse<J>>>,
{
    if options.max_wait.is_zero() || options.poll_interval.is_zero() {
        return Err(Error::invalid(
            "wait budget and poll interval must be positive",
        ));
    }
    let poll = async {
        loop {
            let response = get().await?;
            match response.data.status() {
                STATUS_COMPLETED => return Ok(response),
                STATUS_IN_PROGRESS => tokio::time::sleep(options.poll_interval).await,
                other => {
                    return Err(Error::UnexpectedJobState {
                        job_id: id.into(),
                        state: other.into(),
                        raw_body: response.raw_body,
                    });
                }
            }
        }
    };
    tokio::time::timeout(options.max_wait, poll)
        .await
        .unwrap_or_else(|_| Err(Error::WaitTimeout { job_id: id.into() }))
}
