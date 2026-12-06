//! Inputs that the client refuses before any request, and request bodies
//! for the forms that the API specification allows.
mod common;

use common::{Mock, Reply, refusing};
use olostep::*;
use serde_json::{Number, Value, json};

const URL: &str = "https://example.com";
const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn metadata(pairs: usize, key_chars: usize, value_chars: usize) -> Vec<(String, String)> {
    (0..pairs)
        .map(|i| (format!("{i:0>key_chars$}"), "v".repeat(value_chars)))
        .collect()
}

fn assert_invalid<T>(name: &str, result: Result<T>) {
    match result {
        Err(Error::Validation(_)) => {}
        Err(other) => panic!("{name}: expected a validation error, got {other}"),
        Ok(_) => panic!("{name}: expected a validation error, got success"),
    }
}

#[tokio::test]
async fn invalid_requests_stop_before_transport() {
    let mock = refusing();
    let c = mock.client();
    let scrape = || ScrapeParams::new(URL);
    let batch = || BatchParams::new([BatchInputItem::new(URL)]);
    let crawl = || CrawlParams::new(URL);

    assert_invalid(
        "scrape empty formats",
        c.create_scrape(&scrape().formats([])).await,
    );
    assert_invalid(
        "scrape wait too long",
        c.create_scrape(&scrape().wait_before_scraping(MAX_SAFE as u64 + 1))
            .await,
    );
    assert_invalid(
        "scrape country",
        c.create_scrape(&scrape().country("USA")).await,
    );
    for action in [json!([]), json!({"kind": "wait"}), json!({"type": 1})] {
        assert_invalid(
            "scrape action",
            c.create_scrape(&scrape().actions([action])).await,
        );
    }
    for screenshot in [json!(1), json!("yes"), json!([true])] {
        assert_invalid(
            "scrape screenshot",
            c.create_scrape(&scrape().screenshot(screenshot)).await,
        );
    }
    assert_invalid(
        "scrape screen_size",
        c.create_scrape(&scrape().screen_size(json!(1080))).await,
    );
    assert_invalid(
        "scrape metadata",
        c.create_scrape(&scrape().metadata(metadata(51, 2, 1)))
            .await,
    );

    assert_invalid("empty batch", c.create_batch(&BatchParams::new([])).await);
    assert_invalid(
        "item empty custom_id",
        c.create_batch(&BatchParams::new([BatchInputItem::new(URL).custom_id("")]))
            .await,
    );
    assert_invalid(
        "item metadata value",
        c.create_batch(&BatchParams::new([
            BatchInputItem::new(URL).metadata(metadata(1, 1, 501))
        ]))
        .await,
    );
    assert_invalid(
        "batch metadata key",
        c.create_batch(&batch().metadata(metadata(1, 41, 1))).await,
    );
    assert_invalid("batch country", c.create_batch(&batch().country("U")).await);
    assert_invalid(
        "batch webhook",
        c.create_batch(&batch().webhook(Webhook::events("not a url", [])))
            .await,
    );
    assert_invalid(
        "update metadata key",
        c.update_batch("batch_x", &BatchUpdateParams::new(metadata(1, 41, 1)))
            .await,
    );
    for value in [MAX_SAFE + 1, -MAX_SAFE - 1] {
        assert_invalid(
            "items limit",
            c.list_batch_items("batch_x", &BatchItemsParams::default().limit(value))
                .await,
        );
        assert_invalid(
            "items cursor",
            c.list_batch_items("batch_x", &BatchItemsParams::default().cursor(value))
                .await,
        );
        assert_invalid(
            "pages limit",
            c.list_crawl_pages("crawl_x", &CrawlPagesParams::default().limit(value))
                .await,
        );
        assert_invalid(
            "pages cursor",
            c.list_crawl_pages("crawl_x", &CrawlPagesParams::default().cursor(value))
                .await,
        );
    }

    for (name, params) in [
        ("max_pages zero", crawl().max_pages(0_u64)),
        ("max_pages too big", crawl().max_pages(MAX_SAFE as u64 + 1)),
        ("max_depth zero", crawl().max_depth(0_u64)),
        ("top_n zero", crawl().top_n(0_u64)),
        ("timeout zero", crawl().timeout(0_u64)),
        (
            "scrape_options list",
            crawl().scrape_options(json!(["markdown"])),
        ),
        (
            "scrape_options unknown format",
            crawl().scrape_options(json!({"formats": ["pdf"]})),
        ),
        (
            "scrape_options raw_bytes",
            crawl().scrape_options(json!({"formats": ["raw_bytes"]})),
        ),
        (
            "scrape_options formats text",
            crawl().scrape_options(json!({"formats": "html"})),
        ),
        (
            "scrape_options formats number",
            crawl().scrape_options(json!({"formats": [1]})),
        ),
        (
            "scrape_options parser number",
            crawl().scrape_options(json!({"parser": 7})),
        ),
        (
            "scrape_options parser null",
            crawl().scrape_options(json!({"parser": null})),
        ),
        ("relative webhook", crawl().webhook("/callback")),
        (
            "webhook without scheme",
            crawl().webhook("hooks.example.com/x"),
        ),
        (
            "webhook with two @",
            crawl().webhook("https://user@team@example.com/"),
        ),
    ] {
        assert_invalid(name, c.create_crawl(&params).await);
    }
    assert_invalid(
        "pages format",
        c.list_crawl_pages(
            "crawl_x",
            &CrawlPagesParams::default().formats([Format::Text]),
        )
        .await,
    );

    assert_invalid(
        "map top_n zero",
        c.create_map(&MapParams::new(URL).top_n(0_u64)).await,
    );
    assert_invalid(
        "answer without task",
        c.create_answer(&AnswerParams::new("")).await,
    );
    for format in [json!(true), json!(1), json!(["a"]), json!(null)] {
        assert_invalid(
            "answer json_format",
            c.create_answer(&AnswerParams::new("t").json_format(format))
                .await,
        );
    }
    assert_invalid(
        "retrieve without id",
        c.retrieve(&RetrieveParams::new("")).await,
    );
    assert_eq!(mock.count(), 0);
}

#[tokio::test]
async fn urls_must_be_exact_absolute_http_uris() {
    let mock = refusing();
    let c = mock.client();
    for url in [
        "",
        "example.com",
        "www.example.com/path",
        "/path",
        "ftp://example.com/x",
        "mailto:a@example.com",
        "https:example.com",
        "https:/example.com",
        "https:///example.com",
        "https://",
        "https://?q=1",
        " https://example.com",
        "https://example.com ",
        "https://exa mple.com",
        "https://example.com/a b",
        "https://example.com\\path",
        "https://example.com/\npath",
        "https://example.com/%zz",
        "https://example.com/%4",
        "https://example.com/100%",
        "https://example.com/a|b",
        "https://example.com/<x>",
        "https://example.com/\"q\"",
        "https://例え.jp/",
        "https://example.com/パス",
        "https://user@team@example.com/",
        "https://a@b@example.com:443/x",
    ] {
        let Err(Error::Validation(message)) = c.create_scrape(&ScrapeParams::new(url)).await else {
            panic!("accepted {url:?}");
        };
        assert!(message.contains("https://"), "{message}");
        assert_invalid(url, c.create_map(&MapParams::new(url)).await);
        assert_invalid(url, c.create_crawl(&CrawlParams::new(url)).await);
        assert_invalid(
            url,
            c.create_batch(&BatchParams::new([BatchInputItem::new(url)]))
                .await,
        );
    }
    assert_eq!(mock.count(), 0);

    let ok = Mock::new(|_, _| Reply::json(common::map()));
    for url in [
        "https://example.com",
        "HTTPS://EXAMPLE.COM/a?b=c#d",
        "http://127.0.0.1:8080/x",
        "https://example.com/%41%2f?q=a+b&c=d;e",
        "https://xn--r8jz45g.jp/%E3%83%91%E3%82%B9",
        "https://user@example.com/[1]!$'()*,",
    ] {
        ok.client().create_map(&MapParams::new(url)).await.unwrap();
        assert_eq!(
            ok.last().json().unwrap()["url"],
            url,
            "the URL must be sent as given"
        );
    }
}

#[tokio::test]
async fn spec_limits_at_the_boundaries_are_sent() {
    let mock = Mock::new(|_, request| {
        let path = request.path().to_owned();
        if path.ends_with("/items") {
            Reply::json(
                json!({"id": "b", "object": "batch", "status": "completed", "items": [], "items_count": 0}),
            )
        } else if path.ends_with("/pages") {
            Reply::json(
                json!({"object": "crawl", "status": "completed", "pages_count": 0, "pages": []}),
            )
        } else if path.starts_with("/v1/batches") {
            Reply::json(common::batch("in_progress"))
        } else {
            Reply::json(common::crawl("in_progress"))
        }
    });
    let c = mock.client();
    // The specification allows any integer from -(2^53 - 1) to 2^53 - 1.
    for limit in [-MAX_SAFE, -1, 0, 1, 10_001, MAX_SAFE] {
        c.list_batch_items("batch_x", &BatchItemsParams::default().limit(limit))
            .await
            .unwrap();
        assert_eq!(
            mock.last().query(),
            [("limit".to_string(), limit.to_string())]
        );
        c.list_crawl_pages("crawl_x", &CrawlPagesParams::default().limit(limit))
            .await
            .unwrap();
        assert_eq!(
            mock.last().query(),
            [("limit".to_string(), limit.to_string())]
        );
    }
    let items = [
        BatchInputItem::new(URL).metadata(metadata(50, 40, 500)),
        BatchInputItem::new(URL).custom_id(1_i64 << 60),
        BatchInputItem::new(URL).custom_id(-(1_i64 << 60)),
        BatchInputItem::new(URL).custom_id(Number::from_f64(1.25).unwrap()),
        BatchInputItem::new(URL).custom_id(u64::MAX),
    ];
    c.create_batch(&BatchParams::new(items)).await.unwrap();
    let sent: Vec<Value> = mock.last().json().unwrap()["items"]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|item| item["custom_id"].clone())
        .collect();
    assert_eq!(
        sent,
        [
            json!(1_i64 << 60),
            json!(-(1_i64 << 60)),
            json!(1.25),
            json!(u64::MAX)
        ]
    );
    // Characters, not bytes: 40 two-byte characters are allowed.
    c.update_batch(
        "batch_x",
        &BatchUpdateParams::new([("é".repeat(40), "ü".repeat(500))]),
    )
    .await
    .unwrap();
    // An update can delete keys, so the client does not count them.
    c.update_batch("batch_x", &BatchUpdateParams::new(metadata(51, 2, 1)))
        .await
        .unwrap();
    c.create_crawl(
        &CrawlParams::new(URL)
            .max_pages(MAX_SAFE as u64)
            .timeout(1_u64),
    )
    .await
    .unwrap();
    assert_eq!(mock.count(), 16);
}

/// Sends one request and returns its JSON body.
async fn body_of<F, Fut, T>(response: Value, send: F) -> Value
where
    F: FnOnce(Client) -> Fut,
    Fut: std::future::Future<Output = Result<T>>,
{
    let mock = Mock::new(move |_, _| Reply::json(response.clone()));
    if let Err(error) = send(mock.client()).await {
        panic!("request failed: {error}");
    }
    mock.last().json().expect("the request has a JSON body")
}

#[tokio::test]
async fn optional_fields_are_left_out_and_spec_forms_are_sent() {
    let body = body_of(common::scrape(), |c| async move {
        c.create_scrape(&ScrapeParams::new(URL).storage(Storage::default()))
            .await
    })
    .await;
    assert_eq!(body, json!({"url_to_scrape": URL, "storage": {}}));

    let params = ScrapeParams::new(URL)
        .formats([Format::Markdown, Format::RawBytes])
        .remove_css_selectors(RemoveCssSelectors::selectors([".ad"]))
        .screenshot(true)
        .remove_images(false)
        .wait_before_scraping(0_u64)
        .actions([json!({"type": "wait", "milliseconds": 100})])
        .metadata([("k", "v")]);
    let body = body_of(common::scrape(), |c| async move {
        c.create_scrape(&params).await
    })
    .await;
    assert_eq!(
        body,
        json!({
            "url_to_scrape": URL, "formats": ["markdown", "raw_bytes"], "remove_css_selectors": [".ad"],
            "screenshot": true, "remove_images": false, "wait_before_scraping": 0,
            "actions": [{"type": "wait", "milliseconds": 100}], "metadata": {"k": "v"}
        })
    );
    for (selectors, wire) in [
        (RemoveCssSelectors::Default, "default"),
        (RemoveCssSelectors::None, "none"),
    ] {
        let params = ScrapeParams::new(URL)
            .remove_css_selectors(selectors)
            .screenshot(json!({"full_page": true}));
        let body = body_of(common::scrape(), |c| async move {
            c.create_scrape(&params).await
        })
        .await;
        assert_eq!(body["remove_css_selectors"], wire);
    }

    let params = BatchParams::new([
        BatchInputItem::new(URL),
        BatchInputItem::new("https://example.org").custom_id(7_i64),
    ])
    .webhook(Webhook::events(
        "https://hooks.example.com/olostep",
        [WebhookEvent::BatchCompleted, WebhookEvent::BatchProgress],
    ));
    let body = body_of(common::batch("in_progress"), |c| async move {
        c.create_batch(&params).await
    })
    .await;
    assert_eq!(
        body,
        json!({
            "items": [{"url": URL}, {"custom_id": 7, "url": "https://example.org"}],
            "webhook": {"url": "https://hooks.example.com/olostep", "events": ["batch.completed", "batch.progress"]}
        })
    );
    let params = BatchParams::new([BatchInputItem::new(URL)])
        .webhook(Webhook::url("https://hooks.example.com/olostep"));
    let body = body_of(common::batch("in_progress"), |c| async move {
        c.create_batch(&params).await
    })
    .await;
    assert_eq!(body["webhook"], "https://hooks.example.com/olostep");

    // The declared scrape_options members are checked, and other members
    // are sent as given.
    let options =
        json!({"formats": ["markdown", "screenshot"], "parser": "p", "future_option": {"a": 1}});
    let params = CrawlParams::new(URL)
        .webhook("https://hooks.example.com/crawl")
        .timeout(30_u64)
        .scrape_options(options.clone());
    let body = body_of(common::crawl("in_progress"), |c| async move {
        c.create_crawl(&params).await
    })
    .await;
    assert_eq!(
        body,
        json!({"start_url": URL, "webhook": "https://hooks.example.com/crawl", "timeout": 30, "scrape_options": options})
    );

    for format in [json!("a short summary"), json!({"capital": ""})] {
        let params = AnswerParams::new("t").json_format(format.clone());
        let body = body_of(common::answer(), |c| async move {
            c.create_answer(&params).await
        })
        .await;
        assert_eq!(body, json!({"task": "t", "json_format": format}));
    }
}

#[test]
fn configuration_is_checked() {
    for base in [
        "http://example.com",
        "http://localhost:8080",
        "http://10.0.0.1",
        "https://user:pass@example.com",
        "https://@example.com",
        "https://example.com/?",
        "https://example.com/#",
        "https://example.com/a",
        "https://example.com/..",
        "https://example.com\\gateway",
        "https://example.com\\",
        "https://example.com/ ",
        " https://example.com",
        "https://example.com\t",
        "ftp://example.com",
        "example.com",
    ] {
        let config = Config::default().api_key("x").base_url(base);
        assert!(
            matches!(Client::with_config(config), Err(Error::Validation(_))),
            "accepted {base}"
        );
    }
    for base in [
        "https://example.com",
        "https://example.com/",
        "http://127.0.0.1:1",
        "http://127.1.2.3",
        "http://[::1]:8080",
        "http://[::ffff:127.0.0.1]",
    ] {
        let config = Config::default().api_key("x").base_url(base);
        assert!(Client::with_config(config).is_ok(), "refused {base}");
    }
    for key in ["", " key", "key ", "line\nbreak", "tab\tkey"] {
        assert!(
            matches!(Client::new(key), Err(Error::Validation(_))),
            "accepted key {key:?}"
        );
    }
    let zero_timeout = Config::default()
        .api_key("x")
        .timeout(std::time::Duration::ZERO);
    assert!(Client::with_config(zero_timeout).is_err());
    assert!(Client::with_config(Config::default().api_key("x").max_response_bytes(0)).is_err());
    let config = Config::default().no_proxy();
    assert!(!config.use_proxy && Config::default().use_proxy);
    assert!(format!("{config:?}").contains("use_proxy: false"));
}

#[tokio::test]
async fn raw_paths_headers_and_methods_are_checked() {
    let mock = refusing();
    let c = mock.client();
    for path in [
        "https://other.example/x",
        "//other.example/x",
        "v1/maps",
        "/a/../x",
        "/a/./x",
        "/%2e%2e/x",
        "/%252e%252e/x",
        "/a\\b",
        "/a%5cb",
        "/a?b=c",
        "/a#b",
        "/a%zz",
        "/v1/maps/x/.. ",
        "/v1/maps/x/..\u{a0}",
        "/v1/a b",
        "/v1/maps ",
        "/a\nb",
    ] {
        assert_invalid(
            path,
            c.raw_request(Method::GET, path, &[], None, HeaderMap::new())
                .await,
        );
    }
    for header in [
        "authorization",
        "proxy-authorization",
        "host",
        "content-length",
        "transfer-encoding",
    ] {
        let mut headers = HeaderMap::new();
        headers.insert(
            header,
            reqwest::header::HeaderValue::from_static("not-the-key"),
        );
        assert_invalid(
            header,
            c.raw_request(Method::GET, "/v1/maps", &[], None, headers)
                .await,
        );
    }
    assert_invalid(
        "TRACE",
        c.raw_request(Method::TRACE, "/v1/maps", &[], None, HeaderMap::new())
            .await,
    );
    assert_invalid(
        "HEAD with a body",
        c.raw_request(
            Method::HEAD,
            "/v1/maps",
            &[],
            Some(json!({})),
            HeaderMap::new(),
        )
        .await,
    );
    assert_eq!(mock.count(), 0);
}

#[tokio::test]
async fn resource_ids_cannot_change_the_path() {
    let mock = refusing();
    let c = mock.client();
    for id in [
        "", ".", "..", "a/b", "../batch", "a\\b", "a%2Fb", "%2e%2e", "a?b", "a#b", "a;b", "a\nb",
        "a\u{0}b",
    ] {
        assert_invalid(id, c.get_batch(id).await);
        assert_invalid(id, c.cancel_batch(id).await);
        assert_invalid(id, c.update_batch(id, &BatchUpdateParams::default()).await);
        assert_invalid(
            id,
            c.list_crawl_pages(id, &CrawlPagesParams::default()).await,
        );
        assert!(path_segment(id).is_err(), "path_segment accepted {id:?}");
    }
    assert_eq!(mock.count(), 0);
}

#[tokio::test]
async fn other_id_characters_are_percent_encoded() {
    let mock = Mock::new(|_, _| Reply::json(common::map()));
    let c = mock.client();
    c.get_map("id with space é").await.unwrap();
    assert_eq!(mock.last().target, "/v1/maps/id%20with%20space%20%C3%A9");
    c.get_map("map_AZaz09-_.~").await.unwrap();
    assert_eq!(mock.last().target, "/v1/maps/map_AZaz09-_.~");
    assert_eq!(path_segment("a b").unwrap(), "a%20b");
}
