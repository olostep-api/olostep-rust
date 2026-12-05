//! Every public operation against the shared wire fixtures.
mod common;

use common::{KEY, Mock, Reply};
use olostep::*;
use serde_json::{Value, json};
use std::collections::HashSet;

const FIXTURES: &str = include_str!("fixtures/wire-cases.json");
const OPERATIONS: [&str; 17] = [
    "createScrape",
    "getScrape",
    "createBatch",
    "getBatch",
    "updateBatchMetadata",
    "cancelBatch",
    "listBatchItems",
    "createCrawl",
    "getCrawl",
    "listCrawlPages",
    "createMap",
    "getMap",
    "createAnswer",
    "getAnswer",
    "createSearch",
    "getSearch",
    "retrieve",
];

fn cases() -> Vec<Value> {
    let suite: Value = serde_json::from_str(FIXTURES).unwrap();
    suite["cases"].as_array().unwrap().clone()
}

fn case(id: &str) -> Value {
    cases()
        .into_iter()
        .find(|c| c["id"] == id)
        .unwrap_or_else(|| panic!("no fixture case {id}"))
}

/// Serves the fixture response, and checks the recorded request against the
/// fixture request after the call.
struct Fixture {
    case: Value,
    mock: Mock,
}

impl Fixture {
    fn new(id: &str) -> Self {
        let case = case(id);
        let response = case["response"].clone();
        let mock = Mock::new(move |_, _| {
            let mut reply = Reply::bytes(
                response["status"].as_u64().unwrap() as u16,
                serde_json::to_vec(&response["json"]).unwrap(),
            );
            reply.headers = response["headers"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap().into()))
                .collect();
            reply
        });
        Self { case, mock }
    }

    fn client(&self) -> Client {
        self.mock.client()
    }

    fn check<T>(&self, response: &ApiResponse<T>) {
        let (want, got) = (&self.case["request"], self.mock.requests());
        assert_eq!(got.len(), 1, "{}: one request", self.case["id"]);
        let request = &got[0];
        assert_eq!(request.method, want["method"].as_str().unwrap());
        assert_eq!(request.path(), want["path"].as_str().unwrap());
        assert_eq!(request.version, "HTTP/1.1");
        let mut query: Vec<(String, String)> = want["query"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p[0].as_str().unwrap().into(), p[1].as_str().unwrap().into()))
            .collect();
        query.sort();
        assert_eq!(request.query(), query, "{}: query", self.case["id"]);
        assert_eq!(request.headers["authorization"], format!("Bearer {KEY}"));
        assert_eq!(request.headers["accept"], "application/json");
        assert!(request.headers["user-agent"].starts_with("olostep-rust/"));
        assert!(!request.headers.contains_key("accept-encoding"));
        // An absent fixture body means that the request has no body at all.
        assert_eq!(
            request.json(),
            want.get("json").cloned(),
            "{}: body",
            self.case["id"]
        );
        if want.get("json").is_some() {
            assert_eq!(request.headers["content-type"], "application/json");
        }

        let expected = &self.case["response"];
        assert_eq!(response.status as u64, expected["status"].as_u64().unwrap());
        for (name, value) in expected["headers"].as_object().unwrap() {
            assert_eq!(response.headers[name.as_str()], value.as_str().unwrap());
        }
        assert_eq!(response.raw_json, expected["json"]);
        let body: Value = serde_json::from_slice(&response.raw_body).unwrap();
        assert_eq!(body, expected["json"]);
    }
}

#[test]
fn fixture_file_has_each_operation_once() {
    let cases = cases();
    assert_eq!(cases.len(), OPERATIONS.len());
    let mut seen = HashSet::new();
    for case in &cases {
        let id = case["id"].as_str().unwrap();
        assert_eq!(case["operation_id"], case["id"], "operation_id of {id}");
        assert!(seen.insert(id), "duplicate fixture {id}");
    }
    assert_eq!(seen, OPERATIONS.into_iter().collect());
}

#[tokio::test]
async fn create_scrape() {
    let f = Fixture::new("createScrape");
    let params = ScrapeParams::new("https://example.com")
        .formats([Format::Markdown])
        .wait_before_scraping(0_u64)
        .remove_css_selectors(RemoveCssSelectors::selectors(["nav", ".ads"]));
    let r = f.client().create_scrape(&params).await.unwrap();
    f.check(&r);
    assert_eq!(r.data.id, "scrape_fixture");
    assert_eq!(r.data.object, "scrape");
    assert_eq!(r.data.created, 1_764_547_200);
    assert_eq!(r.data.retrieve_id, "retrieve_fixture");
    assert_eq!(
        r.data.result.markdown_content.as_deref(),
        Some("# Example Domain")
    );
    // Fields that the specification does not declare stay in raw_json.
    assert_eq!(r.raw_json["future_field"], json!({"preserved": true}));
}

#[tokio::test]
async fn get_scrape() {
    let f = Fixture::new("getScrape");
    let r = f.client().get_scrape("scrape_fixture").await.unwrap();
    f.check(&r);
    assert_eq!(r.data.url, "https://example.com");
}

#[tokio::test]
async fn create_batch() {
    let f = Fixture::new("createBatch");
    let params = BatchParams::new([
        BatchInputItem::new("https://example.com").custom_id("item-1"),
        BatchInputItem::new("https://example.org").custom_id(2_i64),
    ])
    .metadata([("source", "sdk-fixture")])
    .webhook(Webhook::events(
        "https://hooks.example.com/olostep",
        [WebhookEvent::BatchCompleted],
    ));
    let r = f.client().create_batch(&params).await.unwrap();
    f.check(&r);
    assert_eq!(r.data.id, "batch_fixture");
    assert_eq!(r.data.status, "in_progress");
    assert_eq!(r.data.created.as_f64(), Some(1_764_547_200.5));
    assert_eq!((r.data.total_urls, r.data.completed_urls), (2, 0));
}

#[tokio::test]
async fn create_batch_with_storage() {
    // The shared fixture has no storage, so this test sets the expected body.
    // create_batch above shows that an unset storage is left out.
    let mut f = Fixture::new("createBatch");
    f.case["request"]["json"] = json!({
        "items": [{"url": "https://example.com"}],
        "storage": {"expires_in": "30d"}
    });
    let params = BatchParams::new([BatchInputItem::new("https://example.com")])
        .storage(Storage::expires_in("30d"));
    let r = f.client().create_batch(&params).await.unwrap();
    f.check(&r);
    assert_eq!(r.data.id, "batch_fixture");
}

#[tokio::test]
async fn get_batch() {
    let f = Fixture::new("getBatch");
    let r = f.client().get_batch("batch_fixture").await.unwrap();
    f.check(&r);
    assert_eq!(r.data.metadata.unwrap()["source"], "sdk-fixture");
}

#[tokio::test]
async fn update_batch_metadata() {
    let f = Fixture::new("updateBatchMetadata");
    let params = BatchUpdateParams::new([("source", ""), ("owner", "example")]);
    let r = f
        .client()
        .update_batch("batch_fixture", &params)
        .await
        .unwrap();
    f.check(&r);
    assert_eq!(r.data.metadata.unwrap()["owner"], "example");
}

#[tokio::test]
async fn cancel_batch() {
    let f = Fixture::new("cancelBatch");
    let r = f.client().cancel_batch("batch_fixture").await.unwrap();
    f.check(&r);
    assert_eq!(
        (
            r.data.total_count,
            r.data.done_count,
            r.data.in_flight_count,
            r.data.canceled_count
        ),
        (2, 1, 0, 1)
    );
}

#[tokio::test]
async fn list_batch_items() {
    let f = Fixture::new("listBatchItems");
    let params = BatchItemsParams::default()
        .status(BatchItemStatus::Completed)
        .cursor(0)
        .limit(2);
    let r = f
        .client()
        .list_batch_items("batch_fixture", &params)
        .await
        .unwrap();
    f.check(&r);
    assert_eq!(r.data.id, "batch_fixture");
    // The fixture writes items_count as 2.0.
    assert_eq!(r.data.items_count, 2);
    assert_eq!(r.data.cursor, None);
    let ids: Vec<_> = r.data.items.iter().map(|i| i.custom_id.as_str()).collect();
    assert_eq!(ids, ["item-1", "2"]);
    assert_eq!(r.data.items[1].retrieve_id, "retrieve_fixture_2");
}

#[tokio::test]
async fn create_crawl() {
    let f = Fixture::new("createCrawl");
    let params = CrawlParams::new("https://example.com")
        .max_pages(2_u64)
        .follow_robots_txt(false);
    let r = f.client().create_crawl(&params).await.unwrap();
    f.check(&r);
    assert_eq!(r.data.id, "crawl_fixture");
    assert_eq!(r.data.start_url, "https://example.com");
    assert_eq!(r.data.max_pages.and_then(|n| n.as_u64()), Some(2));
}

#[tokio::test]
async fn get_crawl() {
    let f = Fixture::new("getCrawl");
    let r = f.client().get_crawl("crawl_fixture").await.unwrap();
    f.check(&r);
    assert_eq!(r.data.status, "in_progress");
}

#[tokio::test]
async fn list_crawl_pages() {
    let f = Fixture::new("listCrawlPages");
    let params = CrawlPagesParams::default()
        .cursor(0)
        .limit(2)
        .formats([Format::Html, Format::Markdown]);
    let r = f
        .client()
        .list_crawl_pages("crawl_fixture", &params)
        .await
        .unwrap();
    f.check(&r);
    assert_eq!(r.data.crawl_id.as_deref(), Some("crawl_fixture"));
    assert_eq!(r.data.pages[0].id, "page_fixture");
    assert_eq!(r.data.pages[0].is_external, Some(false));
    // The fixture writes the cursor as 2.0.
    assert_eq!(r.data.next_cursor().unwrap(), Some(2));
}

#[tokio::test]
async fn create_map() {
    let f = Fixture::new("createMap");
    let params = MapParams::new("https://example.com").include_subdomain(false);
    let r = f.client().create_map(&params).await.unwrap();
    f.check(&r);
    assert_eq!(r.data.urls_count, 1);
    assert_eq!(r.data.urls, ["https://example.com"]);
    assert_eq!(r.raw_json["future_field"], true);
}

#[tokio::test]
async fn get_map() {
    let f = Fixture::new("getMap");
    let r = f.client().get_map("map_fixture").await.unwrap();
    f.check(&r);
    assert_eq!(r.data.id, "map_fixture");
}

#[tokio::test]
async fn create_answer() {
    let f = Fixture::new("createAnswer");
    let params = AnswerParams::new("Describe example.com").json_format(json!({"name": "string"}));
    let r = f.client().create_answer(&params).await.unwrap();
    f.check(&r);
    assert_eq!(r.data.task, "Describe example.com");
    assert_eq!(
        r.data.result.unwrap().json_content.as_deref(),
        Some("{\"name\":\"Example\"}")
    );
}

#[tokio::test]
async fn get_answer() {
    let f = Fixture::new("getAnswer");
    let r = f.client().get_answer("answer_fixture").await.unwrap();
    f.check(&r);
    assert_eq!(r.data.id, "answer_fixture");
}

#[tokio::test]
async fn create_search() {
    let f = Fixture::new("createSearch");
    let params = SearchParams::new("example domain")
        .limit(2_u64)
        .include_domains(Vec::<String>::new());
    let r = f.client().create_search(&params).await.unwrap();
    f.check(&r);
    assert_eq!(r.data.credits_consumed.and_then(|n| n.as_f64()), Some(1.0));
    let result = r.data.result.unwrap();
    assert_eq!(result.links[0].url, "https://example.com");
    assert_eq!(r.raw_json["result"]["links"][0]["title"], "Example Domain");
}

#[tokio::test]
async fn get_search() {
    let f = Fixture::new("getSearch");
    let r = f.client().get_search("search_fixture").await.unwrap();
    f.check(&r);
    assert_eq!(r.data.query, "example domain");
}

#[tokio::test]
async fn retrieve() {
    let f = Fixture::new("retrieve");
    let params = RetrieveParams::new("retrieve_fixture").formats([Format::Html, Format::Markdown]);
    let r = f.client().retrieve(&params).await.unwrap();
    f.check(&r);
    assert_eq!(r.data.html_content.as_deref(), Some("<h1>Example</h1>"));
    assert_eq!(r.raw_json["future_field"], true);
}
