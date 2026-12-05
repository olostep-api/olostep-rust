//! Waits for an existing batch, then prints the finished items and counts
//! the failed ones.
//!
//! Run it with `OLOSTEP_API_KEY=... cargo run --example wait -- BATCH_ID`.
//! It only reads the batch. It does not create or change a job.
use olostep::{BatchItemStatus, BatchItemsParams, Client, PaginationOptions, WaitOptions};
use std::time::Duration;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let id = std::env::args()
        .nth(1)
        .ok_or("usage: cargo run --example wait -- BATCH_ID")?;
    let client = Client::from_env()?;
    let options = WaitOptions::new(Duration::from_secs(300), Duration::from_secs(5));
    client.wait_for_batch(&id, options).await?;

    // Without a status filter, the API lists only completed items.
    let completed = BatchItemsParams::default()
        .status(BatchItemStatus::Completed)
        .limit(100);
    client
        .for_each_batch_page(&id, completed, PaginationOptions::default(), |page| {
            for item in &page.data.items {
                println!("{}\t{}\t{}", item.custom_id, item.url, item.retrieve_id);
            }
            Ok(())
        })
        .await?;

    // Failed items are listed only with the failed filter.
    let failed = BatchItemsParams::default()
        .status(BatchItemStatus::Failed)
        .limit(100);
    let mut failures = 0;
    client
        .for_each_batch_page(&id, failed, PaginationOptions::default(), |page| {
            for item in &page.data.items {
                eprintln!("failed: {}\t{}", item.custom_id, item.url);
            }
            failures += page.data.items.len();
            Ok(())
        })
        .await?;
    println!("{failures} items failed");
    Ok(())
}
