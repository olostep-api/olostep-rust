//! Waiting for jobs and walking result pages.
mod common;

use common::{Mock, Reply};
use olostep::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn quick() -> WaitOptions {
    WaitOptions::new(Duration::from_secs(2), Duration::from_millis(1))
}

#[tokio::test]
async fn a_wait_reads_until_completed() {
    let mock = Mock::new(|n, _| {
        Reply::json(common::batch(if n < 2 {
            "in_progress"
        } else {
            "completed"
        }))
    });
    let response = mock
        .client()
        .wait_for_batch("batch_x", quick())
        .await
        .unwrap();
    assert_eq!(response.data.status, "completed");
    let requests = mock.requests();
    assert_eq!(requests.len(), 3);
    assert!(
        requests
            .iter()
            .all(|r| r.method == "GET" && r.path() == "/v1/batches/batch_x")
    );

    let crawl = Mock::new(|n, _| {
        Reply::json(common::crawl(if n == 0 {
            "in_progress"
        } else {
            "completed"
        }))
    });
    let response = crawl
        .client()
        .wait_for_crawl("crawl_x", quick())
        .await
        .unwrap();
    assert_eq!(response.data.start_url, "https://example.com");
    assert!(
        crawl
            .requests()
            .iter()
            .all(|r| r.path() == "/v1/crawls/crawl_x")
    );
}

#[tokio::test]
async fn a_wait_stops_on_an_unknown_state_or_a_failed_request() {
    let unknown = Mock::new(|_, _| Reply::json(common::crawl("future_state")));
    let error = unknown
        .client()
        .wait_for_crawl("crawl_x", quick())
        .await
        .unwrap_err();
    assert!(
        matches!(error, Error::UnexpectedJobState { ref job_id, ref state, ref raw_body, .. } if job_id == "crawl_x" && state == "future_state" && serde_json::from_slice::<Value>(raw_body).unwrap()["id"] == "crawl_x")
    );
    assert_eq!(unknown.count(), 1);

    let failed = Mock::new(|_, _| {
        let mut body = common::batch("failed");
        body["error"] = json!({"type": "storage_write_failed", "message": "write failed"});
        Reply::json(body)
    });
    let Error::UnexpectedJobState { raw_body, .. } = failed
        .client()
        .wait_for_batch("batch_x", quick())
        .await
        .unwrap_err()
    else {
        panic!("a failed batch must stop the wait with UnexpectedJobState");
    };
    let batch: olostep::Batch = serde_json::from_slice(&raw_body).unwrap();
    let batch_error = batch.error.unwrap();
    assert_eq!(batch_error.kind, "storage_write_failed");
    assert_eq!(batch_error.message, "write failed");

    // The body stays byte for byte, so a number that a JSON value would round
    // comes back exact.
    let exact = Mock::new(|_, _| {
        Reply::bytes(
            200,
            r#"{"id":"batch_x","object":"batch","status":"failed","created":1,"total_urls":9007199254740991.0,"completed_urls":0}"#,
        )
    });
    let Error::UnexpectedJobState { raw_body, .. } = exact
        .client()
        .wait_for_batch("batch_x", quick())
        .await
        .unwrap_err()
    else {
        panic!("a failed batch must stop the wait with UnexpectedJobState");
    };
    let batch: olostep::Batch = serde_json::from_slice(&raw_body).unwrap();
    assert_eq!(batch.total_urls, 9_007_199_254_740_991);

    let missing = Mock::new(|_, _| Reply::json(json!({"id": "b", "object": "batch"})));
    assert!(matches!(
        missing.client().wait_for_batch("b", quick()).await,
        Err(Error::Decode(_))
    ));

    let failing = Mock::new(|_, _| Reply::bytes(503, "busy"));
    let error = failing
        .client()
        .wait_for_batch("batch_x", quick())
        .await
        .unwrap_err();
    assert_eq!(error.status(), Some(503));
    assert_eq!(failing.count(), 1);

    let refusing = common::refusing();
    for options in [
        WaitOptions::new(Duration::ZERO, Duration::from_millis(1)),
        WaitOptions::new(Duration::from_secs(1), Duration::ZERO),
    ] {
        let error = refusing
            .client()
            .wait_for_batch("batch_x", options)
            .await
            .unwrap_err();
        assert!(matches!(error, Error::Validation(_)));
    }
    assert!(matches!(
        refusing.client().wait_for_batch("a/b", quick()).await,
        Err(Error::Validation(_))
    ));
    assert_eq!(refusing.count(), 0);
}

#[tokio::test]
async fn the_wait_deadline_covers_requests_and_pauses() {
    // The deadline passes during a slow status request.
    let slow = Mock::new(|_, _| {
        Reply::json(common::batch("in_progress")).delayed(Duration::from_millis(500))
    });
    let start = Instant::now();
    let error = slow
        .client()
        .wait_for_batch(
            "batch_x",
            WaitOptions::new(Duration::from_millis(50), Duration::from_millis(1)),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, Error::WaitTimeout { ref job_id, .. } if job_id == "batch_x"));
    assert!(error.is_timeout());
    assert!(start.elapsed() < Duration::from_millis(400));

    // The deadline passes during the pause between two requests.
    let paused = Mock::new(|_, _| Reply::json(common::crawl("in_progress")));
    let start = Instant::now();
    let error = paused
        .client()
        .wait_for_crawl(
            "crawl_x",
            WaitOptions::new(Duration::from_millis(80), Duration::from_secs(10)),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, Error::WaitTimeout { .. }));
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(paused.count(), 1);
}

#[tokio::test]
async fn dropping_a_wait_cancels_it() {
    // The server signals the first status request; the test drops the wait
    // only after that signal, so at least one poll reached the server.
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    let ready = std::sync::Mutex::new(Some(ready_tx));
    let mock = Mock::new(move |_, _| {
        if let Some(tx) = ready.lock().unwrap().take() {
            let _ = tx.send(());
        }
        Reply::json(common::batch("in_progress"))
    });
    let client = mock.client();
    let wait = client.wait_for_batch(
        "batch_x",
        WaitOptions::new(Duration::from_secs(60), Duration::from_millis(10)),
    );
    tokio::select! {
        result = wait => panic!("the wait finished: {result:?}"),
        _ = ready_rx => {}
    }
    let count = mock.count();
    assert!(count >= 1);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(mock.count(), count, "the dropped wait kept polling");
}

fn items_page(cursor: Option<Value>) -> Value {
    let mut page = json!({"id": "batch_x", "object": "batch", "status": "completed",
        "items": [{"custom_id": "a", "retrieve_id": "r", "url": "u"}], "items_count": 1});
    if let Some(cursor) = cursor {
        page["cursor"] = cursor;
    }
    page
}

fn crawl_page(cursor: Option<Value>) -> Value {
    let mut page = json!({"object": "crawl", "status": "completed", "pages_count": 1,
        "pages": [{"id": "p", "retrieve_id": "r", "url": "u"}]});
    if let Some(cursor) = cursor {
        page["cursor"] = cursor;
    }
    page
}

/// A crawl page with the cursor written exactly as given.
fn crawl_page_text(cursor: &str) -> Reply {
    Reply::bytes(
        200,
        format!(
            r#"{{"object":"crawl","status":"completed","pages_count":1,"pages":[{{"id":"p","retrieve_id":"r","url":"u"}}],"cursor":{cursor}}}"#
        ),
    )
}

fn cursors(mock: &Mock) -> Vec<Option<String>> {
    mock.requests()
        .iter()
        .map(|r| {
            r.query()
                .into_iter()
                .find(|(k, _)| k == "cursor")
                .map(|(_, v)| v)
        })
        .collect()
}

#[tokio::test]
async fn batch_pages_follow_cursors_and_keep_zero() {
    let mock = Mock::new(|n, _| {
        Reply::json(items_page(
            [Some(json!(0)), Some(json!(1.8e12)), None][n].clone(),
        ))
    });
    let mut pages = 0;
    let params = BatchItemsParams::default()
        .limit(10)
        .status(BatchItemStatus::Failed);
    mock.client()
        .for_each_batch_page("batch_x", params, PaginationOptions::max_pages(3), |_| {
            pages += 1;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(pages, 3);
    assert_eq!(
        cursors(&mock),
        [None, Some("0".into()), Some("1800000000000".into())]
    );
    assert!(
        mock.requests()
            .iter()
            .all(|r| r.query().contains(&("limit".into(), "10".into()))
                && r.query().contains(&("status".into(), "failed".into())))
    );
}

#[tokio::test]
async fn only_an_empty_batch_page_with_cursor_zero_ends_the_walk() {
    let empty = |cursor: Option<i64>| {
        let mut page = json!({"id": "batch_x", "object": "batch", "status": "completed", "items": [], "items_count": 0});
        if let Some(cursor) = cursor {
            page["cursor"] = json!(cursor);
        }
        page
    };
    // With a status filter that matches nothing, the API returns no items
    // and the cursor 0.
    let filtered = Mock::new(move |_, _| Reply::json(empty(Some(0))));
    let mut pages = 0;
    filtered
        .client()
        .for_each_batch_page(
            "batch_x",
            BatchItemsParams::default().status(BatchItemStatus::Failed),
            PaginationOptions::default(),
            |_| {
                pages += 1;
                Ok(())
            },
        )
        .await
        .unwrap();
    assert_eq!((pages, filtered.count()), (1, 1));

    // An empty page with another cursor continues to that cursor.
    let gap = Mock::new(move |n, _| {
        Reply::json(if n == 0 {
            empty(Some(5))
        } else {
            items_page(None)
        })
    });
    gap.client()
        .for_each_batch_page(
            "batch_x",
            BatchItemsParams::default(),
            PaginationOptions::default(),
            |_| Ok(()),
        )
        .await
        .unwrap();
    assert_eq!(cursors(&gap), [None, Some("5".into())]);

    // The repeated-cursor guard still applies to empty pages.
    let stuck = Mock::new(move |_, _| Reply::json(empty(Some(5))));
    let error = stuck
        .client()
        .for_each_batch_page(
            "batch_x",
            BatchItemsParams::default(),
            PaginationOptions::default(),
            |_| Ok(()),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        Error::Pagination {
            reason: PaginationStopReason::RepeatedCursor,
            next_cursor: Some(5),
            ..
        }
    ));
    assert_eq!(stuck.count(), 2);

    // Crawl pages have no such rule: an empty page with cursor 0 continues.
    let crawl = Mock::new(|n, _| {
        let cursor = if n == 0 { json!(0) } else { Value::Null };
        Reply::json(
            json!({"object": "crawl", "status": "completed", "pages_count": 0, "pages": [], "cursor": cursor}),
        )
    });
    crawl
        .client()
        .for_each_crawl_page(
            "crawl_x",
            CrawlPagesParams::default(),
            PaginationOptions::default(),
            |_| Ok(()),
        )
        .await
        .unwrap();
    assert_eq!(cursors(&crawl), [None, Some("0".into())]);
}

#[tokio::test]
async fn crawl_cursors_are_read_exactly() {
    for (text, want) in [
        ("2.0", "2"),
        ("2e0", "2"),
        ("20e-1", "2"),
        ("1.8e12", "1800000000000"),
        ("9007199254740991", "9007199254740991"),
    ] {
        let mock = Mock::new(move |n, _| {
            if n == 0 {
                crawl_page_text(text)
            } else {
                Reply::json(crawl_page(None))
            }
        });
        mock.client()
            .for_each_crawl_page(
                "crawl_x",
                CrawlPagesParams::default(),
                PaginationOptions::default(),
                |_| Ok(()),
            )
            .await
            .unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(cursors(&mock), [None, Some(want.to_string())], "{text}");
    }
    for text in [
        "2.5",
        "2.0000000000000001",
        "9007199254740992",
        "-9007199254740992",
        "1e300",
    ] {
        let mock = Mock::new(move |_, _| crawl_page_text(text));
        let mut visited = 0;
        let error = mock
            .client()
            .for_each_crawl_page(
                "crawl_x",
                CrawlPagesParams::default(),
                PaginationOptions::default(),
                |_| {
                    visited += 1;
                    Ok(())
                },
            )
            .await
            .unwrap_err();
        assert!(
            matches!(
                error,
                Error::Pagination {
                    reason: PaginationStopReason::InvalidCursor,
                    next_cursor: None,
                    ..
                }
            ),
            "{text}: {error}"
        );
        assert_eq!((visited, mock.count()), (1, 1), "{text}");
    }
}

#[tokio::test]
async fn walks_stop_on_repeated_cursors_or_the_budget() {
    let repeat = Mock::new(|_, _| Reply::json(crawl_page(Some(json!(0)))));
    let error = repeat
        .client()
        .for_each_crawl_page(
            "crawl_x",
            CrawlPagesParams::default(),
            PaginationOptions::max_pages(10),
            |_| Ok(()),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        Error::Pagination {
            reason: PaginationStopReason::RepeatedCursor,
            next_cursor: Some(0),
            ..
        }
    ));
    assert_eq!(repeat.count(), 2);

    // The start cursor counts as seen.
    let start = Mock::new(|_, _| Reply::json(items_page(Some(json!(5)))));
    let error = start
        .client()
        .for_each_batch_page(
            "batch_x",
            BatchItemsParams::default().cursor(5),
            PaginationOptions::default(),
            |_| Ok(()),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        Error::Pagination {
            reason: PaginationStopReason::RepeatedCursor,
            next_cursor: Some(5),
            ..
        }
    ));
    assert_eq!(start.count(), 1);

    let budget = Mock::new(|n, _| Reply::json(items_page(Some(json!(n + 1)))));
    let error = budget
        .client()
        .for_each_batch_page(
            "batch_x",
            BatchItemsParams::default(),
            PaginationOptions::max_pages(2),
            |_| Ok(()),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        Error::Pagination {
            reason: PaginationStopReason::BudgetExhausted,
            next_cursor: Some(2),
            ..
        }
    ));
    assert_eq!(budget.count(), 2);
}

#[tokio::test]
async fn a_visitor_error_stops_the_walk() {
    let mock = Mock::new(|n, _| Reply::json(items_page(Some(json!(n + 1)))));
    let mut seen = 0;
    let error = mock
        .client()
        .for_each_batch_page(
            "batch_x",
            BatchItemsParams::default(),
            PaginationOptions::default(),
            |_| {
                seen += 1;
                Err(Error::visitor(std::io::Error::other("stop here")))
            },
        )
        .await
        .unwrap_err();
    let Error::Visitor(inner) = &error else {
        panic!("{error}")
    };
    assert_eq!(inner.to_string(), "stop here");
    assert_eq!((seen, mock.count()), (1, 1));

    let refusing = common::refusing();
    let error = refusing
        .client()
        .for_each_batch_page(
            "batch_x",
            BatchItemsParams::default(),
            PaginationOptions::max_pages(0),
            |_| Ok(()),
        )
        .await
        .unwrap_err();
    assert!(matches!(error, Error::Validation(_)));
    assert_eq!(refusing.count(), 0);
}

#[test]
fn public_futures_and_types_are_send() {
    fn send<T: Send>(_: T) {}
    fn send_sync<T: Send + Sync + 'static>() {}
    send_sync::<Client>();
    send_sync::<Error>();
    send_sync::<ApiResponse<Scrape>>();
    let client = Client::new("key").unwrap();
    let url = "https://example.com";
    let (scrape, batch, crawl) = (
        ScrapeParams::new(url),
        BatchParams::new([BatchInputItem::new(url)]),
        CrawlParams::new(url),
    );
    let (map, answer, search) = (
        MapParams::new(url),
        AnswerParams::new("t"),
        SearchParams::new("q"),
    );
    let (items, pages, retrieve) = (
        BatchItemsParams::default(),
        CrawlPagesParams::default(),
        RetrieveParams::new("r"),
    );
    send(client.create_scrape(&scrape));
    send(client.create_batch(&batch));
    send(client.cancel_batch("b"));
    send(client.list_batch_items("b", &items));
    send(client.create_crawl(&crawl));
    send(client.list_crawl_pages("c", &pages));
    send(client.create_map(&map));
    send(client.create_answer(&answer));
    send(client.create_search(&search));
    send(client.retrieve(&retrieve));
    send(client.raw_request(Method::GET, "/v1/x", &[], None, HeaderMap::new()));
    send(client.wait_for_batch("b", quick()));
    send(client.wait_for_crawl("c", quick()));
    send(client.for_each_batch_page(
        "b",
        BatchItemsParams::default(),
        PaginationOptions::default(),
        |_| Ok(()),
    ));
    send(client.for_each_crawl_page(
        "c",
        CrawlPagesParams::default(),
        PaginationOptions::default(),
        |_| Ok(()),
    ));
}
