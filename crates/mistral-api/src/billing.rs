//! Billing (`GET /v1/billing/budget`, `GET /v1/billing/subscription`),
//! typed on top of [`Client::send`](crate::Client::send). Decoding is
//! lenient: response fields are optional and unmodelled keys are kept in
//! `extra` and re-serialised unchanged.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The `/v1/billing` path prefix.
const PATH: &str = "/v1/billing";

impl Client {
    /// Returns the billing accessor.
    #[must_use]
    pub fn billing(&self) -> Billing<'_> {
        Billing { client: self }
    }
}

/// The typed accessor of `/v1/billing*`.
#[derive(Clone, Copy, Debug)]
pub struct Billing<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// One budget entry (`BudgetDetail`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BudgetDetail {
    /// The usage percentage of the budget.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_percentage: Option<f64>,
    /// The initial budget amount.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initial_budget: Option<f64>,
    /// The reset time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub reset_at: Nullable<String>,
    /// The currency.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub currency: Nullable<String>,
    /// Whether pay-as-you-go is enabled for this budget.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payg_enabled: Option<bool>,
    /// Every other field of the budget entry.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/billing/budget` (`GetBudgetResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Budget {
    /// The vibe budget.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vibe_budget: Option<BudgetDetail>,
    /// The API budget.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_budget: Option<BudgetDetail>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/billing/subscription`
/// (`GetSubscriptionResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Subscription {
    /// The plan name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_name: Option<String>,
    /// Whether pay-as-you-go is enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payg_enabled: Option<bool>,
    /// Whether vibe pay-as-you-go is enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vibe_payg_enabled: Option<bool>,
    /// Whether the subscription is enterprise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enterprise: Option<bool>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Billing<'_> {
    /// Gets the budget of the current workspace (`GET
    /// /v1/billing/budget`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the budget shape mapped to
    /// [`Error::Decode`].
    pub async fn get_budget(&self, opts: &RequestOptions) -> Result<Budget, Error> {
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/budget")), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets the subscription of the current workspace (`GET
    /// /v1/billing/subscription`).
    ///
    /// # Errors
    ///
    /// As in [`Billing::get_budget`].
    pub async fn get_subscription(&self, opts: &RequestOptions) -> Result<Subscription, Error> {
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/subscription")), opts)
            .await?;
        decode(&response.body)
    }
}
