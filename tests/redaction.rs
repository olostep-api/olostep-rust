//! Debug and Display output, and every error source, never show the API
//! key, URLs, headers, or bodies.
mod common;

use common::{KEY, Mock, Reply};
use olostep::*;
use std::{error::Error as _, net::TcpListener, time::Duration};

const BODY_MARKER: &str = "private-body-marker";
const HEADER_MARKER: &str = "private-header-marker";
const URL_MARKER: &str = "private-url-marker";

fn assert_clean(what: &str, text: &str) {
    for marker in [KEY, BODY_MARKER, HEADER_MARKER, URL_MARKER] {
        assert!(!text.contains(marker), "{what} shows {marker:?}: {text}");
    }
}

/// Checks Display, Debug, and pretty Debug of an error and of every source.
fn assert_error_clean(what: &str, error: &Error) {
    assert_clean(what, &format!("{error} {error:?} {error:#?}"));
    let mut source = error.source();
    let mut depth = 0;
    while let Some(cause) = source {
        assert_clean(what, &format!("{cause} {cause:?} {cause:#?}"));
        source = cause.source();
        depth += 1;
    }
    assert!(depth < 20);
}

fn secret_reply(status: u16, body: String) -> Reply {
    Reply::bytes(status, body)
        .header("x-secret", HEADER_MARKER)
        .header("set-cookie", HEADER_MARKER)
}

#[tokio::test]
async fn config_client_and_responses_are_redacted() {
    let mock = Mock::new(|_, _| {
        secret_reply(
            200,
            format!(r#"{{"id":"map_x","urls_count":0,"urls":["{BODY_MARKER}"]}}"#),
        )
    });
    let config = mock.config();
    let text = format!("{config:?} {config:#?}");
    assert_clean("Config", &text);
    assert!(text.contains("[REDACTED]") && text.contains(&mock.url));
    // A base URL that is not a valid origin is not shown, so that a key
    // pasted into it does not appear.
    for base in [
        format!("https://user:{KEY}@example.com"),
        format!("https://example.com/?key={KEY}"),
        format!("not a url {KEY}"),
    ] {
        let config = Config::default().base_url(base);
        let text = format!("{config:?} {config:#?}");
        assert_clean("invalid Config", &text);
        assert!(text.contains("[INVALID]"));
    }
    let client = mock.client();
    assert_clean("Client", &format!("{client:?} {client:#?}"));

    let response = client.get_map("map_x").await.unwrap();
    assert_eq!(
        mock.last().headers["authorization"],
        format!("Bearer {KEY}")
    );
    let text = format!("{response:?} {response:#?}");
    assert_clean("ApiResponse", &text);
    assert!(text.contains("200"));
    let raw = client
        .raw_request(Method::GET, "/v1/maps/map_x", &[], None, HeaderMap::new())
        .await
        .unwrap();
    assert_clean("raw ApiResponse", &format!("{raw:?} {raw:#?}"));
}

#[tokio::test]
async fn api_errors_are_redacted() {
    let mock = Mock::new(|_, _| secret_reply(401, format!(r#"{{"error":"{BODY_MARKER} {KEY}"}}"#)));
    let error = mock.client().get_map("map_x").await.unwrap_err();
    assert_error_clean("API error", &error);
    let Error::Api(api) = &error else {
        panic!("wrong error: {error}")
    };
    assert_clean("ApiError", &format!("{api} {api:?} {api:#?}"));
    // The details stay available through explicit calls.
    assert!(String::from_utf8_lossy(api.raw_body()).contains(BODY_MARKER));
    assert_eq!(api.headers["x-secret"], HEADER_MARKER);
}

#[tokio::test]
async fn decode_errors_are_redacted() {
    // serde_json quotes a wrong string value in its message.
    let bodies = [
        format!(
            r#"{{"id":"b","object":"batch","status":"s","created":1,"total_urls":"{BODY_MARKER}","completed_urls":0}}"#
        ),
        format!(
            r#"{{"id":"b","object":"batch","status":"s","created":1,"total_urls":1,"completed_urls":0,"metadata":"{KEY}"}}"#
        ),
    ];
    for body in bodies {
        let mock = Mock::new(move |_, _| secret_reply(200, body.clone()));
        let error = mock.client().get_batch("batch_x").await.unwrap_err();
        assert_error_clean("decode error", &error);
        let Error::Decode(decode) = &error else {
            panic!("wrong error: {error}")
        };
        assert_clean("DecodeError", &format!("{decode} {decode:?} {decode:#?}"));
    }

    // A search result echoes the key in a malformed field.
    let search = format!(
        r#"{{"id":"q","created":1,"query":"q","result":{{"links":"{KEY} {BODY_MARKER}"}}}}"#
    );
    let mock = Mock::new(move |_, _| secret_reply(200, search.clone()));
    let error = mock
        .client()
        .create_search(&SearchParams::new("q"))
        .await
        .unwrap_err();
    assert_error_clean("search decode error", &error);
    let Error::Decode(decode) = &error else {
        panic!("wrong error: {error}")
    };
    assert!(
        decode.json_error().to_string().contains(BODY_MARKER),
        "the cause stays available"
    );

    let invalid = Mock::new(|_, _| secret_reply(200, format!("not json {BODY_MARKER}")));
    let error = invalid
        .client()
        .raw_request(Method::GET, "/v1/x", &[], None, HeaderMap::new())
        .await
        .unwrap_err();
    assert_error_clean("raw decode error", &error);
}

#[tokio::test]
async fn transport_errors_never_show_the_url() {
    // A raw request can carry a secret in its path or query.
    let path = format!("/v1/{URL_MARKER}");
    let query = [
        ("key".to_string(), KEY.to_string()),
        ("token".to_string(), URL_MARKER.to_string()),
    ];

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let refused = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let hang_up = Mock::new(|_, _| Reply::hang_up());
    let slow = Mock::new(|_, _| Reply::json(common::map()).delayed(Duration::from_millis(500)));
    let configs = [
        Config::default().api_key(KEY).base_url(refused),
        hang_up.config(),
        slow.config().timeout(Duration::from_millis(50)),
    ];
    for config in configs {
        let client = Client::with_config(config).unwrap();
        let error = client
            .raw_request(Method::GET, &path, &query, None, HeaderMap::new())
            .await
            .unwrap_err();
        let Error::Transport(transport) = &error else {
            panic!("wrong error: {error}")
        };
        assert_error_clean("transport error", &error);
        let inner = transport
            .source()
            .unwrap()
            .downcast_ref::<reqwest::Error>()
            .unwrap();
        assert!(inner.url().is_none(), "the Reqwest error keeps the URL");
    }
}

#[tokio::test]
async fn job_errors_are_redacted() {
    let mock = Mock::new(|_, _| {
        let mut body = common::batch(BODY_MARKER);
        body["note"] = BODY_MARKER.into();
        secret_reply(200, body.to_string())
    });
    let options = WaitOptions::new(Duration::from_secs(1), Duration::from_millis(1));
    let error = mock
        .client()
        .wait_for_batch("batch_x", options)
        .await
        .unwrap_err();
    assert!(
        matches!(&error, Error::UnexpectedJobState { state, raw_body, .. } if state == BODY_MARKER && String::from_utf8_lossy(raw_body).contains(BODY_MARKER))
    );
    assert_error_clean("job state error", &error);
}
