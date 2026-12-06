//! Transport behavior: typed errors, no retries, no redirects, size limits,
//! raw bytes, and timeouts.
mod common;

use common::{Mock, Reply};
use olostep::*;
use serde_json::json;
use std::{
    net::TcpListener,
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

const MUTATIONS: [Method; 4] = [Method::POST, Method::PATCH, Method::PUT, Method::DELETE];

#[tokio::test]
async fn api_errors_keep_status_headers_and_body() {
    for method in MUTATIONS {
        let mock = Mock::new(|_, _| Reply::bytes(500, "server body").header("retry-after", "2"));
        let error = mock
            .client()
            .raw_request(
                method.clone(),
                "/v1/batches",
                &[],
                Some(json!({"a": 1})),
                HeaderMap::new(),
            )
            .await
            .unwrap_err();
        assert_eq!(error.status(), Some(500));
        let Error::Api(api) = error else {
            panic!("{method}: wrong error")
        };
        assert_eq!(api.headers["retry-after"], "2");
        assert_eq!(api.raw_body(), b"server body");
        assert!(!api.body_truncated());
        assert_eq!(mock.count(), 1, "{method} was retried after HTTP 500");
    }
}

#[tokio::test]
async fn mutations_are_not_retried_after_a_dropped_connection() {
    for method in MUTATIONS {
        let mock = Mock::new(|_, _| Reply::hang_up());
        let error = mock
            .client()
            .raw_request(
                method.clone(),
                "/v1/batches/batch_x",
                &[],
                None,
                HeaderMap::new(),
            )
            .await
            .unwrap_err();
        assert!(matches!(error, Error::Transport(_)), "{method}: {error}");
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(mock.count(), 1, "{method} was sent again");
    }
    let mock = Mock::new(|_, _| Reply::hang_up());
    let params = BatchParams::new([BatchInputItem::new("https://example.com")]);
    assert!(matches!(
        mock.client().create_batch(&params).await,
        Err(Error::Transport(_))
    ));
    assert!(matches!(
        mock.client().cancel_batch("batch_x").await,
        Err(Error::Transport(_))
    ));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(mock.count(), 2);
}

#[tokio::test]
async fn a_mutation_on_a_reused_connection_is_not_retried() {
    for method in MUTATIONS {
        // The first request keeps the connection open. The second one, sent
        // on the same connection, gets no answer.
        let mock = Mock::new(|n, _| {
            if n == 0 {
                Reply::json(common::map())
            } else {
                Reply::hang_up()
            }
        });
        let client = mock.client();
        client.get_map("map_x").await.unwrap();
        let error = client
            .raw_request(
                method.clone(),
                "/v1/batches/batch_x/cancel",
                &[],
                None,
                HeaderMap::new(),
            )
            .await
            .unwrap_err();
        assert!(matches!(error, Error::Transport(_)), "{method}: {error}");
        tokio::time::sleep(Duration::from_millis(50)).await;
        let requests = mock.requests();
        assert_eq!(requests.len(), 2, "{method} was sent again");
        assert_eq!(
            requests[1].connection, requests[0].connection,
            "the connection was not reused"
        );
        assert_eq!(requests[1].method, method.as_str());
    }
}

#[tokio::test]
async fn redirects_are_not_followed() {
    for status in [301, 302, 307, 308] {
        let destination = Mock::new(|_, _| Reply::json(common::map()));
        let location = format!("{}/v1/maps/map_x", destination.url);
        let source =
            Mock::new(move |_, _| Reply::bytes(status, Vec::new()).header("location", &location));
        let error = source.client().get_map("map_x").await.unwrap_err();
        assert_eq!(error.status(), Some(status));
        let error = source
            .client()
            .raw_request(
                Method::POST,
                "/v1/maps",
                &[],
                Some(json!({})),
                HeaderMap::new(),
            )
            .await
            .unwrap_err();
        assert_eq!(error.status(), Some(status));
        assert_eq!(destination.count(), 0);
    }
}

#[tokio::test]
async fn large_success_bodies_are_refused() {
    let large = json!({"content": "larger than the configured limit"});
    for reply in [Reply::json(large.clone()), Reply::json(large).chunked()] {
        let chunked = reply.chunked;
        let mock = Mock::new(move |_, _| {
            let mut r = Reply::json(json!({"content": "larger than the configured limit"}));
            r.chunked = chunked;
            r
        });
        let client = Client::with_config(mock.config().max_response_bytes(8)).unwrap();
        let error = client.get_map("map_x").await.unwrap_err();
        assert!(
            matches!(
                error,
                Error::ResponseTooLarge {
                    limit: 8,
                    status: 200,
                    ..
                }
            ),
            "{error}"
        );
        let error = client
            .raw_request(Method::GET, "/v1/x", &[], None, HeaderMap::new())
            .await
            .unwrap_err();
        assert_eq!(error.status(), Some(200));
    }
    // A body at the limit is accepted, also when it is chunked.
    let exact = serde_json::to_vec(&common::map()).unwrap();
    let limit = exact.len();
    let mock = Mock::new(|_, _| Reply::json(common::map()).chunked());
    let client = Client::with_config(mock.config().max_response_bytes(limit)).unwrap();
    client.get_map("map_x").await.unwrap();
}

#[tokio::test]
async fn large_error_bodies_keep_the_status_and_headers() {
    for chunked in [false, true] {
        let mock = Mock::new(move |_, _| {
            let mut reply = Reply::bytes(429, "x".repeat(100)).header("retry-after", "30");
            reply.chunked = chunked;
            reply
        });
        let client = Client::with_config(mock.config().max_response_bytes(10)).unwrap();
        let error = client.get_map("map_x").await.unwrap_err();
        let Error::Api(api) = error else {
            panic!("chunked {chunked}: {error}")
        };
        assert_eq!(api.status, 429);
        assert_eq!(api.headers["retry-after"], "30");
        assert!(api.body_truncated());
        assert_eq!(api.raw_body(), "x".repeat(10).as_bytes());
    }
    let redirect =
        Mock::new(|_, _| Reply::bytes(302, "y".repeat(100)).header("location", "/elsewhere"));
    let client = Client::with_config(redirect.config().max_response_bytes(10)).unwrap();
    assert_eq!(
        client.get_map("map_x").await.unwrap_err().status(),
        Some(302)
    );
}

#[tokio::test]
async fn bodies_are_kept_as_received() {
    // With Reqwest's gzip feature enabled by another crate, the client still
    // asks for no compression and keeps the bytes it received.
    let mock =
        Mock::new(|_, _| Reply::bytes(200, common::GZIP_BODY).header("content-encoding", "gzip"));
    let error = mock
        .client()
        .raw_request(Method::GET, "/v1/x", &[], None, HeaderMap::new())
        .await
        .unwrap_err();
    let Error::Decode(decode) = error else {
        panic!("the body was decoded: {error}")
    };
    assert_eq!(decode.raw_body(), common::GZIP_BODY);
    let request = mock.last();
    assert!(
        !request.headers.contains_key("accept-encoding"),
        "{:?}",
        request.headers
    );
    assert_eq!(request.version, "HTTP/1.1");
}

#[tokio::test]
async fn the_request_timeout_covers_headers_and_body() {
    let slow_headers =
        Mock::new(|_, _| Reply::json(common::map()).delayed(Duration::from_millis(400)));
    let client =
        Client::with_config(slow_headers.config().timeout(Duration::from_millis(50))).unwrap();
    let error = client.get_map("map_x").await.unwrap_err();
    assert!(
        error.is_timeout() && matches!(error, Error::Transport(_)),
        "{error}"
    );
    assert_eq!(error.to_string(), "Olostep HTTP request timed out");

    let slow_body = Mock::new(|_, _| {
        let mut reply = Reply::json(common::map());
        reply.body_delay = Duration::from_millis(400);
        reply
    });
    let client =
        Client::with_config(slow_body.config().timeout(Duration::from_millis(100))).unwrap();
    let start = Instant::now();
    let error = client.get_map("map_x").await.unwrap_err();
    assert!(error.is_timeout(), "{error}");
    assert!(start.elapsed() < Duration::from_millis(350));
}

#[tokio::test]
async fn dropping_the_future_cancels_the_request() {
    // The server signals when the request has arrived, then waits. The test
    // drops the request future only after that signal.
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    let ready = Mutex::new(Some(ready_tx));
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let release = Mutex::new(release_rx);
    let mock = Mock::new(move |_, _| {
        if let Some(tx) = ready.lock().unwrap().take() {
            let _ = tx.send(());
        }
        let _ = release.lock().unwrap().recv_timeout(Duration::from_secs(5));
        Reply::json(common::map())
    });
    let client = mock.client();
    tokio::select! {
        result = client.get_map("map_x") => panic!("the request finished: {result:?}"),
        _ = ready_rx => {}
    }
    assert_eq!(mock.count(), 1);
    drop(release_tx);
}

#[tokio::test]
async fn connection_failures_are_transport_errors() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let client = Client::with_config(
        Config::default()
            .api_key("x")
            .base_url(format!("http://{address}")),
    )
    .unwrap();
    let error = client.get_map("map_x").await.unwrap_err();
    let Error::Transport(transport) = &error else {
        panic!("{error}")
    };
    assert!(transport.is_connect() && !error.is_timeout());
    assert!(!error.to_string().contains(&address.to_string()));
}

#[tokio::test]
async fn a_failed_error_body_keeps_the_status_and_headers() {
    // The headers arrive, then the body stops early.
    let cut = Mock::new(|_, _| {
        let mut reply = Reply::bytes(429, "x".repeat(100)).header("retry-after", "30");
        reply.cut_body = Some(10);
        reply
    });
    let error = cut.client().get_map("map_x").await.unwrap_err();
    let Error::Api(api) = &error else {
        panic!("{error}")
    };
    assert_eq!(
        (api.status, api.headers["retry-after"].to_str().unwrap()),
        (429, "30")
    );
    assert!(api.body_error().is_some() && !api.body_truncated());
    assert_eq!(api.raw_body(), "x".repeat(10).as_bytes());

    // The headers arrive, then the body stalls past the request timeout.
    let stalled = Mock::new(|_, _| {
        let mut reply = Reply::bytes(503, "busy").header("retry-after", "5");
        reply.body_delay = Duration::from_millis(500);
        reply
    });
    let client = Client::with_config(stalled.config().timeout(Duration::from_millis(100))).unwrap();
    let error = client.get_map("map_x").await.unwrap_err();
    let Error::Api(api) = &error else {
        panic!("{error}")
    };
    assert_eq!(
        (api.status, api.headers["retry-after"].to_str().unwrap()),
        (503, "5")
    );
    assert!(api.body_error().is_some_and(|e| e.is_timeout()));

    // A success body that stops early is a transport error.
    let success = Mock::new(|_, _| {
        let mut reply = Reply::json(common::map());
        reply.cut_body = Some(5);
        reply
    });
    assert!(matches!(
        success.client().get_map("map_x").await,
        Err(Error::Transport(_))
    ));
}
