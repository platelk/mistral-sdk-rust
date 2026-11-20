//! The manual live tier of `mistral-workflows`: the test calls the real
//! Mistral Workflows whoami endpoint through `Client::from_env()`, so it is
//! `#[ignore]`d and runs only with
//! `MISTRAL_API_KEY=... cargo test -p mistral-workflows --test live -- --ignored`.
//! A default `cargo test` never runs this test and never calls Mistral.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "live test tier: expect() is the failure path"
)]

use mistral_api::Client;
use mistral_workflows::whoami::fetch_worker_info;

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_whoami() {
    let client = Client::from_env().expect("MISTRAL_API_KEY must be set for the live tier");
    let info = fetch_worker_info(&client)
        .await
        .expect("fetch_worker_info must succeed");
    assert!(
        !info.scheduler_url.is_empty(),
        "whoami returned no scheduler url"
    );
}
