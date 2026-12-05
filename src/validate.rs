//! Input checks that run before any request. Each message is built from the
//! same constants that the check uses.
use crate::{
    AnswerParams, BatchInputItem, BatchItemsParams, BatchParams, BatchUpdateParams,
    CrawlPagesParams, CrawlParams, CustomId, Error, Format, MapParams, Metadata, Result,
    RetrieveParams, ScrapeParams, Webhook, number::MAX_SAFE_INTEGER,
};
use reqwest::Url;
use serde_json::Value;

/// The largest integer that the API accepts.
pub(crate) const MAX_SAFE: u64 = MAX_SAFE_INTEGER as u64;
pub(crate) const MAX_METADATA_KEYS: usize = 50;
pub(crate) const MAX_METADATA_KEY_CHARS: usize = 40;
pub(crate) const MAX_METADATA_VALUE_CHARS: usize = 500;
const COUNTRY_CODE_CHARS: usize = 2;
const HTTP_SCHEMES: [&str; 2] = ["https://", "http://"];
/// The characters other than letters, digits, and `%` that RFC 3986 allows
/// in a URI.
const URI_SYMBOLS: &str = "-._~:/?#[]@!$&'()*+,;=";
/// The formats that crawl `scrape_options.formats` accepts.
const CRAWL_SCRAPE_FORMATS: [&str; 5] = ["html", "markdown", "text", "json", "screenshot"];
/// The formats that crawl pages and search scrapes accept.
pub(crate) const PAGE_FORMATS: [Format; 2] = [Format::Html, Format::Markdown];

pub(crate) fn check(ok: bool, message: impl FnOnce() -> String) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::Validation(message()))
    }
}

/// Checks an optional integer against an inclusive range.
pub(crate) fn range(name: &str, value: Option<u64>, min: u64, max: u64) -> Result<()> {
    check(value.is_none_or(|v| (min..=max).contains(&v)), || {
        format!("{name} must be from {min} to {max}")
    })
}

/// From 1 to 2^53 - 1, for fields with `exclusiveMinimum: 0`.
fn positive(name: &str, value: Option<u64>) -> Result<()> {
    range(name, value, 1, MAX_SAFE)
}

/// From 0 to 2^53 - 1.
fn safe(name: &str, value: Option<u64>) -> Result<()> {
    range(name, value, 0, MAX_SAFE)
}

/// From -(2^53 - 1) to 2^53 - 1, for signed integers such as cursors.
fn signed(name: &str, value: Option<i64>) -> Result<()> {
    check(value.is_none_or(|v| v.unsigned_abs() <= MAX_SAFE), || {
        format!("{name} must be from -{MAX_SAFE} to {MAX_SAFE}")
    })
}

/// Only URI characters, and `%` only before two hex digits.
fn is_uri_text(value: &str) -> bool {
    let bytes = value.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'%' {
            let escape = bytes.get(i + 1..i + 3);
            if !escape.is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit)) {
                return false;
            }
            i += 3;
            continue;
        }
        if !(b.is_ascii_alphanumeric() || URI_SYMBOLS.as_bytes().contains(&b)) {
            return false;
        }
        i += 1;
    }
    true
}

/// An absolute `https://` or `http://` URL with a host, checked as the
/// exact text that is sent. Only RFC 3986 characters and valid `%XX`
/// escapes are allowed. Forms that a URL parser would repair, such as
/// `https:example.com`, `https:///example.com`, spaces, backslashes,
/// non-ASCII text, or `%zz`, are refused.
pub(crate) fn http_url(name: &str, value: &str) -> Result<()> {
    let rest = HTTP_SCHEMES.iter().find_map(|scheme| {
        value
            .get(..scheme.len())
            .filter(|prefix| prefix.eq_ignore_ascii_case(scheme))
            .map(|_| &value[scheme.len()..])
    });
    let authority = rest.map(|rest| rest.split(['/', '?', '#']).next().unwrap_or(""));
    // A parser repairs a second `@`, but the original text is what is sent.
    let one_at = authority.is_some_and(|a| a.matches('@').count() <= 1);
    let exact = is_uri_text(value);
    let parsed = Url::parse(value).is_ok_and(|url| url.host_str().is_some_and(|h| !h.is_empty()));
    check(
        authority.is_some_and(|a| !a.is_empty()) && one_at && exact && parsed,
        || {
            format!(
                "{name} must be an absolute URL that starts with https:// (or http://), such as https://example.com, with spaces and other special characters percent-encoded"
            )
        },
    )
}

fn country(value: Option<&String>) -> Result<()> {
    check(
        value.is_none_or(|c| c.chars().count() == COUNTRY_CODE_CHARS),
        || format!("country must be a {COUNTRY_CODE_CHARS}-letter ISO 3166-1 code"),
    )
}

pub(crate) fn metadata(value: Option<&Metadata>) -> Result<()> {
    let Some(map) = value else {
        return Ok(());
    };
    check(map.len() <= MAX_METADATA_KEYS, || {
        format!("metadata can have at most {MAX_METADATA_KEYS} keys")
    })?;
    metadata_entries(map)
}

/// The length of each key and value, without the number of keys. An update
/// can delete keys, so the client leaves the key count to the API.
pub(crate) fn metadata_entries(map: &Metadata) -> Result<()> {
    check(
        map.keys()
            .all(|k| k.chars().count() <= MAX_METADATA_KEY_CHARS),
        || format!("metadata keys can have at most {MAX_METADATA_KEY_CHARS} characters"),
    )?;
    check(
        map.values()
            .all(|v| v.chars().count() <= MAX_METADATA_VALUE_CHARS),
        || format!("metadata values can have at most {MAX_METADATA_VALUE_CHARS} characters"),
    )
}

/// Only the formats in `allowed`.
pub(crate) fn formats(name: &str, values: &[Format], allowed: &[Format]) -> Result<()> {
    check(values.iter().all(|f| allowed.contains(f)), || {
        let names: Vec<_> = allowed.iter().map(|f| f.as_str()).collect();
        format!("{name} can only be {}", names.join(" or "))
    })
}

/// A JSON value of one of the documented kinds.
fn json_kind(name: &str, value: Option<&Value>, ok: fn(&Value) -> bool, kinds: &str) -> Result<()> {
    check(value.is_none_or(ok), || format!("{name} must be {kinds}"))
}

impl ScrapeParams {
    pub(crate) fn validate(&self) -> Result<()> {
        http_url("url_to_scrape", &self.url_to_scrape)?;
        check(self.formats.as_ref().is_none_or(|f| !f.is_empty()), || {
            "formats must not be empty when set".into()
        })?;
        safe("wait_before_scraping", self.wait_before_scraping)?;
        country(self.country.as_ref())?;
        check(
            self.actions.iter().flatten().all(|action| {
                action
                    .get("type")
                    .is_some_and(|kind| kind.is_string() && action.is_object())
            }),
            || "each action must be a JSON object with a string type".into(),
        )?;
        json_kind(
            "screenshot",
            self.screenshot.as_ref(),
            |v| v.is_boolean() || v.is_object(),
            "a JSON boolean or object",
        )?;
        json_kind(
            "screen_size",
            self.screen_size.as_ref(),
            Value::is_object,
            "a JSON object",
        )?;
        metadata(self.metadata.as_ref())
    }
}

impl CustomId {
    fn validate(&self) -> Result<()> {
        match self {
            Self::Text(text) => check(!text.is_empty(), || {
                "custom_id must not be an empty string".into()
            }),
            Self::Number(_) => Ok(()),
        }
    }
}

impl BatchInputItem {
    fn validate(&self) -> Result<()> {
        http_url("each item url", &self.url)?;
        self.custom_id.as_ref().map_or(Ok(()), CustomId::validate)?;
        metadata(self.metadata.as_ref())
    }
}

impl BatchParams {
    pub(crate) fn validate(&self) -> Result<()> {
        check(!self.items.is_empty(), || "items must not be empty".into())?;
        self.items.iter().try_for_each(BatchInputItem::validate)?;
        country(self.country.as_ref())?;
        metadata(self.metadata.as_ref())?;
        match &self.webhook {
            None => Ok(()),
            Some(Webhook::Url(url)) | Some(Webhook::Events { url, .. }) => {
                http_url("webhook url", url)
            }
        }
    }
}

impl BatchUpdateParams {
    pub(crate) fn validate(&self) -> Result<()> {
        metadata_entries(&self.metadata)
    }
}

impl BatchItemsParams {
    pub(crate) fn validate(&self) -> Result<()> {
        signed("limit", self.limit)?;
        signed("cursor", self.cursor)
    }
}

impl CrawlParams {
    pub(crate) fn validate(&self) -> Result<()> {
        http_url("start_url", &self.start_url)?;
        positive("max_pages", self.max_pages)?;
        positive("max_depth", self.max_depth)?;
        positive("top_n", self.top_n)?;
        positive("timeout", self.timeout)?;
        if let Some(webhook) = &self.webhook {
            http_url("webhook", webhook)?;
        }
        crawl_scrape_options(self.scrape_options.as_ref())
    }
}

/// A JSON object. Its declared members must have their declared forms:
/// `formats` is a list of known formats, and `parser` is a string. Other
/// members are sent as given.
fn crawl_scrape_options(value: Option<&Value>) -> Result<()> {
    let Some(value) = value else {
        return Ok(());
    };
    let Some(options) = value.as_object() else {
        return Err(Error::invalid("scrape_options must be a JSON object"));
    };
    if let Some(formats) = options.get("formats") {
        let known = formats.as_array().is_some_and(|list| {
            list.iter().all(|f| {
                f.as_str()
                    .is_some_and(|f| CRAWL_SCRAPE_FORMATS.contains(&f))
            })
        });
        check(known, || {
            format!(
                "scrape_options.formats must be a list of {}",
                CRAWL_SCRAPE_FORMATS.join(", ")
            )
        })?;
    }
    check(options.get("parser").is_none_or(Value::is_string), || {
        "scrape_options.parser must be a string".into()
    })
}

impl CrawlPagesParams {
    pub(crate) fn validate(&self) -> Result<()> {
        signed("limit", self.limit)?;
        signed("cursor", self.cursor)?;
        formats("formats", &self.formats, &PAGE_FORMATS)
    }
}

impl MapParams {
    pub(crate) fn validate(&self) -> Result<()> {
        http_url("url", &self.url)?;
        positive("top_n", self.top_n)
    }
}

impl AnswerParams {
    pub(crate) fn validate(&self) -> Result<()> {
        check(!self.task.is_empty(), || "task is required".into())?;
        json_kind(
            "json_format",
            self.json_format.as_ref(),
            |v| v.is_string() || v.is_object(),
            "a JSON object or string",
        )
    }
}

impl RetrieveParams {
    pub(crate) fn validate(&self) -> Result<()> {
        check(!self.retrieve_id.is_empty(), || {
            "retrieve_id is required".into()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_are_checked_as_sent() {
        for url in [
            "https://example.com",
            "http://a.b/c?d#e",
            "HTTPS://EXAMPLE.COM",
        ] {
            assert!(http_url("url", url).is_ok(), "{url}");
        }
        for url in [
            "https:example.com",
            "https:///a",
            "example.com",
            "https://a b",
            "https://a\\b",
            "ftp://a",
        ] {
            assert!(http_url("url", url).is_err(), "{url}");
        }
    }

    #[test]
    fn messages_use_the_limits() {
        let too_many: Metadata = (0..=MAX_METADATA_KEYS)
            .map(|i| (i.to_string(), String::new()))
            .collect();
        let Err(Error::Validation(message)) = metadata(Some(&too_many)) else {
            panic!("accepted {} keys", too_many.len());
        };
        assert!(
            message.contains(&MAX_METADATA_KEYS.to_string()),
            "{message}"
        );
    }
}
