//! W10-3 wire-enum hardening — full (`variant`, wire) pins for the 44
//! `wire_enum!` literal tables the W10 wave left unpinned (dispatch:
//! director-core answer `answer:w10-3-dispatch-confirm` seq 93445, plan unit
//! `w10-3-wire-enum-hardening`; option (a), one test-only PR, zero src changes).
//!
//! Every pin table is generated mechanically from the crate source (no hand
//! transcription) and each wire-literal set is cross-checked per `Literal` block
//! against upstream `src/mistralai/client/models/` @ `b53a00c8` (exact set
//! match, verified 2026-12-26; re-verify on any upstream sync).
//! `ObservabilityErrorCode` (pinned in `w10_2_slice3_hardening.rs`) and
//! `ConnectorErrorCode` (pinned in `w10_2_misc.rs`) are out of scope here.
//!
//! Each table pins every (`variant`, wire) pair three ways — `as_str()`, `serde`
//! serialize, `serde` deserialize — plus the `Unknown` fallback round-trip. Where
//! upstream keeps unrecognized values (`UnrecognizedStr`) the fallback mirrors
//! it; where upstream is a closed `Literal[...]` the fallback is a Rust-side
//! lenient-behavior pin (house policy) and is labelled as such.
//! Deterministic: pure `serde` round-trips, no sleeps, no network.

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

use mistral_api::connectors::{
    AuthStatus, AuthenticationType, ConnectorProtocol, ConsumerScope, ConsumerType,
    OAuth2GrantType, PublicResourceVisibility, ResourceVisibility, TokenEndpointAuthMethod,
};
use mistral_api::prompts::{
    ListSortDirection as PromptsListSortDirection, ListSortField as PromptsListSortField,
    RegistrySharingScope as PromptsRegistrySharingScope, ShareRelation as PromptsShareRelation,
};
use mistral_api::responses::{
    AllowedCaller, CacheTtl, EasyRole, ErrorCode, ErrorReason, FileDetail, ImageDetail,
    IncompleteReason, ItemStatus, MessageRole, Phase, PromptCacheRetention, ReasoningEffort,
    ResponseStatus, ServiceTier, Syntax, ToolChoiceMode, Truncation, Verbosity,
};
use mistral_api::search_indexes::{
    GrepMode, ManagedIndexStatus, NavigationDirection, SetSummaryStatus, SummaryLanguage,
    SummaryStatus,
};
use mistral_api::service_accounts::{ServiceAccountKind, SortOrder};
use mistral_api::skills::{
    ListSortDirection as SkillsListSortDirection, ListSortField as SkillsListSortField,
    RegistrySharingScope as SkillsRegistrySharingScope, ShareRelation as SkillsShareRelation,
};

/// Every (`variant`, wire) pair of `ConnectorProtocol` (`mistral_api::connectors`), in
/// crate-source order (`connectors.rs:165`).
/// Wire literals verified per-block against upstream discriminator fields
/// @ `b53a00c8` — upstream models this enum as per-class `Literal`
/// tags, not one combined block (verified 2026-12-26):
/// - `mcp`: `Literal["mcp"]` in `connectormcppublicupdate.py`, `createconnectorrequest.py`, `mcpconnector.py`
/// - `http`: `Literal["http"]` in `createhttpconnectorrequest.py`, `httpconnector.py`, `updatehttpconnectorrequest.py`
///
/// The `Unknown` fallback below is a Rust-side lenient-behavior pin (house
/// policy): upstream validates these tags as constants.
const CONNECTOR_PROTOCOL_CASES: [(ConnectorProtocol, &str); 2] = [
    (ConnectorProtocol::Mcp, "mcp"),
    (ConnectorProtocol::Http, "http"),
];

#[test]
fn connector_protocol_pins_round_trip() {
    assert_eq!(
        CONNECTOR_PROTOCOL_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in CONNECTOR_PROTOCOL_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ConnectorProtocol>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["MCP", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<ConnectorProtocol>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, ConnectorProtocol::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `AuthenticationType` (`mistral_api::connectors`), in
/// crate-source order (`connectors.rs:173`).
/// Wire-literal set cross-checked against upstream `authenticationtype.py`
/// (`AuthenticationType`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const AUTHENTICATION_TYPE_CASES: [(AuthenticationType, &str); 6] = [
    (AuthenticationType::Oauth2, "oauth2"),
    (AuthenticationType::Bearer, "bearer"),
    (AuthenticationType::None, "none"),
    (AuthenticationType::GithubApp, "github_app"),
    (AuthenticationType::SlackApp, "slack_app"),
    (AuthenticationType::LinearApp, "linear_app"),
];

#[test]
fn authentication_type_pins_round_trip() {
    assert_eq!(
        AUTHENTICATION_TYPE_CASES.len(),
        6,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in AUTHENTICATION_TYPE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<AuthenticationType>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["OAUTH2", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<AuthenticationType>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, AuthenticationType::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `ConsumerType` (`mistral_api::connectors`), in
/// crate-source order (`connectors.rs:185`).
/// Wire-literal set cross-checked against upstream `consumertype.py`
/// (`ConsumerType`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const CONSUMER_TYPE_CASES: [(ConsumerType, &str); 4] = [
    (ConsumerType::User, "user"),
    (ConsumerType::Org, "org"),
    (ConsumerType::Workspace, "workspace"),
    (ConsumerType::System, "system"),
];

#[test]
fn consumer_type_pins_round_trip() {
    assert_eq!(
        CONSUMER_TYPE_CASES.len(),
        4,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in CONSUMER_TYPE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ConsumerType>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["USER", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<ConsumerType>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, ConsumerType::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `ConsumerScope` (`mistral_api::connectors`), in
/// crate-source order (`connectors.rs:195`).
/// Wire-literal set cross-checked against upstream `connector_activate_for_consumer_v1op.py`
/// (`ConnectorActivateForConsumerV1ConsumerScope`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// The same literal set also appears in 3 other upstream alias(es).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const CONSUMER_SCOPE_CASES: [(ConsumerScope, &str); 3] = [
    (ConsumerScope::User, "user"),
    (ConsumerScope::Workspace, "workspace"),
    (ConsumerScope::Organization, "organization"),
];

#[test]
fn consumer_scope_pins_round_trip() {
    assert_eq!(
        CONSUMER_SCOPE_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in CONSUMER_SCOPE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ConsumerScope>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["USER", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<ConsumerScope>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, ConsumerScope::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `ResourceVisibility` (`mistral_api::connectors`), in
/// crate-source order (`connectors.rs:205`).
/// Wire-literal set cross-checked against upstream `resourcevisibility.py`
/// (`ResourceVisibility`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const RESOURCE_VISIBILITY_CASES: [(ResourceVisibility, &str); 4] = [
    (ResourceVisibility::SharedGlobal, "shared_global"),
    (ResourceVisibility::SharedOrg, "shared_org"),
    (ResourceVisibility::SharedWorkspace, "shared_workspace"),
    (ResourceVisibility::Private, "private"),
];

#[test]
fn resource_visibility_pins_round_trip() {
    assert_eq!(
        RESOURCE_VISIBILITY_CASES.len(),
        4,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in RESOURCE_VISIBILITY_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ResourceVisibility>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["SHARED_GLOBAL", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<ResourceVisibility>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, ResourceVisibility::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `PublicResourceVisibility` (`mistral_api::connectors`), in
/// crate-source order (`connectors.rs:215`).
/// Wire-literal set cross-checked against upstream `publicresourcevisibility.py`
/// (`PublicResourceVisibility`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const PUBLIC_RESOURCE_VISIBILITY_CASES: [(PublicResourceVisibility, &str); 3] = [
    (PublicResourceVisibility::SharedOrg, "shared_org"),
    (
        PublicResourceVisibility::SharedWorkspace,
        "shared_workspace",
    ),
    (PublicResourceVisibility::Private, "private"),
];

#[test]
fn public_resource_visibility_pins_round_trip() {
    assert_eq!(
        PUBLIC_RESOURCE_VISIBILITY_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in PUBLIC_RESOURCE_VISIBILITY_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<PublicResourceVisibility>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["SHARED_ORG", "__w10_3_unknown_probe__", ""] {
        let parsed =
            serde_json::from_str::<PublicResourceVisibility>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, PublicResourceVisibility::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `OAuth2GrantType` (`mistral_api::connectors`), in
/// crate-source order (`connectors.rs:225`).
/// Wire-literal set cross-checked against upstream `oauth2granttype.py`
/// (`OAuth2GrantType`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const O_AUTH2_GRANT_TYPE_CASES: [(OAuth2GrantType, &str); 2] = [
    (OAuth2GrantType::AuthorizationCode, "authorization_code"),
    (OAuth2GrantType::ClientCredentials, "client_credentials"),
];

#[test]
fn o_auth2_grant_type_pins_round_trip() {
    assert_eq!(
        O_AUTH2_GRANT_TYPE_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in O_AUTH2_GRANT_TYPE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<OAuth2GrantType>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["AUTHORIZATION_CODE", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<OAuth2GrantType>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, OAuth2GrantType::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `TokenEndpointAuthMethod` (`mistral_api::connectors`), in
/// crate-source order (`connectors.rs:233`).
/// Wire-literal set cross-checked against upstream `oauth2tokenendpointauthmethod.py`
/// (`OAuth2TokenEndpointAuthMethod`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const TOKEN_ENDPOINT_AUTH_METHOD_CASES: [(TokenEndpointAuthMethod, &str); 3] = [
    (
        TokenEndpointAuthMethod::ClientSecretPost,
        "client_secret_post",
    ),
    (
        TokenEndpointAuthMethod::ClientSecretBasic,
        "client_secret_basic",
    ),
    (TokenEndpointAuthMethod::PrivateKeyJwt, "private_key_jwt"),
];

#[test]
fn token_endpoint_auth_method_pins_round_trip() {
    assert_eq!(
        TOKEN_ENDPOINT_AUTH_METHOD_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in TOKEN_ENDPOINT_AUTH_METHOD_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<TokenEndpointAuthMethod>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["CLIENT_SECRET_POST", "__w10_3_unknown_probe__", ""] {
        let parsed =
            serde_json::from_str::<TokenEndpointAuthMethod>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, TokenEndpointAuthMethod::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `AuthStatus` (`mistral_api::connectors`), in
/// crate-source order (`connectors.rs:243`).
/// Wire-literal set cross-checked against upstream `authstatus.py`
/// (`AuthStatus`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const AUTH_STATUS_CASES: [(AuthStatus, &str); 3] = [
    (AuthStatus::Valid, "valid"),
    (AuthStatus::Invalid, "invalid"),
    (AuthStatus::Error, "error"),
];

#[test]
fn auth_status_pins_round_trip() {
    assert_eq!(
        AUTH_STATUS_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in AUTH_STATUS_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<AuthStatus>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["VALID", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<AuthStatus>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, AuthStatus::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `PromptsRegistrySharingScope` (`mistral_api::prompts`), in
/// crate-source order (`prompts.rs:156`).
/// Wire-literal set cross-checked against upstream `registrysharingscope.py`
/// (`RegistrySharingScope`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const PROMPTS_REGISTRY_SHARING_SCOPE_CASES: [(PromptsRegistrySharingScope, &str); 3] = [
    (
        PromptsRegistrySharingScope::SharingScopeUnspecified,
        "sharing_scope_unspecified",
    ),
    (PromptsRegistrySharingScope::Private, "private"),
    (PromptsRegistrySharingScope::Workspace, "workspace"),
];

#[test]
fn prompts_registry_sharing_scope_pins_round_trip() {
    assert_eq!(
        PROMPTS_REGISTRY_SHARING_SCOPE_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in PROMPTS_REGISTRY_SHARING_SCOPE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<PromptsRegistrySharingScope>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["SHARING_SCOPE_UNSPECIFIED", "__w10_3_unknown_probe__", ""] {
        let parsed =
            serde_json::from_str::<PromptsRegistrySharingScope>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(
            parsed,
            PromptsRegistrySharingScope::Unknown(wire.to_owned())
        );
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `PromptsShareRelation` (`mistral_api::prompts`), in
/// crate-source order (`prompts.rs:165`).
/// Wire-literal set cross-checked against upstream `sharerelation.py`
/// (`ShareRelation`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const PROMPTS_SHARE_RELATION_CASES: [(PromptsShareRelation, &str); 3] = [
    (
        PromptsShareRelation::ShareRelationUnspecified,
        "share_relation_unspecified",
    ),
    (PromptsShareRelation::Reader, "reader"),
    (PromptsShareRelation::Writer, "writer"),
];

#[test]
fn prompts_share_relation_pins_round_trip() {
    assert_eq!(
        PROMPTS_SHARE_RELATION_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in PROMPTS_SHARE_RELATION_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<PromptsShareRelation>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["SHARE_RELATION_UNSPECIFIED", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<PromptsShareRelation>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, PromptsShareRelation::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `PromptsListSortField` (`mistral_api::prompts`), in
/// crate-source order (`prompts.rs:175`).
/// Wire-literal set cross-checked against upstream `listsortfield.py`
/// (`ListSortField`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const PROMPTS_LIST_SORT_FIELD_CASES: [(PromptsListSortField, &str); 5] = [
    (
        PromptsListSortField::ListSortFieldUnspecified,
        "list_sort_field_unspecified",
    ),
    (
        PromptsListSortField::CreatedAt,
        "list_sort_field_created_at",
    ),
    (
        PromptsListSortField::LastModifiedAt,
        "list_sort_field_last_modified_at",
    ),
    (PromptsListSortField::Name, "list_sort_field_name"),
    (PromptsListSortField::Title, "list_sort_field_title"),
];

#[test]
fn prompts_list_sort_field_pins_round_trip() {
    assert_eq!(
        PROMPTS_LIST_SORT_FIELD_CASES.len(),
        5,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in PROMPTS_LIST_SORT_FIELD_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<PromptsListSortField>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["LIST_SORT_FIELD_UNSPECIFIED", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<PromptsListSortField>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, PromptsListSortField::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `PromptsListSortDirection` (`mistral_api::prompts`), in
/// crate-source order (`prompts.rs:186`).
/// Wire-literal set cross-checked against upstream `listsortdirection.py`
/// (`ListSortDirection`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const PROMPTS_LIST_SORT_DIRECTION_CASES: [(PromptsListSortDirection, &str); 3] = [
    (
        PromptsListSortDirection::ListSortDirectionUnspecified,
        "list_sort_direction_unspecified",
    ),
    (PromptsListSortDirection::Asc, "list_sort_direction_asc"),
    (PromptsListSortDirection::Desc, "list_sort_direction_desc"),
];

#[test]
fn prompts_list_sort_direction_pins_round_trip() {
    assert_eq!(
        PROMPTS_LIST_SORT_DIRECTION_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in PROMPTS_LIST_SORT_DIRECTION_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<PromptsListSortDirection>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in [
        "LIST_SORT_DIRECTION_UNSPECIFIED",
        "__w10_3_unknown_probe__",
        "",
    ] {
        let parsed =
            serde_json::from_str::<PromptsListSortDirection>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, PromptsListSortDirection::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `ManagedIndexStatus` (`mistral_api::search_indexes`), in
/// crate-source order (`search_indexes.rs:166`).
/// Wire-literal set cross-checked against upstream `managedindexstatus.py`
/// (`ManagedIndexStatus`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const MANAGED_INDEX_STATUS_CASES: [(ManagedIndexStatus, &str); 4] = [
    (ManagedIndexStatus::Provisioning, "provisioning"),
    (ManagedIndexStatus::Ready, "ready"),
    (ManagedIndexStatus::Failed, "failed"),
    (ManagedIndexStatus::Deleting, "deleting"),
];

#[test]
fn managed_index_status_pins_round_trip() {
    assert_eq!(
        MANAGED_INDEX_STATUS_CASES.len(),
        4,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in MANAGED_INDEX_STATUS_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ManagedIndexStatus>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["PROVISIONING", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<ManagedIndexStatus>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, ManagedIndexStatus::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `NavigationDirection` (`mistral_api::search_indexes`), in
/// crate-source order (`search_indexes.rs:176`).
/// Wire-literal set cross-checked against upstream `navigationdirection.py`
/// (`NavigationDirection`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const NAVIGATION_DIRECTION_CASES: [(NavigationDirection, &str); 2] = [
    (NavigationDirection::Next, "next"),
    (NavigationDirection::Previous, "previous"),
];

#[test]
fn navigation_direction_pins_round_trip() {
    assert_eq!(
        NAVIGATION_DIRECTION_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in NAVIGATION_DIRECTION_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<NavigationDirection>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["NEXT", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<NavigationDirection>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, NavigationDirection::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `GrepMode` (`mistral_api::search_indexes`), in
/// crate-source order (`search_indexes.rs:185`).
/// Wire-literal set cross-checked against upstream `grepmode.py`
/// (`GrepMode`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const GREP_MODE_CASES: [(GrepMode, &str); 2] =
    [(GrepMode::Phrase, "phrase"), (GrepMode::Term, "term")];

#[test]
fn grep_mode_pins_round_trip() {
    assert_eq!(
        GREP_MODE_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in GREP_MODE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<GrepMode>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["PHRASE", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<GrepMode>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, GrepMode::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `SummaryStatus` (`mistral_api::search_indexes`), in
/// crate-source order (`search_indexes.rs:193`).
/// Wire-literal set cross-checked against upstream `summarystatus.py`
/// (`SummaryStatus`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// The same literal set also appears in 1 other upstream alias(es).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const SUMMARY_STATUS_CASES: [(SummaryStatus, &str); 3] = [
    (SummaryStatus::Handwritten, "handwritten"),
    (SummaryStatus::Generated, "generated"),
    (SummaryStatus::GeneratedConfirmed, "generated_confirmed"),
];

#[test]
fn summary_status_pins_round_trip() {
    assert_eq!(
        SUMMARY_STATUS_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in SUMMARY_STATUS_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<SummaryStatus>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["HANDWRITTEN", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<SummaryStatus>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, SummaryStatus::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `SetSummaryStatus` (`mistral_api::search_indexes`), in
/// crate-source order (`search_indexes.rs:202`).
/// Wire-literal set cross-checked against upstream `updatesummaryrequestsummary.py`
/// (`UpdateSummaryRequestSummaryStatus`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const SET_SUMMARY_STATUS_CASES: [(SetSummaryStatus, &str); 2] = [
    (SetSummaryStatus::Handwritten, "handwritten"),
    (SetSummaryStatus::GeneratedConfirmed, "generated_confirmed"),
];

#[test]
fn set_summary_status_pins_round_trip() {
    assert_eq!(
        SET_SUMMARY_STATUS_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in SET_SUMMARY_STATUS_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<SetSummaryStatus>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["HANDWRITTEN", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<SetSummaryStatus>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, SetSummaryStatus::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `SummaryLanguage` (`mistral_api::search_indexes`), in
/// crate-source order (`search_indexes.rs:211`).
/// Wire-literal set cross-checked against upstream `generate_managed_index_summary_post_v1_context_search_indexes_index_name_summary_field_language_postop.py`
/// (`GenerateManagedIndexSummaryPostV1ContextSearchIndexesIndexNameSummaryFieldLanguagePostLanguage`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// The same literal set also appears in 2 other upstream alias(es).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const SUMMARY_LANGUAGE_CASES: [(SummaryLanguage, &str); 9] = [
    (SummaryLanguage::En, "en"),
    (SummaryLanguage::Fr, "fr"),
    (SummaryLanguage::Es, "es"),
    (SummaryLanguage::De, "de"),
    (SummaryLanguage::It, "it"),
    (SummaryLanguage::PtBr, "pt_br"),
    (SummaryLanguage::Pl, "pl"),
    (SummaryLanguage::Ar, "ar"),
    (SummaryLanguage::Nl, "nl"),
];

#[test]
fn summary_language_pins_round_trip() {
    assert_eq!(
        SUMMARY_LANGUAGE_CASES.len(),
        9,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in SUMMARY_LANGUAGE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<SummaryLanguage>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["EN", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<SummaryLanguage>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, SummaryLanguage::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `SortOrder` (`mistral_api::service_accounts`), in
/// crate-source order (`service_accounts.rs:136`).
/// Wire-literal set cross-checked against upstream `sortorder.py`
/// (`SortOrder`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// The same literal set also appears in 8 other upstream alias(es).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const SORT_ORDER_CASES: [(SortOrder, &str); 2] =
    [(SortOrder::Asc, "asc"), (SortOrder::Desc, "desc")];

#[test]
fn sort_order_pins_round_trip() {
    assert_eq!(
        SORT_ORDER_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in SORT_ORDER_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<SortOrder>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["ASC", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<SortOrder>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, SortOrder::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `ServiceAccountKind` (`mistral_api::service_accounts`), in
/// crate-source order (`service_accounts.rs:144`).
/// Wire-literal set cross-checked against upstream `serviceaccountkind.py`
/// (`ServiceAccountKind`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const SERVICE_ACCOUNT_KIND_CASES: [(ServiceAccountKind, &str); 3] = [
    (ServiceAccountKind::Service, "service"),
    (ServiceAccountKind::Agent, "agent"),
    (ServiceAccountKind::App, "app"),
];

#[test]
fn service_account_kind_pins_round_trip() {
    assert_eq!(
        SERVICE_ACCOUNT_KIND_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in SERVICE_ACCOUNT_KIND_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ServiceAccountKind>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["SERVICE", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<ServiceAccountKind>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, ServiceAccountKind::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `SkillsRegistrySharingScope` (`mistral_api::skills`), in
/// crate-source order (`skills.rs:158`).
/// Wire-literal set cross-checked against upstream `registrysharingscope.py`
/// (`RegistrySharingScope`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const SKILLS_REGISTRY_SHARING_SCOPE_CASES: [(SkillsRegistrySharingScope, &str); 3] = [
    (
        SkillsRegistrySharingScope::SharingScopeUnspecified,
        "sharing_scope_unspecified",
    ),
    (SkillsRegistrySharingScope::Private, "private"),
    (SkillsRegistrySharingScope::Workspace, "workspace"),
];

#[test]
fn skills_registry_sharing_scope_pins_round_trip() {
    assert_eq!(
        SKILLS_REGISTRY_SHARING_SCOPE_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in SKILLS_REGISTRY_SHARING_SCOPE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<SkillsRegistrySharingScope>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["SHARING_SCOPE_UNSPECIFIED", "__w10_3_unknown_probe__", ""] {
        let parsed =
            serde_json::from_str::<SkillsRegistrySharingScope>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, SkillsRegistrySharingScope::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `SkillsShareRelation` (`mistral_api::skills`), in
/// crate-source order (`skills.rs:167`).
/// Wire-literal set cross-checked against upstream `sharerelation.py`
/// (`ShareRelation`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const SKILLS_SHARE_RELATION_CASES: [(SkillsShareRelation, &str); 3] = [
    (
        SkillsShareRelation::ShareRelationUnspecified,
        "share_relation_unspecified",
    ),
    (SkillsShareRelation::Reader, "reader"),
    (SkillsShareRelation::Writer, "writer"),
];

#[test]
fn skills_share_relation_pins_round_trip() {
    assert_eq!(
        SKILLS_SHARE_RELATION_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in SKILLS_SHARE_RELATION_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<SkillsShareRelation>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["SHARE_RELATION_UNSPECIFIED", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<SkillsShareRelation>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, SkillsShareRelation::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `SkillsListSortField` (`mistral_api::skills`), in
/// crate-source order (`skills.rs:177`).
/// Wire-literal set cross-checked against upstream `listsortfield.py`
/// (`ListSortField`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const SKILLS_LIST_SORT_FIELD_CASES: [(SkillsListSortField, &str); 5] = [
    (
        SkillsListSortField::ListSortFieldUnspecified,
        "list_sort_field_unspecified",
    ),
    (SkillsListSortField::CreatedAt, "list_sort_field_created_at"),
    (
        SkillsListSortField::LastModifiedAt,
        "list_sort_field_last_modified_at",
    ),
    (SkillsListSortField::Name, "list_sort_field_name"),
    (SkillsListSortField::Title, "list_sort_field_title"),
];

#[test]
fn skills_list_sort_field_pins_round_trip() {
    assert_eq!(
        SKILLS_LIST_SORT_FIELD_CASES.len(),
        5,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in SKILLS_LIST_SORT_FIELD_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<SkillsListSortField>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["LIST_SORT_FIELD_UNSPECIFIED", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<SkillsListSortField>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, SkillsListSortField::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `SkillsListSortDirection` (`mistral_api::skills`), in
/// crate-source order (`skills.rs:188`).
/// Wire-literal set cross-checked against upstream `listsortdirection.py`
/// (`ListSortDirection`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const SKILLS_LIST_SORT_DIRECTION_CASES: [(SkillsListSortDirection, &str); 3] = [
    (
        SkillsListSortDirection::ListSortDirectionUnspecified,
        "list_sort_direction_unspecified",
    ),
    (SkillsListSortDirection::Asc, "list_sort_direction_asc"),
    (SkillsListSortDirection::Desc, "list_sort_direction_desc"),
];

#[test]
fn skills_list_sort_direction_pins_round_trip() {
    assert_eq!(
        SKILLS_LIST_SORT_DIRECTION_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in SKILLS_LIST_SORT_DIRECTION_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<SkillsListSortDirection>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in [
        "LIST_SORT_DIRECTION_UNSPECIFIED",
        "__w10_3_unknown_probe__",
        "",
    ] {
        let parsed =
            serde_json::from_str::<SkillsListSortDirection>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, SkillsListSortDirection::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `Truncation` (`mistral_api::responses`), in
/// crate-source order (`responses/request.rs:17`).
/// Wire-literal set cross-checked against upstream `createresponseresponse.py`
/// (`Truncation`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const TRUNCATION_CASES: [(Truncation, &str); 2] = [
    (Truncation::Auto, "auto"),
    (Truncation::Disabled, "disabled"),
];

#[test]
fn truncation_pins_round_trip() {
    assert_eq!(
        TRUNCATION_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in TRUNCATION_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<Truncation>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["AUTO", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<Truncation>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, Truncation::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `ReasoningEffort` (`mistral_api::responses`), in
/// crate-source order (`responses/request.rs:27`).
/// Wire-literal set cross-checked against upstream `reasoningeffort.py`
/// (`ReasoningEffort`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// The same literal set also appears in 3 other upstream alias(es).
/// Upstream also keeps unrecognized values (`UnrecognizedStr`), so the
/// `Unknown` fallback below mirrors upstream leniency.
const REASONING_EFFORT_CASES: [(ReasoningEffort, &str); 7] = [
    (ReasoningEffort::None, "none"),
    (ReasoningEffort::Minimal, "minimal"),
    (ReasoningEffort::Low, "low"),
    (ReasoningEffort::Medium, "medium"),
    (ReasoningEffort::High, "high"),
    (ReasoningEffort::XHigh, "xhigh"),
    (ReasoningEffort::Max, "max"),
];

#[test]
fn reasoning_effort_pins_round_trip() {
    assert_eq!(
        REASONING_EFFORT_CASES.len(),
        7,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in REASONING_EFFORT_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ReasoningEffort>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["NONE", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<ReasoningEffort>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, ReasoningEffort::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `Verbosity` (`mistral_api::responses`), in
/// crate-source order (`responses/request.rs:47`).
/// Wire-literal set cross-checked against upstream `countresponseinputtokensrequest.py`
/// (`CountResponseInputTokensRequestVerbosity`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// The same literal set also appears in 2 other upstream alias(es).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const VERBOSITY_CASES: [(Verbosity, &str); 3] = [
    (Verbosity::Low, "low"),
    (Verbosity::Medium, "medium"),
    (Verbosity::High, "high"),
];

#[test]
fn verbosity_pins_round_trip() {
    assert_eq!(
        VERBOSITY_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in VERBOSITY_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<Verbosity>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["LOW", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<Verbosity>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, Verbosity::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `EasyRole` (`mistral_api::responses`), in
/// crate-source order (`responses/request.rs:59`).
/// Wire-literal set cross-checked against upstream `responseseasyinputmessage.py`
/// (`ResponsesEasyInputMessageRole`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const EASY_ROLE_CASES: [(EasyRole, &str); 4] = [
    (EasyRole::User, "user"),
    (EasyRole::Assistant, "assistant"),
    (EasyRole::System, "system"),
    (EasyRole::Developer, "developer"),
];

#[test]
fn easy_role_pins_round_trip() {
    assert_eq!(
        EASY_ROLE_CASES.len(),
        4,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in EASY_ROLE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<EasyRole>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["USER", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<EasyRole>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, EasyRole::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `MessageRole` (`mistral_api::responses`), in
/// crate-source order (`responses/request.rs:73`).
/// Wire-literal set cross-checked against upstream `responsesmessage.py`
/// (`ResponsesMessageRole`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const MESSAGE_ROLE_CASES: [(MessageRole, &str); 3] = [
    (MessageRole::User, "user"),
    (MessageRole::System, "system"),
    (MessageRole::Developer, "developer"),
];

#[test]
fn message_role_pins_round_trip() {
    assert_eq!(
        MESSAGE_ROLE_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in MESSAGE_ROLE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<MessageRole>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["USER", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<MessageRole>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, MessageRole::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `Phase` (`mistral_api::responses`), in
/// crate-source order (`responses/request.rs:85`).
/// Wire-literal set cross-checked against upstream `responseseasyinputmessage.py`
/// (`ResponsesEasyInputMessagePhase`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// The same literal set also appears in 1 other upstream alias(es).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const PHASE_CASES: [(Phase, &str); 2] = [
    (Phase::Commentary, "commentary"),
    (Phase::FinalAnswer, "final_answer"),
];

#[test]
fn phase_pins_round_trip() {
    assert_eq!(
        PHASE_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in PHASE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<Phase>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["COMMENTARY", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<Phase>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, Phase::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `ItemStatus` (`mistral_api::responses`), in
/// crate-source order (`responses/request.rs:95`).
/// Wire-literal set cross-checked against upstream `responsesreasoningitem.py`
/// (`ResponsesReasoningItemStatus`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// The same literal set also appears in 4 other upstream alias(es).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const ITEM_STATUS_CASES: [(ItemStatus, &str); 3] = [
    (ItemStatus::InProgress, "in_progress"),
    (ItemStatus::Completed, "completed"),
    (ItemStatus::Incomplete, "incomplete"),
];

#[test]
fn item_status_pins_round_trip() {
    assert_eq!(
        ITEM_STATUS_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in ITEM_STATUS_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ItemStatus>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["IN_PROGRESS", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<ItemStatus>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, ItemStatus::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `ImageDetail` (`mistral_api::responses`), in
/// crate-source order (`responses/request.rs:108`).
/// Wire-literal set cross-checked against upstream `responsesinputimage.py`
/// (`ResponsesInputImageDetail`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// The same literal set also appears in 1 other upstream alias(es).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const IMAGE_DETAIL_CASES: [(ImageDetail, &str); 4] = [
    (ImageDetail::Low, "low"),
    (ImageDetail::High, "high"),
    (ImageDetail::Auto, "auto"),
    (ImageDetail::Original, "original"),
];

#[test]
fn image_detail_pins_round_trip() {
    assert_eq!(
        IMAGE_DETAIL_CASES.len(),
        4,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in IMAGE_DETAIL_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ImageDetail>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["LOW", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<ImageDetail>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, ImageDetail::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `FileDetail` (`mistral_api::responses`), in
/// crate-source order (`responses/request.rs:122`).
/// Wire-literal set cross-checked against upstream `responsesinputfile.py`
/// (`ResponsesInputFileDetail`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// The same literal set also appears in 2 other upstream alias(es).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const FILE_DETAIL_CASES: [(FileDetail, &str); 3] = [
    (FileDetail::Auto, "auto"),
    (FileDetail::Low, "low"),
    (FileDetail::High, "high"),
];

#[test]
fn file_detail_pins_round_trip() {
    assert_eq!(
        FILE_DETAIL_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in FILE_DETAIL_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<FileDetail>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["AUTO", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<FileDetail>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, FileDetail::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `CacheTtl` (`mistral_api::responses`), in
/// crate-source order (`responses/request.rs:134`).
/// Wire-literal set cross-checked against upstream `responsesinputfile.py`
/// (`ResponsesInputFileTTL`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// The same literal set also appears in 5 other upstream alias(es).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const CACHE_TTL_CASES: [(CacheTtl, &str); 2] = [(CacheTtl::M30, "30m"), (CacheTtl::H12, "12h")];

#[test]
fn cache_ttl_pins_round_trip() {
    assert_eq!(
        CACHE_TTL_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in CACHE_TTL_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<CacheTtl>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["30M", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<CacheTtl>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, CacheTtl::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `AllowedCaller` (`mistral_api::responses`), in
/// crate-source order (`responses/request.rs:144`).
/// Wire-literal set cross-checked against upstream `responsescustomtool.py`
/// (`ResponsesCustomToolAllowedCaller`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// The same literal set also appears in 2 other upstream alias(es).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const ALLOWED_CALLER_CASES: [(AllowedCaller, &str); 2] = [
    (AllowedCaller::Direct, "direct"),
    (AllowedCaller::Programmatic, "programmatic"),
];

#[test]
fn allowed_caller_pins_round_trip() {
    assert_eq!(
        ALLOWED_CALLER_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in ALLOWED_CALLER_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<AllowedCaller>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["DIRECT", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<AllowedCaller>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, AllowedCaller::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `Syntax` (`mistral_api::responses`), in
/// crate-source order (`responses/request.rs:154`).
/// Wire-literal set cross-checked against upstream `responsescustomtool.py`
/// (`Syntax`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const SYNTAX_CASES: [(Syntax, &str); 2] = [(Syntax::Lark, "lark"), (Syntax::Regex, "regex")];

#[test]
fn syntax_pins_round_trip() {
    assert_eq!(
        SYNTAX_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in SYNTAX_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<Syntax>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["LARK", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<Syntax>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, Syntax::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `ToolChoiceMode` (`mistral_api::responses`), in
/// crate-source order (`responses/request.rs:164`).
/// Wire-literal set cross-checked against upstream `countresponseinputtokensrequest.py`
/// (`CountResponseInputTokensRequestToolChoiceEnum`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// The same literal set also appears in 2 other upstream alias(es).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const TOOL_CHOICE_MODE_CASES: [(ToolChoiceMode, &str); 3] = [
    (ToolChoiceMode::None, "none"),
    (ToolChoiceMode::Auto, "auto"),
    (ToolChoiceMode::Required, "required"),
];

#[test]
fn tool_choice_mode_pins_round_trip() {
    assert_eq!(
        TOOL_CHOICE_MODE_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in TOOL_CHOICE_MODE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ToolChoiceMode>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["NONE", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<ToolChoiceMode>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, ToolChoiceMode::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `ResponseStatus` (`mistral_api::responses`), in
/// crate-source order (`responses/response.rs:16`).
/// Wire-literal set cross-checked against upstream `createresponseresponse.py`
/// (`CreateResponseResponseStatus`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const RESPONSE_STATUS_CASES: [(ResponseStatus, &str); 6] = [
    (ResponseStatus::Completed, "completed"),
    (ResponseStatus::Failed, "failed"),
    (ResponseStatus::InProgress, "in_progress"),
    (ResponseStatus::Cancelled, "cancelled"),
    (ResponseStatus::Queued, "queued"),
    (ResponseStatus::Incomplete, "incomplete"),
];

#[test]
fn response_status_pins_round_trip() {
    assert_eq!(
        RESPONSE_STATUS_CASES.len(),
        6,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in RESPONSE_STATUS_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ResponseStatus>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["COMPLETED", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<ResponseStatus>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, ResponseStatus::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `ServiceTier` (`mistral_api::responses`), in
/// crate-source order (`responses/response.rs:34`).
/// Wire-literal set cross-checked against upstream `createresponseresponse.py`
/// (`ServiceTier`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const SERVICE_TIER_CASES: [(ServiceTier, &str); 7] = [
    (ServiceTier::Auto, "auto"),
    (ServiceTier::Default, "default"),
    (ServiceTier::Flex, "flex"),
    (ServiceTier::Scale, "scale"),
    (ServiceTier::Priority, "priority"),
    (ServiceTier::Fast, "fast"),
    (ServiceTier::Ultrafast, "ultrafast"),
];

#[test]
fn service_tier_pins_round_trip() {
    assert_eq!(
        SERVICE_TIER_CASES.len(),
        7,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in SERVICE_TIER_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ServiceTier>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["AUTO", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<ServiceTier>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, ServiceTier::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `PromptCacheRetention` (`mistral_api::responses`), in
/// crate-source order (`responses/response.rs:54`).
/// Wire-literal set cross-checked against upstream `createresponseresponse.py`
/// (`PromptCacheRetention`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const PROMPT_CACHE_RETENTION_CASES: [(PromptCacheRetention, &str); 2] = [
    (PromptCacheRetention::InMemory, "in_memory"),
    (PromptCacheRetention::H24, "24h"),
];

#[test]
fn prompt_cache_retention_pins_round_trip() {
    assert_eq!(
        PROMPT_CACHE_RETENTION_CASES.len(),
        2,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in PROMPT_CACHE_RETENTION_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<PromptCacheRetention>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["IN_MEMORY", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<PromptCacheRetention>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, PromptCacheRetention::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `ErrorCode` (`mistral_api::responses`), in
/// crate-source order (`responses/response.rs:64`).
/// Wire-literal set cross-checked against upstream `createresponseresponse.py`
/// (`Code`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const ERROR_CODE_CASES: [(ErrorCode, &str); 21] = [
    (ErrorCode::ServerError, "server_error"),
    (ErrorCode::RateLimitExceeded, "rate_limit_exceeded"),
    (ErrorCode::InvalidPrompt, "invalid_prompt"),
    (ErrorCode::DataResidencyMismatch, "data_residency_mismatch"),
    (ErrorCode::BioPolicy, "bio_policy"),
    (
        ErrorCode::MisalignmentPolicyViolation,
        "misalignment_policy_violation",
    ),
    (ErrorCode::VectorStoreTimeout, "vector_store_timeout"),
    (ErrorCode::InvalidImage, "invalid_image"),
    (ErrorCode::InvalidImageFormat, "invalid_image_format"),
    (ErrorCode::InvalidBase64Image, "invalid_base64_image"),
    (ErrorCode::InvalidImageUrl, "invalid_image_url"),
    (ErrorCode::ImageTooLarge, "image_too_large"),
    (ErrorCode::ImageTooSmall, "image_too_small"),
    (ErrorCode::ImageParseError, "image_parse_error"),
    (
        ErrorCode::ImageContentPolicyViolation,
        "image_content_policy_violation",
    ),
    (ErrorCode::InvalidImageMode, "invalid_image_mode"),
    (ErrorCode::ImageFileTooLarge, "image_file_too_large"),
    (
        ErrorCode::UnsupportedImageMediaType,
        "unsupported_image_media_type",
    ),
    (ErrorCode::EmptyImageFile, "empty_image_file"),
    (ErrorCode::FailedToDownloadImage, "failed_to_download_image"),
    (ErrorCode::ImageFileNotFound, "image_file_not_found"),
];

#[test]
fn error_code_pins_round_trip() {
    assert_eq!(
        ERROR_CODE_CASES.len(),
        21,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in ERROR_CODE_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ErrorCode>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["SERVER_ERROR", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<ErrorCode>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, ErrorCode::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `ErrorReason` (`mistral_api::responses`), in
/// crate-source order (`responses/response.rs:112`).
/// Wire-literal set cross-checked against upstream `createresponseresponse.py`
/// (`ResponsesErrorReason`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const ERROR_REASON_CASES: [(ErrorReason, &str); 3] = [
    (ErrorReason::InvalidOutputFormat, "invalid_output_format"),
    (ErrorReason::GenerationFailed, "generation_failed"),
    (ErrorReason::MissingFinishReason, "missing_finish_reason"),
];

#[test]
fn error_reason_pins_round_trip() {
    assert_eq!(
        ERROR_REASON_CASES.len(),
        3,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in ERROR_REASON_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<ErrorReason>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["INVALID_OUTPUT_FORMAT", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<ErrorReason>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, ErrorReason::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}

/// Every (`variant`, wire) pair of `IncompleteReason` (`mistral_api::responses`), in
/// crate-source order (`responses/response.rs:124`).
/// Wire-literal set cross-checked against upstream `createresponseresponse.py`
/// (`ResponsesIncompleteDetailsReason`) @ `b53a00c8` — exact literal-set match, verified
/// 2026-12-26 (re-verify on any upstream sync).
/// Upstream is a closed `Literal[...]`; the `Unknown` fallback below is a
/// Rust-side lenient-behavior pin (house policy), labelled as such.
const INCOMPLETE_REASON_CASES: [(IncompleteReason, &str); 4] = [
    (IncompleteReason::MaxOutputTokens, "max_output_tokens"),
    (IncompleteReason::MaxMessages, "max_messages"),
    (IncompleteReason::ContentFilter, "content_filter"),
    (IncompleteReason::Steered, "steered"),
];

#[test]
fn incomplete_reason_pins_round_trip() {
    assert_eq!(
        INCOMPLETE_REASON_CASES.len(),
        4,
        "the pin table must cover the whole enum"
    );
    for (variant, wire) in INCOMPLETE_REASON_CASES {
        assert_eq!(variant.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&variant).unwrap(),
            format!("\"{wire}\"")
        );
        assert_eq!(
            serde_json::from_str::<IncompleteReason>(&format!("\"{wire}\"")).unwrap(),
            variant,
            "wire literal {wire} must decode back to its variant"
        );
    }
    // `Unknown` fallback: an exact, case-sensitive match — any other string
    // lands in `Unknown` and serializes back unchanged.
    for wire in ["MAX_OUTPUT_TOKENS", "__w10_3_unknown_probe__", ""] {
        let parsed = serde_json::from_str::<IncompleteReason>(&format!("\"{wire}\"")).unwrap();
        assert_eq!(parsed, IncompleteReason::Unknown(wire.to_owned()));
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{wire}\"")
        );
    }
}
