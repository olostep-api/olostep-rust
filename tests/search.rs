//! Search requests, categories, validation, and results.
mod common;

use common::{Mock, Reply, refusing};
use olostep::*;
use serde_json::{Value, json};

const MAX_SAFE: u64 = 9_007_199_254_740_991;

fn search_response() -> Value {
    json!({
        "id": "search_1", "created": 1, "query": "",
        "result": {
            "people": [{"name": "Ada", "new_field": 1}],
            "companies": [{"name": "Firm"}],
            "parameters": {"size": 0},
            "links": [{"url": "https://example.com", "new_field": 1}]
        }
    })
}

fn people(p: PeopleSearchParameters) -> SearchCategory {
    SearchCategory::People(Some(p))
}

#[tokio::test]
async fn search_requests_match_the_spec() {
    let cases: Vec<(SearchParams, Value)> = vec![
        (
            SearchParams::new("example query"),
            json!({"query": "example query"}),
        ),
        (
            SearchParams::new("news").category(SearchCategory::Any),
            json!({"query": "news", "category": {"type": "any"}}),
        ),
        (
            SearchParams::new("firms").category(SearchCategory::Companies(None)),
            json!({"query": "firms", "category": {"type": "companies"}}),
        ),
        (
            SearchParams::category_only(people(PeopleSearchParameters::default()))
                .include_domains(Vec::<String>::new())
                .exclude_domains(Vec::<String>::new()),
            json!({"category": {"type": "people", "parameters": {}}, "include_domains": [], "exclude_domains": []}),
        ),
        (
            SearchParams::category_only(people(
                PeopleSearchParameters::default()
                    .job_title("Engineer")
                    .location(" ")
                    .years_of_experience(0_u64),
            )),
            json!({"category": {"type": "people", "parameters": {"job_title": "Engineer", "location": " ", "years_of_experience": 0}}}),
        ),
        (
            SearchParams::new("firms")
                .category(SearchCategory::Companies(Some(
                    CompanySearchParameters::default()
                        .size(MAX_SAFE)
                        .revenue_usd(0_u64),
                )))
                .limit(25_u64)
                .scrape_options(
                    SearchScrapeOptions::default()
                        .timeout(60_u64)
                        .formats([Format::Markdown]),
                ),
            json!({
                "query": "firms",
                "category": {"type": "companies", "parameters": {"size": MAX_SAFE, "revenue_usd": 0}},
                "limit": 25, "scrape_options": {"formats": ["markdown"], "timeout": 60}
            }),
        ),
        (
            SearchParams::new("private")
                .zero_data_retention(true)
                .limit(5),
            json!({"query": "private", "zero_data_retention": true, "limit": 5}),
        ),
    ];
    for (params, want) in cases {
        let mock = Mock::new(|_, _| Reply::json(search_response()));
        let response = mock.client().create_search(&params).await.unwrap();
        let request = mock.last();
        assert_eq!(
            (request.method.as_str(), request.path()),
            ("POST", "/v1/searches")
        );
        assert_eq!(request.json(), Some(want));
        // A people or companies search without a query returns "query": "".
        assert_eq!(response.data.query, "");
        let result = response.data.result.unwrap();
        assert_eq!((result.people.len(), result.companies.len()), (1, 1));
        assert_eq!(result.parameters.unwrap()["size"], 0);
        assert_eq!(result.links[0].url, "https://example.com");
        assert_eq!(response.raw_json["result"]["people"][0]["new_field"], 1);
        // The category survives a JSON round trip.
        let copy: SearchParams =
            serde_json::from_value(serde_json::to_value(&params).unwrap()).unwrap();
        assert_eq!(copy, params);
    }
}

#[tokio::test]
async fn invalid_searches_stop_before_transport() {
    let invalid = [
        (
            "zero retention with scrape_options",
            SearchParams::new("q")
                .zero_data_retention(true)
                .scrape_options(SearchScrapeOptions::default()),
        ),
        (
            "zero retention with storage",
            SearchParams::new("q")
                .zero_data_retention(true)
                .storage(Storage::expires_in("1d")),
        ),
        ("empty query", SearchParams::default()),
        ("limit zero", SearchParams::new("q").limit(0_u64)),
        ("limit too high", SearchParams::new("q").limit(26_u64)),
        (
            "scrape timeout zero",
            SearchParams::new("q").scrape_options(SearchScrapeOptions::default().timeout(0_u64)),
        ),
        (
            "scrape timeout too high",
            SearchParams::new("q").scrape_options(SearchScrapeOptions::default().timeout(61_u64)),
        ),
        (
            "scrape format",
            SearchParams::new("q")
                .scrape_options(SearchScrapeOptions::default().formats([Format::Screenshot])),
        ),
        (
            "any without query",
            SearchParams::category_only(SearchCategory::Any),
        ),
        (
            "people without query or filters",
            SearchParams::category_only(SearchCategory::People(None)),
        ),
        (
            "companies without query",
            SearchParams::category_only(SearchCategory::Companies(None)),
        ),
        (
            "empty people filter",
            SearchParams::category_only(people(PeopleSearchParameters::default().job_title(""))),
        ),
        (
            "years of experience too high",
            SearchParams::category_only(people(
                PeopleSearchParameters::default().years_of_experience(MAX_SAFE + 1),
            )),
        ),
        (
            "company size zero",
            SearchParams::category_only(SearchCategory::Companies(Some(
                CompanySearchParameters::default().size(0_u64),
            ))),
        ),
        (
            "empty company name",
            SearchParams::new("q").category(SearchCategory::Companies(Some(
                CompanySearchParameters::default().name(""),
            ))),
        ),
        (
            "revenue too high",
            SearchParams::category_only(SearchCategory::Companies(Some(
                CompanySearchParameters::default().revenue_usd(MAX_SAFE + 1),
            ))),
        ),
    ];
    let mock = refusing();
    let client = mock.client();
    for (name, params) in invalid {
        assert!(
            matches!(
                client.create_search(&params).await,
                Err(Error::Validation(_))
            ),
            "{name}"
        );
    }
    assert_eq!(mock.count(), 0);
}

#[tokio::test]
async fn null_result_lists_are_empty() {
    let mock = Mock::new(|_, _| {
        Reply::json(json!({"id": "q", "created": 1, "query": "q",
            "result": {"links": null, "people": null, "companies": null}}))
    });
    let response = mock.client().get_search("q").await.unwrap();
    let result = response.data.result.unwrap();
    assert!(result.links.is_empty() && result.people.is_empty() && result.companies.is_empty());
}

#[tokio::test]
async fn malformed_search_results_are_decode_errors() {
    for result in [
        json!({"links": "not a list"}),
        json!({"links": [{"title": "no url"}]}),
        json!({"people": [1]}),
    ] {
        let mock = Mock::new(move |_, _| {
            Reply::json(json!({"id": "q", "created": 1, "query": "q", "result": result.clone()}))
        });
        assert!(matches!(
            mock.client().get_search("q").await,
            Err(Error::Decode(_))
        ));
    }
}
