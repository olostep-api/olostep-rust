//! Web, people, and company searches.
use crate::{
    ApiResponse, Client, Format, Result, Search, Storage,
    client::{Call, collection_path, resource_path},
    operations::SEARCHES,
    validate::{MAX_SAFE, PAGE_FORMATS, check, formats, range},
};
use reqwest::Method;
use serde::{Deserialize, Serialize};

const MIN_SEARCH_LIMIT: u64 = 1;
const MAX_SEARCH_LIMIT: u64 = 25;
const MIN_SCRAPE_TIMEOUT_SECONDS: u64 = 1;
const MAX_SCRAPE_TIMEOUT_SECONDS: u64 = 60;

/// Asks the search to also scrape each result.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SearchScrapeOptions {
    /// Scrape formats: [`Format::Html`] or [`Format::Markdown`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub formats: Option<Vec<Format>>,
    /// CSS selectors to remove from each page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remove_css_selectors: Option<String>,
    /// The time limit for each scrape, from 1 to 60 seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
}

setters!(SearchScrapeOptions {
    formats: list Format,
    remove_css_selectors: value String,
    timeout: number u64,
});

/// The inputs of [`Client::create_search`].
///
/// ```
/// let params = olostep::SearchParams::new("rust http client").limit(5);
/// assert_eq!(params.limit, Some(5));
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SearchParams {
    /// The search in natural language. It is required, except for a people
    /// or companies search with parameters. An empty query is not sent.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub query: String,
    /// A web, people, or companies search. `None` is a web search.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<SearchCategory>,
    /// The number of links to return, from 1 to 25.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    /// Search only these domains.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_domains: Option<Vec<String>>,
    /// Skip these domains.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclude_domains: Option<Vec<String>>,
    /// Also scrapes each result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scrape_options: Option<SearchScrapeOptions>,
    /// Asks the API not to keep the search data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zero_data_retention: Option<bool>,
    /// Asks for a faster, less thorough search. This field follows the
    /// Olostep API reference; the OpenAPI specification does not list it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fast_mode: Option<bool>,
    /// How long the API keeps the result. This field follows the Olostep API
    /// reference; the OpenAPI specification does not list it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage: Option<Storage>,
}

impl SearchParams {
    /// A web search for this query.
    pub fn new(query: impl Into<String>) -> Self {
        Self {
            query: query.into(),
            ..Self::default()
        }
    }

    /// A people or companies search with filters and no query.
    pub fn category_only(category: SearchCategory) -> Self {
        Self {
            category: Some(category),
            ..Self::default()
        }
    }
}

setters!(SearchParams {
    category: value SearchCategory,
    limit: number u64,
    include_domains: strings String,
    exclude_domains: strings String,
    scrape_options: value SearchScrapeOptions,
    zero_data_retention: value bool,
    fast_mode: value bool,
    storage: value Storage,
});

/// Filters for a people search. Text filters must not be empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PeopleSearchParameters {
    /// The person's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The job title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_title: Option<String>,
    /// The location.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// Years of experience, at most 2^53 - 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub years_of_experience: Option<u64>,
    /// The current employer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_employer: Option<String>,
}

setters!(PeopleSearchParameters {
    name: value String,
    job_title: value String,
    location: value String,
    years_of_experience: number u64,
    current_employer: value String,
});

/// Filters for a company search. Text filters must not be empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CompanySearchParameters {
    /// The company name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The location.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// The number of employees, from 1 to 2^53 - 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// The yearly revenue in US dollars, at most 2^53 - 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revenue_usd: Option<u64>,
}

setters!(CompanySearchParameters {
    name: value String,
    location: value String,
    size: number u64,
    revenue_usd: number u64,
});

/// The kind of search. It is sent as `{"type": ..., "parameters": ...}`.
///
/// `None` parameters are left out. `Some` with every field `None` is
/// sent as `{}`. A people or companies search without parameters needs a
/// query.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "CategoryWire", into = "CategoryWire")]
#[non_exhaustive]
pub enum SearchCategory {
    /// A web search. It needs a query.
    Any,
    /// A search for people profiles.
    People(Option<PeopleSearchParameters>),
    /// A search for company profiles.
    Companies(Option<CompanySearchParameters>),
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum CategoryWire {
    Any {},
    People {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parameters: Option<PeopleSearchParameters>,
    },
    Companies {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parameters: Option<CompanySearchParameters>,
    },
}

impl From<CategoryWire> for SearchCategory {
    fn from(wire: CategoryWire) -> Self {
        match wire {
            CategoryWire::Any {} => Self::Any,
            CategoryWire::People { parameters } => Self::People(parameters),
            CategoryWire::Companies { parameters } => Self::Companies(parameters),
        }
    }
}

impl From<SearchCategory> for CategoryWire {
    fn from(category: SearchCategory) -> Self {
        match category {
            SearchCategory::Any => Self::Any {},
            SearchCategory::People(parameters) => Self::People { parameters },
            SearchCategory::Companies(parameters) => Self::Companies { parameters },
        }
    }
}

impl SearchCategory {
    fn has_parameters(&self) -> bool {
        matches!(self, Self::People(Some(_)) | Self::Companies(Some(_)))
    }

    fn validate(&self) -> Result<()> {
        match self {
            Self::Any | Self::People(None) | Self::Companies(None) => Ok(()),
            Self::People(Some(p)) => {
                check(
                    no_empty_text(&[&p.name, &p.job_title, &p.location, &p.current_employer]),
                    || "people filters must be nonempty strings".into(),
                )?;
                range("years_of_experience", p.years_of_experience, 0, MAX_SAFE)
            }
            Self::Companies(Some(c)) => {
                check(no_empty_text(&[&c.name, &c.location]), || {
                    "company filters must be nonempty strings".into()
                })?;
                range("size", c.size, 1, MAX_SAFE)?;
                range("revenue_usd", c.revenue_usd, 0, MAX_SAFE)
            }
        }
    }
}

fn no_empty_text(fields: &[&Option<String>]) -> bool {
    fields
        .iter()
        .all(|field| field.as_ref().is_none_or(|text| !text.is_empty()))
}

impl SearchParams {
    fn validate(&self) -> Result<()> {
        range("limit", self.limit, MIN_SEARCH_LIMIT, MAX_SEARCH_LIMIT)?;
        if let Some(options) = &self.scrape_options {
            range(
                "scrape_options.timeout",
                options.timeout,
                MIN_SCRAPE_TIMEOUT_SECONDS,
                MAX_SCRAPE_TIMEOUT_SECONDS,
            )?;
            formats(
                "scrape_options.formats",
                options.formats.as_deref().unwrap_or_default(),
                &PAGE_FORMATS,
            )?;
        }
        // The API refuses this combination with HTTP 400.
        check(
            self.zero_data_retention != Some(true)
                || (self.scrape_options.is_none() && self.storage.is_none()),
            || "zero_data_retention cannot be combined with scrape_options or storage".into(),
        )?;
        match &self.category {
            None | Some(SearchCategory::Any) => {
                check(!self.query.is_empty(), || "query is required".into())
            }
            Some(category) => {
                category.validate()?;
                check(!self.query.is_empty() || category.has_parameters(), || {
                    "query is required unless a people or companies search has parameters".into()
                })
            }
        }
    }
}

impl Client {
    /// Runs a web search, or a people or companies search with
    /// [`SearchParams::category`].
    ///
    /// The results of a people or companies search come only in this
    /// response: [`Client::get_search`] returns HTTP 404 for them.
    pub async fn create_search(&self, params: &SearchParams) -> Result<ApiResponse<Search>> {
        params.validate()?;
        let path = collection_path(SEARCHES);
        self.call(Call::send(Method::POST, &path, Some(params))?)
            .await
    }

    /// Reads a web search by its ID. People and companies searches cannot be
    /// read again; the API returns HTTP 404 for them.
    pub async fn get_search(&self, id: &str) -> Result<ApiResponse<Search>> {
        let path = resource_path(SEARCHES, id, "")?;
        self.call(Call::get(&path, &[])).await
    }
}
