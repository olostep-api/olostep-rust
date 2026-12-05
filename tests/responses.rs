//! Response shapes: endpoint types, required fields, exact integers, empty
//! bodies, and unknown fields.
mod common;

use common::{Mock, Reply};
use olostep::*;
use serde_json::{Value, json};

async fn batch_error(body: &[u8]) -> Error {
    let body = body.to_vec();
    let mock = Mock::new(move |_, _| Reply::bytes(200, body.clone()));
    let client = mock.client();
    let error = client.get_batch("batch_x").await.unwrap_err();
    drop(mock);
    error
}

fn assert_decode(what: &str, result: Result<impl std::fmt::Debug>) {
    match result {
        Err(Error::Decode(_)) => {}
        other => panic!("{what}: expected a decode error, got {other:?}"),
    }
}

#[tokio::test]
async fn wire_types_follow_each_endpoint_schema() {
    let cases: Vec<(&str, Value)> = vec![
        ("scrape result true", json!({"result": true})),
        ("scrape created 1.5", json!({"created": 1.5})),
        ("scrape created string", json!({"created": "1"})),
        ("scrape id number", json!({"id": 7})),
        ("scrape metadata list", json!({"metadata": []})),
        (
            "scrape markdown number",
            json!({"result": {"markdown_content": 1}}),
        ),
    ];
    for (what, change) in cases {
        let mut body = common::scrape();
        for (k, v) in change.as_object().unwrap() {
            body[k] = v.clone();
        }
        let mock = Mock::new(move |_, _| Reply::json(body.clone()));
        assert_decode(what, mock.client().get_scrape("s").await);
    }
    // A field that the specification does not declare can have any type, and
    // it stays in raw_json: a numeric status on a search is not an error.
    let mut search = common::search();
    search["status"] = json!(3);
    search["result"] = json!({"links": [{"url": "https://example.com", "rank": 1}], "people": []});
    let mock = Mock::new(move |_, _| Reply::json(search.clone()));
    let response = mock.client().get_search("q").await.unwrap();
    assert_eq!(response.raw_json["status"], 3);
    assert_eq!(
        response.data.result.unwrap().links[0].url,
        "https://example.com"
    );

    let mut answer = common::answer();
    answer["result"] = json!({"sources": "not a list"});
    let mock = Mock::new(move |_, _| Reply::json(answer.clone()));
    assert_decode("answer sources", mock.client().get_answer("a").await);
}

#[tokio::test]
async fn batch_item_custom_ids_are_strings() {
    let page = |id: Value| {
        json!({"id": "b", "object": "batch", "status": "completed", "items_count": 1,
        "items": [{"custom_id": id, "retrieve_id": "r", "url": "u"}]})
    };
    let generated = Mock::new(move |_, _| Reply::json(page(json!("item_4x3shsa3b8"))));
    let list = generated
        .client()
        .list_batch_items("b", &BatchItemsParams::default())
        .await
        .unwrap();
    assert_eq!(list.data.items[0].custom_id, "item_4x3shsa3b8");
    for id in [json!(7), json!(null)] {
        let mock = Mock::new(move |_, _| Reply::json(page(id.clone())));
        assert_decode(
            "custom_id",
            mock.client()
                .list_batch_items("b", &BatchItemsParams::default())
                .await,
        );
    }
}

#[tokio::test]
async fn integers_are_read_exactly() {
    let body = |count: &str| {
        format!(
            r#"{{"id":"b","object":"batch","status":"s","created":1,"total_urls":{count},"completed_urls":0}}"#
        )
    };
    for (count, want) in [
        ("3", 3),
        ("3.0", 3),
        ("30e-1", 3),
        ("3e0", 3),
        ("9007199254740991", 9_007_199_254_740_991),
    ] {
        let text = body(count);
        let mock = Mock::new(move |_, _| Reply::bytes(200, text.clone()));
        assert_eq!(
            mock.client().get_batch("b").await.unwrap().data.total_urls,
            want,
            "{count}"
        );
    }
    for count in [
        "2.5",
        "2.0000000000000001",
        "9007199254740992",
        "-9007199254740992",
        "1e300",
        "\"3\"",
        "null",
    ] {
        assert!(
            matches!(batch_error(body(count).as_bytes()).await, Error::Decode(_)),
            "accepted {count}"
        );
    }
    let page =
        r#"{"id":"b","object":"batch","status":"s","items":[],"items_count":1.0,"cursor":1.8e12}"#;
    let items = Mock::new(move |_, _| Reply::bytes(200, page));
    let list = items
        .client()
        .list_batch_items("b", &BatchItemsParams::default())
        .await
        .unwrap();
    assert_eq!(
        (list.data.items_count, list.data.cursor),
        (1, Some(1_800_000_000_000))
    );
    let number_fields = r#"{"id":"b","object":"batch","status":"s","created":1.5e9,"total_urls":1,"completed_urls":0,"credits_consumed":1.5,"cost_usd":0.25}"#;
    let mock = Mock::new(move |_, _| Reply::bytes(200, number_fields));
    let batch = mock.client().get_batch("b").await.unwrap().data;
    assert_eq!(batch.created.as_f64(), Some(1.5e9));
    assert_eq!(batch.credits_consumed.and_then(|n| n.as_f64()), Some(1.5));
    assert_eq!(batch.cost_usd.and_then(|n| n.as_f64()), Some(0.25));
}

#[tokio::test]
async fn batch_storage_errors_are_typed() {
    let with_error = |error: Value| {
        let mut batch = common::batch("completed");
        batch["error"] = error;
        batch
    };
    let failed =
        with_error(json!({"type": "storage_write_failed", "message": "2 results were not stored"}));
    let mock = Mock::new(move |_, _| Reply::json(failed.clone()));
    let client = mock.client();
    let params = BatchParams::new([BatchInputItem::new("https://example.com")]);
    for batch in [
        client.create_batch(&params).await.unwrap().data,
        client.get_batch("b").await.unwrap().data,
        client
            .update_batch("b", &BatchUpdateParams::default())
            .await
            .unwrap()
            .data,
    ] {
        let error = batch.error.unwrap();
        assert_eq!(error.kind, "storage_write_failed");
        assert_eq!(error.message, "2 results were not stored");
    }
    for body in [common::batch("completed"), with_error(Value::Null)] {
        let mock = Mock::new(move |_, _| Reply::json(body.clone()));
        assert_eq!(mock.client().get_batch("b").await.unwrap().data.error, None);
    }
    // Both members are required when the object is present.
    for (what, error) in [
        ("error without type", json!({"message": "m"})),
        (
            "error without message",
            json!({"type": "storage_write_failed"}),
        ),
        ("error type number", json!({"type": 1, "message": "m"})),
        (
            "error message null",
            json!({"type": "storage_write_failed", "message": null}),
        ),
        ("error list", json!(["storage_write_failed", "m"])),
        ("error string", json!("storage_write_failed")),
    ] {
        let body = with_error(error);
        let mock = Mock::new(move |_, _| Reply::json(body.clone()));
        assert_decode(what, mock.client().get_batch("b").await);
    }
}

#[tokio::test]
async fn typed_calls_need_a_json_object_and_raw_calls_take_any_json() {
    for body in [
        &b"null"[..],
        b"[]",
        b"[\"b\",\"batch\",\"s\",1,1,0]",
        b"\"text\"",
        b"1",
        b"",
        b"not json",
    ] {
        let error = batch_error(body).await;
        assert!(
            matches!(error, Error::Decode(_)),
            "{:?}: {error}",
            String::from_utf8_lossy(body)
        );
        assert_eq!(error.status(), Some(200));
    }
    // An empty 204 is not a valid answer for a typed call either.
    let empty = Mock::new(|_, _| Reply::bytes(204, Vec::new()));
    assert_decode("empty 204", empty.client().get_batch("batch_x").await);

    for (status, body, want) in [
        (200, &b"null"[..], Value::Null),
        (200, b"[1]", json!([1])),
        (200, b"", Value::Null),
        (204, b"", Value::Null),
        (202, b"{\"queued\":true}", json!({"queued": true})),
    ] {
        let bytes = body.to_vec();
        let mock = Mock::new(move |_, _| Reply::bytes(status, bytes.clone()));
        let response = mock
            .client()
            .raw_request(Method::POST, "/v1/schedules", &[], None, HeaderMap::new())
            .await
            .unwrap();
        assert_eq!(
            (response.status, &response.data, &response.raw_json),
            (status, &want, &want)
        );
        assert_eq!(response.raw_body, body);
    }
    let invalid = Mock::new(|_, _| Reply::bytes(200, "not json"));
    let error = invalid
        .client()
        .raw_request(Method::GET, "/v1/x", &[], None, HeaderMap::new())
        .await
        .unwrap_err();
    assert!(matches!(error, Error::Decode(_)));
}

#[tokio::test]
async fn cancel_batch_posts_without_a_body() {
    let mock = Mock::new(|_, _| {
        Reply::json(
            json!({"total_count": 3, "done_count": 1, "in_flight_count": 1.0, "canceled_count": 1}),
        )
    });
    let response = mock.client().cancel_batch("batch 1").await.unwrap();
    let request = mock.last();
    assert_eq!(
        (request.method.as_str(), request.target.as_str()),
        ("POST", "/v1/batches/batch%201/cancel")
    );
    assert!(request.body.is_empty());
    assert_eq!(response.data.in_flight_count, 1);
    let partial = Mock::new(|_, _| Reply::json(json!({"total_count": 3})));
    assert_decode("cancel counts", partial.client().cancel_batch("b").await);

    // The specification sets a minimum of 0 for each count.
    let zero = Mock::new(|_, _| {
        Reply::json(
            json!({"total_count": 0, "done_count": 0, "in_flight_count": 0, "canceled_count": 0}),
        )
    });
    assert_eq!(
        zero.client()
            .cancel_batch("b")
            .await
            .unwrap()
            .data
            .canceled_count,
        0
    );
    for field in [
        "canceled_count",
        "total_count",
        "done_count",
        "in_flight_count",
    ] {
        let mut counts =
            json!({"total_count": 3, "done_count": 1, "in_flight_count": 1, "canceled_count": 1});
        counts[field] = json!(-1);
        let mock = Mock::new(move |_, _| Reply::json(counts.clone()));
        assert_decode(field, mock.client().cancel_batch("b").await);
    }
}

#[tokio::test]
async fn head_requests_have_no_body() {
    let mock = Mock::new(|_, _| Reply::bytes(200, "{\"ignored\":true}"));
    let response = mock
        .client()
        .raw_request(Method::HEAD, "/v1/maps", &[], None, HeaderMap::new())
        .await
        .unwrap();
    assert_eq!(mock.last().method, "HEAD");
    assert_eq!(
        (response.status, response.raw_body.len(), response.data),
        (200, 0, Value::Null)
    );
}

#[tokio::test]
async fn raw_requests_keep_repeated_query_keys_and_extra_headers() {
    let mock = Mock::new(|_, _| Reply::json(json!({"ok": true})));
    let mut headers = HeaderMap::new();
    headers.insert("x-trace", "abc".parse().unwrap());
    let query = [
        ("formats".to_string(), "html".to_string()),
        ("formats".to_string(), "markdown".to_string()),
    ];
    mock.client()
        .raw_request(
            Method::PUT,
            "/v1/future",
            &query,
            Some(json!({"a": 1})),
            headers,
        )
        .await
        .unwrap();
    let request = mock.last();
    assert_eq!(
        (request.method.as_str(), request.path()),
        ("PUT", "/v1/future")
    );
    assert_eq!(request.query(), query.to_vec());
    assert_eq!(request.headers["x-trace"], "abc");
    assert_eq!(request.json(), Some(json!({"a": 1})));
}

#[test]
fn json_numbers_keep_their_text() {
    // The parse error does not repeat the rejected text.
    let Err(Error::Validation(message)) = "secret-marker".parse::<JsonNumber>() else {
        panic!("accepted a non-number");
    };
    assert!(!message.contains("secret-marker"), "{message}");
    let number: JsonNumber = serde_json::from_str("2.0000000000000001").unwrap();
    assert_eq!(number.as_str(), "2.0000000000000001");
    assert_eq!(number.as_safe_integer(), None);
    assert_eq!(
        serde_json::to_string(&number).unwrap(),
        "2.0000000000000001"
    );
    let whole: JsonNumber = "2e0".parse().unwrap();
    assert_eq!(whole.as_safe_integer(), Some(2));
    assert!(serde_json::from_str::<JsonNumber>("\"2\"").is_err());
    assert!("1.".parse::<JsonNumber>().is_err());
}

#[tokio::test]
async fn nested_response_objects_must_be_objects() {
    // Serde accepts a JSON array in field order for a struct; the client
    // does not.
    let mut map = common::map();
    map["storage"] = json!(["1d"]);
    let mock = Mock::new(move |_, _| Reply::json(map.clone()));
    assert_decode("storage list", mock.client().get_map("m").await);

    let mut folders = common::map();
    folders["folder_count"] = json!([["/blog", 3]]);
    let mock = Mock::new(move |_, _| Reply::json(folders.clone()));
    assert_decode("folder_count lists", mock.client().get_map("m").await);

    let mut scrape = common::scrape();
    scrape["result"] = json!([null, "# Markdown"]);
    let mock = Mock::new(move |_, _| Reply::json(scrape.clone()));
    assert_decode("scrape result list", mock.client().get_scrape("s").await);

    let items = json!({"id": "b", "object": "batch", "status": "completed", "items_count": 1,
        "items": [["a", "r", "u"]]});
    let mock = Mock::new(move |_, _| Reply::json(items.clone()));
    assert_decode(
        "item list",
        mock.client()
            .list_batch_items("b", &BatchItemsParams::default())
            .await,
    );

    let pages = json!({"object": "crawl", "status": "completed", "pages_count": 1, "pages": [["p", "r", "u"]]});
    let mock = Mock::new(move |_, _| Reply::json(pages.clone()));
    assert_decode(
        "page list",
        mock.client()
            .list_crawl_pages("c", &CrawlPagesParams::default())
            .await,
    );

    let mut answer = common::answer();
    answer["result"] = json!(["{}"]);
    let mock = Mock::new(move |_, _| Reply::json(answer.clone()));
    assert_decode("answer result list", mock.client().get_answer("a").await);

    // Objects decode, with exact numbers inside.
    let mut ok = common::map();
    ok["storage"] = json!({"expires_in": "1d"});
    ok["folder_count"] = json!([{"folder": "/blog", "count": 3.0}]);
    let mock = Mock::new(move |_, _| Reply::json(ok.clone()));
    let map = mock.client().get_map("m").await.unwrap().data;
    assert_eq!(map.storage.unwrap().expires_in, "1d");
    assert_eq!(map.folder_count.unwrap()[0].folder, "/blog");
}

#[tokio::test]
async fn search_links_have_title_and_description() {
    let link = |title: Value| {
        let mut search = common::search();
        search["result"] = json!({"links": [{"url": "https://example.com", "title": title,
            "description": "An example", "published_at": null}]});
        search
    };
    let good = link(json!("Example Domain"));
    let mock = Mock::new(move |_, _| Reply::json(good.clone()));
    let result = mock
        .client()
        .get_search("q")
        .await
        .unwrap()
        .data
        .result
        .unwrap();
    assert_eq!(result.links[0].title.as_deref(), Some("Example Domain"));
    assert_eq!(result.links[0].description.as_deref(), Some("An example"));
    for title in [json!(42), json!(["a"])] {
        let bad = link(title);
        let mock = Mock::new(move |_, _| Reply::json(bad.clone()));
        assert_decode("link title", mock.client().get_search("q").await);
    }
    let mut positional = common::search();
    positional["result"] = json!({"links": [["https://example.com", "Example"]]});
    let mock = Mock::new(move |_, _| Reply::json(positional.clone()));
    assert_decode("link list", mock.client().get_search("q").await);
}

#[tokio::test]
async fn retrieve_success_must_be_true_when_present() {
    for (body, want) in [
        (json!({"markdown_content": "# A"}), Some(None)),
        (
            json!({"markdown_content": "# A", "success": true}),
            Some(Some(true)),
        ),
        (json!({"markdown_content": "# A", "success": false}), None),
        (json!({"markdown_content": "# A", "success": null}), None),
        (json!({"markdown_content": "# A", "success": "true"}), None),
    ] {
        let reply = body.clone();
        let mock = Mock::new(move |_, _| Reply::json(reply.clone()));
        let result = mock.client().retrieve(&RetrieveParams::new("r")).await;
        match want {
            Some(success) => assert_eq!(result.unwrap().data.success, success, "{body}"),
            None => assert!(
                matches!(result, Err(Error::Decode(_))),
                "{body} was accepted"
            ),
        }
    }
}

#[tokio::test]
async fn retrieve_content_survives_a_serde_round_trip() {
    for body in [
        json!({"markdown_content": "# A"}),
        json!({"markdown_content": "# A", "success": true}),
    ] {
        let reply = body.clone();
        let mock = Mock::new(move |_, _| Reply::json(reply.clone()));
        let content = mock
            .client()
            .retrieve(&RetrieveParams::new("r"))
            .await
            .unwrap()
            .data;
        let saved = serde_json::to_value(&content).unwrap();
        assert_eq!(saved.get("success"), body.get("success"), "{saved}");
        let loaded: Content = serde_json::from_value(saved).unwrap();
        assert_eq!(loaded, content);
    }
}
