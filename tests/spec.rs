//! Checks the wire fixtures against the OpenAPI specification of 4 December
//! 2026, offline, and checks that every typed operation needs the response
//! fields that the specification requires.
mod common;

use common::{Mock, Reply};
use olostep::*;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

const SPEC: &str = include_str!("fixtures/openapi-2026-12-04.json");
const FIXTURES: &str = include_str!("fixtures/wire-cases.json");

fn load(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn cases() -> Vec<Value> {
    load(FIXTURES)["cases"].as_array().unwrap().clone()
}

/// Finds the operation for a concrete method and path, such as
/// GET /v1/batches/batch_fixture/items for /v1/batches/{batchId}/items.
fn operation<'a>(spec: &'a Value, method: &str, path: &str) -> Option<&'a Value> {
    let segments: Vec<_> = path.split('/').collect();
    spec["paths"]
        .as_object()?
        .iter()
        .find_map(|(template, item)| {
            let parts: Vec<_> = template.split('/').collect();
            let matches = parts.len() == segments.len()
                && parts
                    .iter()
                    .zip(&segments)
                    .all(|(part, segment)| part.starts_with('{') || part == segment);
            matches
                .then(|| item.get(method.to_ascii_lowercase()))
                .flatten()
        })
}

fn success_schema(op: &Value, status: u64) -> Option<&Value> {
    op["responses"][status.to_string()]["content"]["application/json"].get("schema")
}

fn request_schema(op: &Value) -> Option<&Value> {
    op["requestBody"]["content"]["application/json"].get("schema")
}

fn required(schema: &Value) -> Vec<String> {
    schema["required"]
        .as_array()
        .map(|names| {
            names
                .iter()
                .map(|n| n.as_str().unwrap().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn has_type(value: &Value, kind: &str) -> bool {
    match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        "number" => value.is_number(),
        "integer" => {
            value.is_i64() || value.is_u64() || value.as_f64().is_some_and(|f| f.fract() == 0.0)
        }
        _ => true,
    }
}

/// Lists where a value breaks a schema: a wrong JSON type, a wrong constant
/// or enum value, or a missing required property. It covers the keywords
/// that the Olostep contract uses.
fn schema_errors(schema: &Value, value: &Value, at: &str) -> Vec<String> {
    for keyword in ["anyOf", "oneOf"] {
        if let Some(alternatives) = schema[keyword].as_array() {
            let results: Vec<_> = alternatives
                .iter()
                .map(|alternative| schema_errors(alternative, value, at))
                .collect();
            return match results.iter().any(Vec::is_empty) {
                true => Vec::new(),
                false => results.into_iter().next().unwrap_or_default(),
            };
        }
    }
    if let Some(kind) = schema["type"].as_str()
        && !has_type(value, kind)
    {
        return vec![format!("{at}: want {kind}, got {value}")];
    }
    if let Some(constant) = schema.get("const")
        && constant != value
    {
        return vec![format!("{at}: want {constant}, got {value}")];
    }
    if let Some(allowed) = schema["enum"].as_array()
        && !allowed.contains(value)
    {
        return vec![format!("{at}: {value} is not in {schema}")];
    }
    let mut errors = Vec::new();
    if let Some(object) = value.as_object() {
        for name in required(schema) {
            if !object.contains_key(&name) {
                errors.push(format!("{at}.{name}: missing"));
            }
        }
        for (name, child) in object {
            if let Some(property) = schema["properties"].get(name) {
                errors.extend(schema_errors(property, child, &format!("{at}.{name}")));
            }
        }
    }
    if let (Some(items), Some(array)) = (schema.get("items"), value.as_array()) {
        for (i, child) in array.iter().enumerate() {
            errors.extend(schema_errors(items, child, &format!("{at}[{i}]")));
        }
    }
    errors
}

/// Lists query parameters that the operation does not declare, and
/// required query parameters that are missing.
fn query_errors(op: &Value, names: &[&str]) -> Vec<String> {
    let parameters: Vec<&Value> = op["parameters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["in"] == "query")
        .collect();
    let mut errors: Vec<String> = names
        .iter()
        .filter(|name| !parameters.iter().any(|p| p["name"] == **name))
        .map(|name| format!("query parameter {name} is not in the spec"))
        .collect();
    for parameter in parameters.iter().filter(|p| p["required"] == true) {
        let name = parameter["name"].as_str().unwrap();
        if !names.contains(&name) {
            errors.push(format!("required query parameter {name} is missing"));
        }
    }
    errors
}

#[test]
fn query_checker_finds_problems() {
    let spec = load(SPEC);
    let retrieve = operation(&spec, "GET", "/v1/retrieve").unwrap();
    assert!(query_errors(retrieve, &["retrieve_id", "formats"]).is_empty());
    assert_eq!(
        query_errors(retrieve, &["formats"]).len(),
        1,
        "a missing retrieve_id must be found"
    );
    assert_eq!(query_errors(retrieve, &["retrieve_id", "page"]).len(), 1);
}

#[test]
fn wire_fixtures_match_the_spec() {
    let spec = load(SPEC);
    for case in cases() {
        let id = case["id"].as_str().unwrap();
        let request = &case["request"];
        let method = request["method"].as_str().unwrap();
        let path = request["path"].as_str().unwrap();
        let op = operation(&spec, method, path)
            .unwrap_or_else(|| panic!("{id}: the spec has no {method} {path}"));
        let names: Vec<&str> = request["query"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pair| pair[0].as_str().unwrap())
            .collect();
        let errors = query_errors(op, &names);
        assert!(errors.is_empty(), "{id}: {errors:?}");
        match (request.get("json"), request_schema(op)) {
            (None, Some(schema)) => assert!(
                required(schema).is_empty(),
                "{id}: the spec requires a body"
            ),
            (None, None) => {}
            (Some(_), None) => panic!("{id}: the spec has no request body"),
            (Some(body), Some(schema)) => {
                for name in body.as_object().unwrap().keys() {
                    assert!(
                        schema["properties"].get(name).is_some(),
                        "{id}: request field {name} is not in the spec"
                    );
                }
                let errors = schema_errors(schema, body, "request");
                assert!(errors.is_empty(), "{id}: {errors:?}");
            }
        }
        let response = &case["response"];
        let schema =
            success_schema(op, response["status"].as_u64().unwrap()).unwrap_or_else(|| {
                panic!("{id}: the spec has no JSON response {}", response["status"])
            });
        let errors = schema_errors(schema, &response["json"], "response");
        assert!(errors.is_empty(), "{id}: {errors:?}");
    }
}

/// Calls the typed operation of a fixture and returns its raw JSON.
async fn call(id: &str, c: &Client) -> Result<Value> {
    let url = "https://example.com";
    Ok(match id {
        "createScrape" => c.create_scrape(&ScrapeParams::new(url)).await?.raw_json,
        "getScrape" => c.get_scrape("s").await?.raw_json,
        "createBatch" => {
            let params = BatchParams::new([BatchInputItem::new(url)]);
            c.create_batch(&params).await?.raw_json
        }
        "getBatch" => c.get_batch("b").await?.raw_json,
        "updateBatchMetadata" => {
            c.update_batch("b", &BatchUpdateParams::default())
                .await?
                .raw_json
        }
        "cancelBatch" => c.cancel_batch("b").await?.raw_json,
        "listBatchItems" => {
            c.list_batch_items("b", &BatchItemsParams::default())
                .await?
                .raw_json
        }
        "createCrawl" => c.create_crawl(&CrawlParams::new(url)).await?.raw_json,
        "getCrawl" => c.get_crawl("c").await?.raw_json,
        "listCrawlPages" => {
            c.list_crawl_pages("c", &CrawlPagesParams::default())
                .await?
                .raw_json
        }
        "createMap" => c.create_map(&MapParams::new(url)).await?.raw_json,
        "getMap" => c.get_map("m").await?.raw_json,
        "createAnswer" => c.create_answer(&AnswerParams::new("t")).await?.raw_json,
        "getAnswer" => c.get_answer("a").await?.raw_json,
        "createSearch" => c.create_search(&SearchParams::new("q")).await?.raw_json,
        "getSearch" => c.get_search("q").await?.raw_json,
        "retrieve" => c.retrieve(&RetrieveParams::new("r")).await?.raw_json,
        other => panic!("unmapped operation {other}"),
    })
}

#[tokio::test]
async fn typed_operations_require_spec_fields() {
    let spec = load(SPEC);
    let body = Arc::new(Mutex::new(Value::Null));
    let served = body.clone();
    let mock = Mock::new(move |_, _| Reply::json(served.lock().unwrap().clone()));
    let client = mock.client();
    let mut checked = 0;
    for case in cases() {
        let id = case["id"].as_str().unwrap();
        let request = &case["request"];
        let op = operation(
            &spec,
            request["method"].as_str().unwrap(),
            request["path"].as_str().unwrap(),
        )
        .unwrap();
        let schema = success_schema(op, case["response"]["status"].as_u64().unwrap()).unwrap();
        let full = case["response"]["json"].as_object().unwrap().clone();

        let mut minimal = serde_json::Map::new();
        minimal.insert("unknown_field".into(), json!({"kept": true}));
        for name in required(schema) {
            minimal.insert(name.clone(), full[&name].clone());
        }
        *body.lock().unwrap() = Value::Object(minimal);
        let raw = call(id, &client)
            .await
            .unwrap_or_else(|e| panic!("{id}: a body with only the required fields: {e}"));
        assert_eq!(raw["unknown_field"], json!({"kept": true}), "{id}");

        for name in required(schema) {
            for variant in ["missing", "null"] {
                let mut fields = full.clone();
                fields.remove(&name);
                if variant == "null" {
                    fields.insert(name.clone(), Value::Null);
                }
                *body.lock().unwrap() = Value::Object(fields);
                let result = call(id, &client).await;
                assert!(
                    matches!(result, Err(Error::Decode(_))),
                    "{id}: {variant} {name} was accepted"
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 60, "only {checked} required-field checks ran");
}

#[test]
fn schema_checker_finds_problems() {
    let schema = json!({"type": "object", "required": ["id", "count"], "properties": {
        "id": {"type": "string"},
        "count": {"type": "integer"},
        "kind": {"anyOf": [{"type": "string", "const": "batch"}, {"type": "null"}]}
    }});
    for (body, want) in [
        (r#"{"id":"a","count":2.0}"#, 0),
        (r#"{"id":"a","count":2,"kind":null}"#, 0),
        (r#"{"count":2}"#, 1),
        (r#"{"id":1,"count":2.5}"#, 2),
        (r#"{"id":"a","count":1,"kind":"crawl"}"#, 1),
    ] {
        let errors = schema_errors(&schema, &load(body), "body");
        assert_eq!(errors.len(), want, "{body}: {errors:?}");
    }
}
