//! Acceptance tests for destinations (`GET/POST /v1/observability/destinations`,
//! `GET/PUT/DELETE /v1/observability/destinations/{destination_id}`) against a
//! stub server.
//!
//! Deterministic: zero backoff base, no sleeps, no network beyond the
//! loopback stub.

#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::too_many_lines,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use std::time::Duration;

use mistral_api::destinations::{
    CreateDestinationRequest, DestinationProtocol, DestinationsScope, ListDestinations,
    PipelineConfigSampling, PipelineConfigSelector, SourceKind, UpdateDestinationRequest,
};
use mistral_api::{ApiKey, Client, Error, Nullable, RequestOptions, RetryPolicy};
use mistral_test_support::{Reply, StubServer};
use serde_json::{Map, Value, json};

fn client(base: &str) -> Client {
    Client::builder(ApiKey::new("k".to_owned()))
        .base_url(base)
        .retry(RetryPolicy {
            max_retries: 0,
            backoff_base: Duration::ZERO,
        })
        .build()
        .unwrap()
}

fn destination_json() -> Value {
    json!({
        "id": "d1",
        "workspace_id": "w1",
        "name": "Dest",
        "slug": "dest",
        "enabled": true,
        "selectors": [{"source_kind": "span", "filter": "env = prod", "weird": 1}],
        "sampling": {"type": "attribute_hash", "attribute": "trace_id", "percentage": 50.0, "weird": 2},
        "protocol": "http/json",
        "endpoint": "https://export.example.com",
        "insecure": false,
        "header_names": ["Authorization"],
        "created_at": "2026-01-01T00:00:00Z",
        "updated_at": "2026-01-02T00:00:00Z",
        "weird": 3
    })
}

#[tokio::test]
async fn list_create_get_update_delete_decode() {
    let stub = StubServer::start(vec![
        Reply::json(200, json!({
            "destinations": {
                "count": 2,
                "results": [
                    destination_json(),
                    {"id": "d2", "selectors": [{"source_kind": "weird-kind"}], "sampling": null, "protocol": "weird-proto"}
                ],
                "next": null,
                "previous": "prev-cursor",
                "weird": 4
            },
            "scope": "workspace",
            "weird": 5
        })),
        Reply::json(201, destination_json()),
        Reply::json(200, destination_json()),
        Reply::json(200, destination_json()),
        Reply::bytes(204, Vec::new()),
    ])
    .await;
    let client = client(&stub.base_url());
    let destinations = client.destinations();
    let opts = RequestOptions::default();

    let list = destinations
        .list(
            &ListDestinations {
                page_size: Some(10),
                page: Some(2),
                q: Nullable::Value("acc".to_owned()),
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(list.scope, Some(DestinationsScope::Workspace));
    assert_eq!(list.extra.get("weird"), Some(&json!(5)));
    let page = list.destinations.unwrap();
    assert_eq!(page.count, Some(2));
    assert_eq!(page.results.len(), 2);
    assert_eq!(page.next, Nullable::Null);
    assert_eq!(page.previous, Nullable::Value("prev-cursor".to_owned()));
    assert_eq!(page.extra.get("weird"), Some(&json!(4)));
    let first = &page.results[0];
    assert_eq!(first.id.as_deref(), Some("d1"));
    assert_eq!(first.workspace_id.as_deref(), Some("w1"));
    assert_eq!(first.protocol, Some(DestinationProtocol::HttpJson));
    assert_eq!(first.selectors.len(), 1);
    assert_eq!(first.selectors[0].source_kind, Some(SourceKind::Span));
    assert_eq!(
        first.selectors[0].filter,
        Nullable::Value("env = prod".to_owned())
    );
    assert_eq!(first.selectors[0].extra.get("weird"), Some(&json!(1)));
    match &first.sampling {
        Nullable::Value(sampling) => {
            assert_eq!(sampling.kind.as_deref(), Some("attribute_hash"));
            assert_eq!(sampling.attribute.as_deref(), Some("trace_id"));
            assert_eq!(sampling.percentage, Some(50.0));
            assert_eq!(sampling.extra.get("weird"), Some(&json!(2)));
        }
        other => panic!("expected a sampling value, got {other:?}"),
    }
    assert_eq!(first.header_names, vec!["Authorization".to_owned()]);
    assert_eq!(first.extra.get("weird"), Some(&json!(3)));
    let second = &page.results[1];
    assert_eq!(
        second.selectors[0].source_kind,
        Some(SourceKind::Unknown("weird-kind".to_owned()))
    );
    assert_eq!(second.sampling, Nullable::Null);
    assert_eq!(
        second.protocol,
        Some(DestinationProtocol::Unknown("weird-proto".to_owned()))
    );
    assert_eq!(stub.requests()[0].method, "GET");
    assert_eq!(
        stub.requests()[0].path,
        "/v1/observability/destinations?page_size=10&page=2&q=acc"
    );

    let created = destinations
        .create(
            &CreateDestinationRequest {
                sampling: Nullable::Value(PipelineConfigSampling {
                    kind: Some("probabilistic".to_owned()),
                    percentage: Some(10.0),
                    ..PipelineConfigSampling::default()
                }),
                headers: Nullable::Value(Map::from_iter([(
                    "Authorization".to_owned(),
                    json!("Bearer t"),
                )])),
                extra: Map::from_iter([("custom".to_owned(), json!(true))]),
                ..CreateDestinationRequest::new(
                    "Dest",
                    "dest",
                    vec![PipelineConfigSelector {
                        source_kind: Some(SourceKind::Span),
                        filter: Nullable::Value("env = prod".to_owned()),
                        extra: Map::new(),
                    }],
                    DestinationProtocol::HttpJson,
                    "https://export.example.com",
                )
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(created.id.as_deref(), Some("d1"));
    assert_eq!(created.extra.get("weird"), Some(&json!(3)));
    let reqs = stub.requests();
    assert_eq!(reqs[1].method, "POST");
    assert_eq!(reqs[1].path, "/v1/observability/destinations");
    let body = reqs[1].body.clone().unwrap();
    assert_eq!(body["name"], json!("Dest"));
    assert_eq!(body["slug"], json!("dest"));
    assert_eq!(body["selectors"][0]["source_kind"], json!("span"));
    assert_eq!(body["selectors"][0]["filter"], json!("env = prod"));
    assert_eq!(body["protocol"], json!("http/json"));
    assert_eq!(body["endpoint"], json!("https://export.example.com"));
    assert_eq!(body["insecure"], json!(false));
    assert_eq!(body["enabled"], json!(true));
    assert_eq!(body["sampling"]["type"], json!("probabilistic"));
    assert_eq!(body["sampling"]["percentage"], json!(10.0));
    assert_eq!(body["headers"]["Authorization"], json!("Bearer t"));
    assert!(body.get("workspace_id").is_none());
    assert_eq!(body["custom"], json!(true));

    let got = destinations.get("d 1", &opts).await.unwrap();
    assert_eq!(got.id.as_deref(), Some("d1"));
    assert_eq!(stub.requests()[2].method, "GET");
    assert_eq!(
        stub.requests()[2].path,
        "/v1/observability/destinations/d%201"
    );

    let updated = destinations
        .update(
            "d1",
            &UpdateDestinationRequest {
                sampling: Nullable::Null,
                ..UpdateDestinationRequest::new(
                    "Dest v2",
                    "dest",
                    vec![],
                    DestinationProtocol::Grpc,
                    true,
                    "https://export2.example.com",
                    false,
                )
            },
            &opts,
        )
        .await
        .unwrap();
    assert_eq!(updated.name.as_deref(), Some("Dest"));
    let reqs = stub.requests();
    assert_eq!(reqs[3].method, "PUT");
    assert_eq!(reqs[3].path, "/v1/observability/destinations/d1");
    let body = reqs[3].body.clone().unwrap();
    assert_eq!(body["name"], json!("Dest v2"));
    assert_eq!(body["protocol"], json!("grpc"));
    assert_eq!(body["insecure"], json!(true));
    assert_eq!(body["enabled"], json!(false));
    assert_eq!(body["selectors"], json!([]));
    assert_eq!(body["sampling"], Value::Null);
    assert!(body.get("headers").is_none());

    destinations.delete("d1", &opts).await.unwrap();
    let reqs = stub.requests();
    assert_eq!(reqs[4].method, "DELETE");
    assert_eq!(reqs[4].path, "/v1/observability/destinations/d1");
}

#[tokio::test]
async fn invalid_ids_are_rejected_before_any_request() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let destinations = client.destinations();
    let opts = RequestOptions::default();
    for bad in ["", ".", ".."] {
        let err = destinations.get(bad, &opts).await.unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "destination_id"
                }
            ),
            "{err:?}"
        );
        let err = destinations
            .update(
                bad,
                &UpdateDestinationRequest::new(
                    "n",
                    "s",
                    vec![],
                    DestinationProtocol::Grpc,
                    false,
                    "e",
                    true,
                ),
                &opts,
            )
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "destination_id"
                }
            ),
            "{err:?}"
        );
        let err = destinations.delete(bad, &opts).await.unwrap_err();
        assert!(
            matches!(
                err,
                Error::InvalidConfig {
                    field: "destination_id"
                }
            ),
            "{err:?}"
        );
    }
    assert!(stub.requests().is_empty());
}

#[tokio::test]
async fn extra_key_colliding_with_typed_field_is_rejected() {
    let stub = StubServer::start(vec![]).await;
    let client = client(&stub.base_url());
    let destinations = client.destinations();
    let opts = RequestOptions::default();
    let err = destinations
        .create(
            &CreateDestinationRequest {
                extra: Map::from_iter([("name".to_owned(), json!("x"))]),
                ..CreateDestinationRequest::new(
                    "Dest",
                    "dest",
                    vec![],
                    DestinationProtocol::HttpJson,
                    "https://e",
                )
            },
            &opts,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    let err = destinations
        .update(
            "d1",
            &UpdateDestinationRequest {
                extra: Map::from_iter([("enabled".to_owned(), json!(true))]),
                ..UpdateDestinationRequest::new(
                    "n",
                    "s",
                    vec![],
                    DestinationProtocol::Grpc,
                    false,
                    "e",
                    true,
                )
            },
            &opts,
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, Error::InvalidConfig { field: "extra" }),
        "{err:?}"
    );
    assert!(stub.requests().is_empty());
}
