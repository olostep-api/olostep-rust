# Olostep Rust SDK

This crate is the Rust client for the [Olostep API](https://docs.olostep.com). Olostep scrapes web pages, crawls and maps websites, answers questions from the web, and runs web searches. The client is async and uses Tokio, Reqwest, and Serde.

The crate covers scrapes, batches, crawls, maps, answers, searches, and stored content. Each response has a typed view, the full JSON body, the HTTP status, and the headers. For other endpoints, use a raw request.

## Install

Add the crate and Tokio to your project:

```sh
cargo add olostep@0.1
cargo add tokio --features macros,rt-multi-thread
```

Or add them to `Cargo.toml` by hand:

```toml
[dependencies]
olostep = "0.1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

The minimum supported Rust version is 1.88.

The client needs a Tokio runtime with the I/O and time drivers. `#[tokio::main]` creates one. If you build a runtime by hand, call `enable_all()` on the builder. Without the time driver, requests and waits panic.

## Quick start

Get an API key from the [Olostep dashboard](https://www.olostep.com). Put it in the `OLOSTEP_API_KEY` environment variable. Then scrape a page:

```rust,no_run
use olostep::{Client, Format, ScrapeParams};

#[tokio::main]
async fn main() -> olostep::Result<()> {
    let client = Client::from_env()?;
    let params = ScrapeParams::new("https://example.com").formats([Format::Markdown]);
    let response = client.create_scrape(&params).await?;
    println!("scrape ID: {}", response.data.id);
    if let Some(markdown) = &response.data.result.markdown_content {
        println!("{markdown}");
    }
    Ok(())
}
```

This example sends one scrape request, which uses credits. The `examples` folder has two complete programs: `scrape.rs` and `wait.rs`.

## Configuration

`Client::from_env()` reads the key from the `OLOSTEP_API_KEY` environment variable. `Client::new(key)` takes the key as an argument. To change other settings, build a `Config`:

```rust,no_run
use olostep::{Client, Config};
use std::time::Duration;

fn client(key: String) -> olostep::Result<Client> {
    Client::with_config(Config::default().api_key(key).timeout(Duration::from_secs(30)))
}
```

| Setting | Default | Meaning |
| --- | --- | --- |
| `api_key` | none | The API key. Without it, the client reads `OLOSTEP_API_KEY`. |
| `base_url` | `https://api.olostep.com` | The API origin, with no path, query, or user name. |
| `timeout` | 90 seconds | The time limit for one HTTP exchange, including the response body. |
| `max_response_bytes` | 32 MiB | The size limit for one response body. |
| `use_proxy` | `true` | Whether HTTPS requests use a proxy from the environment. `Config::no_proxy()` sets it to `false`. |

Create one client and reuse it. Clones share one connection pool.

Each request type has a `new` function for its required fields, or a `Default`, and a setter for each optional field. For example, `CrawlParams::new(url).max_pages(50)`. An optional field that you do not set is left out of the request.

The client follows these rules:

- It uses HTTPS. It accepts plain HTTP only for a loopback IP address, such as `http://127.0.0.1:8080` for a local test server. It does not accept the name `localhost`, because a name can point to any address.
- It uses HTTP/1.1 and Rustls. It does not decompress response bodies, so `raw_body` holds the bytes as received. These settings stay the same when another crate in your project enables more Reqwest features.
- It does not follow redirects. A redirect response is an `Error::Api` with the 3xx status.
- It does not retry requests. This includes POST, PATCH, PUT, and DELETE.
- It checks the inputs of each typed method before it sends a request. For example, a metadata key can have at most 40 characters. A URL must start with `https://` or `http://` and must be a valid URI as sent: percent-encode spaces, non-ASCII characters, and other special characters, and write each `%` as part of a `%XX` escape.
- It refuses resource IDs that are empty, `.` or `..`, or that contain `/`, a backslash, `?`, `#`, `%`, `;`, or a control character. It percent-encodes other characters.
- `Debug` and `Display` output never shows the API key, request URLs, headers, or response bodies.

### Proxies

By default, HTTPS requests use the proxy that these environment variables name: `HTTPS_PROXY` or `https_proxy`, then `ALL_PROXY` or `all_proxy`. Hosts in `NO_PROXY` or `no_proxy` skip the proxy. If a crate in your project enables the `system-proxy` feature of Reqwest, Reqwest also reads the proxy settings of macOS and Windows.

The client sends HTTPS requests through the proxy in an encrypted tunnel (`CONNECT`), so a normal proxy cannot read the API key. A proxy that inspects TLS traffic can read it, if the machine trusts that proxy's certificate authority. To connect to the API directly, without any proxy from the environment or the system settings, use `Config::default().no_proxy()`.

Plain HTTP requests to a loopback address never use a proxy, because the proxy would see the key.

## Examples

Each example below is an async function that takes a client. Add it to your program and call it from `main`.

### Scrapes

```rust,no_run
use olostep::{Client, Format, RemoveCssSelectors, ScrapeParams};

async fn scrape(client: &Client) -> olostep::Result<()> {
    let params = ScrapeParams::new("https://example.com")
        .formats([Format::Markdown, Format::Html])
        .remove_css_selectors(RemoveCssSelectors::Default);
    let scrape = client.create_scrape(&params).await?;
    let again = client.get_scrape(&scrape.data.id).await?;
    println!("{}", again.data.retrieve_id);
    Ok(())
}
```

### Batches

A batch scrapes many URLs. `create_batch` returns when the API accepts the batch. Wait for it, then read its items page by page.

Without a status filter, the API lists only completed items. Failed items are listed only with `BatchItemStatus::Failed`. To account for every item, walk the batch twice, as in this example:

```rust,no_run
use olostep::{
    BatchInputItem, BatchItemStatus, BatchItemsParams, BatchParams, Client, PaginationOptions,
    WaitOptions,
};
use std::time::Duration;

async fn batch(client: &Client) -> olostep::Result<()> {
    let params = BatchParams::new([
        BatchInputItem::new("https://example.com").custom_id("home"),
        BatchInputItem::new("https://example.org").custom_id(2),
    ]);
    let batch = client.create_batch(&params).await?;
    let id = batch.data.id;
    let options = WaitOptions::new(Duration::from_secs(600), Duration::from_secs(5));
    client.wait_for_batch(&id, options).await?;
    let completed = BatchItemsParams::default().status(BatchItemStatus::Completed);
    client
        .for_each_batch_page(&id, completed, PaginationOptions::default(), |page| {
            for item in &page.data.items {
                println!("done: {} {} {}", item.custom_id, item.url, item.retrieve_id);
            }
            Ok(())
        })
        .await?;
    let failed = BatchItemsParams::default().status(BatchItemStatus::Failed);
    let mut failures = 0;
    client
        .for_each_batch_page(&id, failed, PaginationOptions::default(), |page| {
            failures += page.data.items.len();
            Ok(())
        })
        .await?;
    println!("{failures} items failed");
    Ok(())
}
```

A `custom_id` is a nonempty string or any JSON number. The API returns each `custom_id` as text, so a numeric ID of `2` comes back as `"2"`. Items without a `custom_id` get an ID from the API.

`update_batch` changes the batch metadata. An empty string value deletes that key. `cancel_batch` cancels the items that have not started:

```rust,no_run
use olostep::Client;

async fn cancel(client: &Client, batch_id: &str) -> olostep::Result<()> {
    let result = client.cancel_batch(batch_id).await?;
    println!("canceled {} of {} items", result.data.canceled_count, result.data.total_count);
    Ok(())
}
```

### Crawls

```rust,no_run
use olostep::{Client, CrawlPagesParams, CrawlParams, PaginationOptions, WaitOptions};
use std::time::Duration;

async fn crawl(client: &Client) -> olostep::Result<()> {
    let params = CrawlParams::new("https://example.com").max_pages(20).timeout(120);
    let crawl = client.create_crawl(&params).await?;
    let id = crawl.data.id;
    client.wait_for_crawl(&id, WaitOptions::new(Duration::from_secs(600), Duration::from_secs(5))).await?;
    client
        .for_each_crawl_page(&id, CrawlPagesParams::default(), PaginationOptions::default(), |page| {
            for found in &page.data.pages {
                println!("{} {}", found.url, found.retrieve_id);
            }
            Ok(())
        })
        .await
}
```

The crawl `timeout` is in seconds.

### Maps

```rust,no_run
use olostep::{Client, MapParams};

async fn map(client: &Client) -> olostep::Result<()> {
    let map = client.create_map(&MapParams::new("https://example.com")).await?;
    for url in &map.data.urls {
        println!("{url}");
    }
    Ok(())
}
```

### Answers

This example uses the `json!` macro. Add `serde_json` to your project first: `cargo add serde_json`.

```rust,no_run
use olostep::{AnswerParams, Client};
use serde_json::json;

async fn answer(client: &Client) -> olostep::Result<()> {
    let params = AnswerParams::new("What is the capital of France?").json_format(json!({"capital": ""}));
    let answer = client.create_answer(&params).await?;
    if let Some(result) = answer.data.result {
        println!("{}", result.json_content.unwrap_or_default());
    }
    Ok(())
}
```

`json_format` can be a JSON object or a string that describes the answer.

### Searches

A web search needs a query. A people or companies search can send parameters instead of a query.

```rust,no_run
use olostep::{Client, PeopleSearchParameters, SearchCategory, SearchParams};

async fn search(client: &Client) -> olostep::Result<()> {
    let web = client.create_search(&SearchParams::new("rust http client").limit(5)).await?;
    for link in web.data.result.iter().flat_map(|r| &r.links) {
        println!("{}", link.url);
    }

    let filters = PeopleSearchParameters::default().job_title("CTO").location("Berlin");
    let people = SearchParams::category_only(SearchCategory::People(Some(filters)));
    let response = client.create_search(&people).await?;
    for person in response.data.result.iter().flat_map(|r| &r.people) {
        println!("{person:?}");
    }
    Ok(())
}
```

The results of a people or companies search come only in the response of `create_search`. `get_search` returns HTTP 404 for these searches, so keep the response. A people or companies search without a query has `""` in `query`.

### Retrieve

Scrapes, batch items, and crawl pages have a `retrieve_id`. Use it to read the stored content.

```rust,no_run
use olostep::{Client, Format, RetrieveParams};

async fn retrieve(client: &Client, retrieve_id: &str) -> olostep::Result<()> {
    let params = RetrieveParams::new(retrieve_id).formats([Format::Markdown]);
    let content = client.retrieve(&params).await?;
    println!("{}", content.data.markdown_content.unwrap_or_default());
    Ok(())
}
```

The response can leave out `success`. When it has `success`, it must be `true`: `false` or `null` gives `Error::Decode`.

### Raw requests

`raw_request` calls endpoints and fields that the typed methods do not cover. It sends JSON to the configured origin with the same rules as the typed methods.

```rust,no_run
use olostep::{path_segment, Client, HeaderMap, Method};

async fn schedule(client: &Client, schedule_id: &str) -> olostep::Result<()> {
    let path = format!("/v1/schedules/{}", path_segment(schedule_id)?);
    let response = client.raw_request(Method::GET, &path, &[], None, HeaderMap::new()).await?;
    println!("HTTP {}: {}", response.status, response.raw_json);
    Ok(())
}
```

The path must be an absolute path such as `/v1/schedules`. Encode each ID in the path with `path_segment`, which applies the ID rules above. Put query parameters in the `query` argument as pairs. Repeated keys are kept. The client refuses paths with `..`, `?`, or `#`, and it refuses the `Authorization`, `Proxy-Authorization`, `Host`, `Content-Length`, and `Transfer-Encoding` headers. The client sets them itself, so the framing always matches the JSON body that it sends.

A raw response can be any JSON value or an empty body. An empty body gives `Value::Null`. Check `raw_body` to tell an empty body from a JSON `null`.

## Responses

`ApiResponse<T>` has five fields:

- `data`: the typed view, such as `Scrape`, `Batch`, or `Search`.
- `raw_json`: the full body as `serde_json::Value`.
- `raw_body`: the body bytes.
- `status`: the HTTP status.
- `headers`: the response headers.

Each typed view follows the response schema of the API specification. A field that the specification requires is not an `Option`. If it is missing or `null`, or if a typed field has the wrong JSON type, the method returns `Error::Decode`. Typed methods need a JSON object body, also with status 204, and each nested typed object must also be a JSON object, not an array.

The type checks cover the typed fields only. Some fields are JSON maps or lists whose members stay raw JSON, and the client checks only that the field is an object or a list: `metadata` (on every resource and on crawl page lists, for example `failed_urls`), `ScrapeResult::page_metadata` and `links_on_page`, `SearchResult::parameters`, `people`, and `companies`, and `Content::network_calls`. Check the members that you read. Fields that the specification does not declare are not typed; read them from `raw_json`.

Integers, such as `total_urls`, are `i64`. The client reads them exactly as the API wrote them. It accepts whole numbers written as `3.0` or `3e0`, and it refuses `2.5`, `2.0000000000000001`, and values beyond 2^53 - 1. Other numbers, such as `credits_consumed`, are `serde_json::Number`.

## Errors

Every method returns `olostep::Result<T>`. The error type `olostep::Error` has these variants:

| Variant | Meaning |
| --- | --- |
| `Validation` | The client refused the configuration or the request. It sent nothing. |
| `Transport` | The connection failed or the request timed out. The request may have reached the API. |
| `Api` | The API answered with a status outside 200 to 299. |
| `Decode` | The API answered with a success status, but the body has the wrong shape. |
| `ResponseTooLarge` | A success body is larger than `max_response_bytes`. |
| `WaitTimeout` | A wait reached its deadline. The job can still be running. |
| `UnexpectedJobState` | A wait read a status other than `completed` or `in_progress`. `raw_body` holds that status response. |
| `Pagination` | A page walk stopped early. The error has the reason and the cursor to continue from. |
| `Visitor` | Your page visitor returned this error. |

`ApiError` and `DecodeError` keep the status and the headers, such as `Retry-After`. Call `raw_body()` to read the body. If an error body is larger than `max_response_bytes`, `ApiError` keeps its start, and `body_truncated()` returns `true`. If reading an error body fails, for example because the body stalls past the timeout, `ApiError` still has the status and the headers, and `body_error()` returns the read error. `DecodeError::json_error()` returns the `serde_json::Error` that stopped the decoding. These calls can return sensitive server content, so the error messages and the source chain never include them. A `TransportError` has no request URL, because a raw request can carry secrets in its query.

`Error::is_timeout()` is true for a request timeout and for an expired wait. `Error::status()` returns the HTTP status, when there is one.

The client does not retry. If a POST fails with a transport error, the API may have received it. Check the state with a GET request before you send it again. The HTTP layer can resend a request on a new connection only when a reused idle connection fails before any byte of the request is written.

## Pagination and polling

`wait_for_batch` and `wait_for_crawl` read a job until its status is `completed`. They send only GET requests. `WaitOptions` has two values:

- `max_wait` is the deadline for the whole wait. It starts when the future first runs, normally when you `.await` it. It covers every request and every pause. When it passes, the wait stops at once, even during a request, and returns `Error::WaitTimeout`.
- `poll_interval` is the pause between two requests.

The deadline is cooperative. Tokio checks it while the wait waits for the network or a pause. Decoding a response does not wait, so a wait can return a result a little after the deadline.

A status other than `completed` or `in_progress` stops the wait with `Error::UnexpectedJobState`. Its `raw_body` holds the job as the API returned it, byte for byte, for example with the `error` of a failed batch, so you do not need another request to read it. `serde_json::from_slice::<Batch>(&raw_body)` gives the typed batch. A failed request stops the wait with that error.

`for_each_batch_page` and `for_each_crawl_page` call your function once for each page. A page without a cursor is the last page. A batch page with no items and the cursor `0` is also the last page: the API returns it when a status filter matches nothing. An empty page with another cursor continues to that cursor. `PaginationOptions::max_pages` limits the number of pages. The default is 100. The walk stops with `Error::Pagination` in these cases:

- `RepeatedCursor`: the API returned a cursor that the walk already used.
- `BudgetExhausted`: the walk read `max_pages` pages. `next_cursor` is where to continue.
- `InvalidCursor`: a crawl cursor is not a whole number. Crawl cursors such as `2.0` are accepted.

Your function can stop the walk with an error, for example `Err(olostep::Error::visitor(my_error))`. It is synchronous. To do async work, send the items to a bounded channel. A walk reads the pages that exist now. Wait for the job first if you need the complete list.

To cancel a request, a wait, or a walk, drop its future. For example, use `tokio::time::timeout` or `tokio::select!`. Dropping a future stops the local work only. It does not cancel the job on the server. To cancel a batch, call `cancel_batch`.

## Known limitations

- Typed methods cover scrapes, batches, crawls, maps, answers, searches, and retrieve. Schedules, monitors, files, feedback, and credits have no typed methods. Use `raw_request` for them.
- Some request fields have no typed field, for example `screen_size` on batch items. Use `raw_request` to send them.
- URLs must start with `https://` or `http://`. The live API also accepts a URL without a scheme, such as `example.com`, but version 0.1 refuses it on purpose.
- Two request fields follow the Olostep API reference, not the OpenAPI specification: `fast_mode` on searches, and `storage` on scrapes, crawls, maps, answers, and searches. The specification lists `storage` on batches.
- `Config` has no option for a custom HTTP client, TLS roots, or a proxy URL. It can only turn proxies off, with `Config::no_proxy()`.
- TLS uses Rustls with the aws-lc-rs crypto provider, through Reqwest. Building it needs a C compiler. There is no feature flag to choose another TLS backend.
- The page visitor is synchronous.
- The live API can differ from the OpenAPI specification that this version follows.

## Versioning

This crate follows [Semantic Versioning](https://semver.org). Versions before 1.0.0 can change the API in a minor version, for example from 0.1 to 0.2. Patch versions, such as 0.1.1, do not break the API.

The public API uses some types from other crates: `Method`, `HeaderMap`, `HeaderName`, `HeaderValue`, and the Reqwest error inside `TransportError` from Reqwest, and `Value`, `Number`, `Map`, and `Error` from serde_json. An update of Reqwest or serde_json to a new breaking version, for example Reqwest 0.13 to 0.14, can break code that uses these types. Such an update comes only in a new minor version of this crate before 1.0.0.

## License

MIT. See the `LICENSE` file.
