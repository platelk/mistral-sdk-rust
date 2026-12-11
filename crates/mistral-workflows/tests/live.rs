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
    clippy::collapsible_if,
    clippy::default_trait_access,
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

#[tokio::test]
#[ignore = "live: needs MISTRAL_API_KEY"]
async fn live_workflows_lists() {
    use mistral_api::{Error, RequestOptions};
    use mistral_workflows::Workflows;

    fn skip_if_untitled(label: &str, err: &Error) -> bool {
        if let Error::Api { status, .. } = err {
            if *status == 403 || *status == 404 {
                eprintln!("SKIP {label}: HTTP {status} (endpoint untitled on this key)");
                return true;
            }
        }
        false
    }
    macro_rules! unwrap_or_skip {
        ($label:expr, $res:expr) => {
            match $res {
                Ok(v) => v,
                Err(e) if skip_if_untitled($label, &e) => return,
                Err(e) => panic!("{}: {e}", $label),
            }
        };
    }

    let client = Client::from_env().expect("MISTRAL_API_KEY must be set for the live tier");
    let opts = RequestOptions::default();
    let wf = Workflows::new(client);
    let _ = unwrap_or_skip!("workflows.list", wf.list(&Default::default(), &opts).await);
    let _ = unwrap_or_skip!(
        "deployments.list",
        wf.list_deployments(&Default::default(), &opts).await
    );
    let _ = unwrap_or_skip!(
        "schedules.list",
        wf.list_schedules(&Default::default(), &opts).await
    );
    let _ = unwrap_or_skip!(
        "triggers.list",
        wf.list_triggers(&Default::default(), &opts).await
    );
    let _ = unwrap_or_skip!("webhooks.list", wf.list_webhooks(&opts).await);
}
