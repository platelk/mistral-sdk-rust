//! Lead-written acceptance test for unit `workflows` (plan mistral-sdk): the
//! boot config read through an injected lookup and the builder. Ported from
//! the 835c778 worker-boot contract with the `MISTRAL_WORKFLOWS_*` names.
//! Copied into crates/mistral-workflows/tests/config.rs by
//! checks/mistral-sdk/workflows.sh.
#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use std::collections::BTreeMap;

use mistral_workflows::worker_boot::{BootConfig, Versioning};

/// An env lookup over a fixed map, so tests never touch `std::env`.
fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
    let map: BTreeMap<String, String> = pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect();
    move |key| map.get(key).cloned()
}

#[test]
fn reads_everything_through_the_lookup() {
    let cfg = BootConfig::from_lookup(
        env(&[
            ("MISTRAL_API_KEY", "sk-test"),
            ("MISTRAL_WORKFLOWS_API_BASE", "https://eu.example.ai/"),
            ("MISTRAL_WORKFLOWS_DEPLOYMENT_NAME", "wf-review"),
            ("MISTRAL_WORKFLOWS_VERSIONED", "1"),
        ]),
        "host1",
        "wf",
    )
    .unwrap();
    assert_eq!(cfg.api_key, "sk-test");
    assert_eq!(cfg.api_base, "https://eu.example.ai");
    assert_eq!(cfg.deployment_name, "wf-review");
    assert_eq!(cfg.worker_name, "host1");
    assert_eq!(cfg.versioning, Versioning::Versioned);
    assert!(!cfg.ipv4_first);
}

#[test]
fn defaults() {
    let cfg = BootConfig::from_lookup(env(&[("MISTRAL_API_KEY", "k")]), "host1", "wf-x").unwrap();
    assert_eq!(cfg.api_base, "https://api.mistral.ai");
    assert_eq!(cfg.versioning, Versioning::Unversioned);
    assert!(!cfg.ipv4_first, "ipv4_first defaults to false");
    let suffix = cfg
        .deployment_name
        .strip_prefix("wf-x-")
        .expect("default deployment name starts with the prefix and a dash");
    assert_eq!(suffix.len(), 32, "uuid v4 simple form is 32 hex chars");
    assert!(
        suffix
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
}

#[test]
fn two_default_deployment_names_differ() {
    let a = BootConfig::from_lookup(env(&[("MISTRAL_API_KEY", "k")]), "h", "p").unwrap();
    let b = BootConfig::from_lookup(env(&[("MISTRAL_API_KEY", "k")]), "h", "p").unwrap();
    assert_ne!(a.deployment_name, b.deployment_name);
}

#[test]
fn rejects_bad_values_and_collects_every_reason() {
    let err = BootConfig::from_lookup(
        env(&[
            ("MISTRAL_WORKFLOWS_DEPLOYMENT_NAME", "bad name!"),
            ("MISTRAL_WORKFLOWS_API_BASE", "http://example.com"),
        ]),
        "h",
        "p",
    )
    .unwrap_err();
    assert_eq!(err.len(), 3, "one reason per broken rule: {err:?}");
    assert!(err.iter().any(|r| r.contains("MISTRAL_API_KEY")), "{err:?}");
    assert!(
        err.iter()
            .any(|r| r.contains("MISTRAL_WORKFLOWS_DEPLOYMENT_NAME")),
        "{err:?}"
    );
    assert!(
        err.iter().any(|r| r.contains("MISTRAL_WORKFLOWS_API_BASE")),
        "{err:?}"
    );

    let empty_key = BootConfig::from_lookup(env(&[("MISTRAL_API_KEY", "")]), "h", "p").unwrap_err();
    assert_eq!(empty_key.len(), 1);
    assert!(empty_key[0].contains("MISTRAL_API_KEY"));
}

#[test]
fn deployment_name_charset_and_length() {
    let long = "x".repeat(129);
    for bad in ["", "a b", "a/b", long.as_str()] {
        assert!(
            BootConfig::from_lookup(
                env(&[
                    ("MISTRAL_API_KEY", "k"),
                    ("MISTRAL_WORKFLOWS_DEPLOYMENT_NAME", bad)
                ]),
                "h",
                "p"
            )
            .is_err(),
            "{bad:?}"
        );
    }
    let max = "y".repeat(128);
    for good in ["a.B_c-9", max.as_str()] {
        let cfg = BootConfig::from_lookup(
            env(&[
                ("MISTRAL_API_KEY", "k"),
                ("MISTRAL_WORKFLOWS_DEPLOYMENT_NAME", good),
            ]),
            "h",
            "p",
        )
        .unwrap();
        assert_eq!(cfg.deployment_name, good);
    }
}

#[test]
fn api_base_rules() {
    for (given, want) in [
        ("https://api.mistral.ai/", "https://api.mistral.ai"),
        ("http://127.0.0.1:8100", "http://127.0.0.1:8100"),
        ("http://127.0.0.1:8100/", "http://127.0.0.1:8100"),
    ] {
        let cfg = BootConfig::from_lookup(
            env(&[
                ("MISTRAL_API_KEY", "k"),
                ("MISTRAL_WORKFLOWS_API_BASE", given),
            ]),
            "h",
            "p",
        )
        .unwrap();
        assert_eq!(cfg.api_base, want, "{given}");
    }
    for bad in [
        "http://example.com",
        "ftp://x",
        "http://user@127.0.0.1",
        "http://127.0.0.1:8100:p",
        "not a url",
    ] {
        assert!(
            BootConfig::from_lookup(
                env(&[
                    ("MISTRAL_API_KEY", "k"),
                    ("MISTRAL_WORKFLOWS_API_BASE", bad)
                ]),
                "h",
                "p"
            )
            .is_err(),
            "{bad}"
        );
    }
}

#[test]
fn versioning_is_opt_in_with_exactly_one() {
    for (value, want) in [
        (None, Versioning::Unversioned),
        (Some("0"), Versioning::Unversioned),
        (Some("yes"), Versioning::Unversioned),
        (Some("true"), Versioning::Unversioned),
        (Some("1"), Versioning::Versioned),
    ] {
        let mut pairs = vec![("MISTRAL_API_KEY", "k")];
        if let Some(v) = value {
            pairs.push(("MISTRAL_WORKFLOWS_VERSIONED", v));
        }
        let cfg = BootConfig::from_lookup(env(&pairs), "h", "p").unwrap();
        assert_eq!(cfg.versioning, want, "{value:?}");
        assert_eq!(Versioning::from_env_value(value), want, "{value:?}");
    }
}

#[test]
fn empty_hostname_falls_back_to_the_prefix() {
    let cfg = BootConfig::from_lookup(env(&[("MISTRAL_API_KEY", "k")]), "", "wf-x").unwrap();
    assert_eq!(cfg.worker_name, "wf-x");
}

#[test]
fn debug_redacts_the_key() {
    let cfg = BootConfig::from_lookup(
        env(&[("MISTRAL_API_KEY", "sk-very-secret-value")]),
        "h",
        "p",
    )
    .unwrap();
    let shown = format!("{cfg:?}");
    assert!(!shown.contains("sk-very-secret-value"), "{shown}");
    assert!(shown.contains("deployment_name"), "{shown}");
    let builder = BootConfig::builder("sk-very-secret-value", "d", "w");
    let shown = format!("{builder:?}");
    assert!(!shown.contains("sk-very-secret-value"), "{shown}");
}

#[test]
fn builder_defaults_and_setters() {
    let cfg = BootConfig::builder("k", "dep", "w").build().unwrap();
    assert_eq!(cfg.api_key, "k");
    assert_eq!(cfg.api_base, "https://api.mistral.ai");
    assert_eq!(cfg.deployment_name, "dep");
    assert_eq!(cfg.worker_name, "w");
    assert_eq!(cfg.versioning, Versioning::Unversioned);
    assert!(!cfg.ipv4_first);

    let cfg = BootConfig::builder("k", "dep", "w")
        .api_base("http://127.0.0.1:9000/")
        .versioning(Versioning::Versioned)
        .ipv4_first(true)
        .build()
        .unwrap();
    assert_eq!(cfg.api_base, "http://127.0.0.1:9000");
    assert_eq!(cfg.versioning, Versioning::Versioned);
    assert!(cfg.ipv4_first);
}

#[test]
fn builder_validates_like_the_lookup() {
    let err = BootConfig::builder("", "bad name", "w")
        .api_base("http://example.com")
        .build()
        .unwrap_err();
    assert_eq!(err.len(), 3, "{err:?}");
    assert!(err.iter().any(|r| r.contains("api_key")), "{err:?}");
    assert!(err.iter().any(|r| r.contains("deployment_name")), "{err:?}");
    assert!(err.iter().any(|r| r.contains("api_base")), "{err:?}");
}
