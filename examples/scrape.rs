//! Scrapes one page and prints its Markdown.
//!
//! Run it with `OLOSTEP_API_KEY=... cargo run --example scrape`. It sends one
//! scrape request, which uses credits.
use olostep::{Client, Format, ScrapeParams};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::from_env()?;
    let params = ScrapeParams::new("https://example.com").formats([Format::Markdown]);
    let response = client.create_scrape(&params).await?;
    println!("Scrape {} (HTTP {})", response.data.id, response.status);
    if let Some(markdown) = &response.data.result.markdown_content {
        println!("{markdown}");
    }
    Ok(())
}
