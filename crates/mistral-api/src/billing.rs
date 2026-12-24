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
    /// Whether the plan includes the budget (its month's amount is more
    /// than 0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub included: Option<bool>,
    /// The reset time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub reset_at: Nullable<String>,
    /// The currency.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub currency: Nullable<String>,
    /// Whether pay-as-you-go is enabled for this budget.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payg_enabled: Option<bool>,
    /// The budget's windows: its billing period (`month`), then, on the
    /// Vibe budget for a user whose plan applies them, their own windows
    /// inside it (`week`, `5h`). When the response is `merged`, both
    /// budgets list the merged budget's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub windows: Option<Vec<BudgetWindow>>,
    /// Every other field of the budget entry.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One window of a budget (`BudgetWindow`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BudgetWindow {
    /// The window name: `month`, `member_month`, or a window inside the
    /// month such as `week` or `5h`; names not listed here may come later.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whose usage the window counts: `customer`, `member` or `user`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counts_for: Option<String>,
    /// What the budget pays at most in the window, in the budget currency.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub amount: Nullable<f64>,
    /// What the budget has paid in the window, in the budget currency.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub used: Nullable<f64>,
    /// Percentage of the window's amount used (0-100).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_percentage: Option<f64>,
    /// Whether the plan includes an amount in the window (more than 0).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub included: Option<bool>,
    /// When the window resets (ISO 8601); null for a user's window that
    /// starts with their next request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub resets_at: Nullable<String>,
    /// Every other field of the window.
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
    /// Whether API and Vibe usage draw one budget in this billing period;
    /// when true both budgets report that one budget, windows included.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merged: Option<bool>,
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

/// One spending limit of the caller (`MySpendingLimit`); the enum-ish
/// fields (`source`, `product`, `period`, `anchor`, `currency`) keep their
/// wire strings.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MySpendingLimit {
    /// The limit id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The limit source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The limited product.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product: Option<String>,
    /// The limit period.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period: Option<String>,
    /// How many periods the limit spans.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_count: Option<i64>,
    /// The period anchor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    /// The limit amount.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount: Option<i64>,
    /// The currency.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// What was spent toward the limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used: Option<f64>,
    /// When the limit resets (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub resets_at: Nullable<String>,
    /// Whether the limit is reached.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reached: Option<bool>,
    /// The user group the limit belongs to.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub user_group_id: Nullable<String>,
    /// Whether the limit is locked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
    /// The products the limit covers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub products: Option<Vec<String>>,
    /// Every other field of the limit.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The spending limits of the caller user (`MyUserSpendingLimits`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MyUserSpendingLimits {
    /// Whether the user is exempt from limits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exempt: Option<bool>,
    /// The limits that apply to the user.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limits: Option<Vec<MySpendingLimit>>,
    /// Every other field of the entry.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The spending limits of one API key of the caller
/// (`MyAPIKeySpendingLimits`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MyApiKeySpendingLimits {
    /// The API key id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key_id: Option<String>,
    /// The limits that apply to the key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limits: Option<Vec<MySpendingLimit>>,
    /// Every other field of the entry.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One blocking limit (`SpendingBlockLimit`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpendingBlockLimit {
    /// The blocked product.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub product: Option<String>,
    /// The limit period.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period: Option<String>,
    /// The limit amount.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount: Option<f64>,
    /// The currency.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// When the limit resets (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub resets_at: Nullable<String>,
    /// Whether the limit is locked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
    /// Every other field of the limit.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One spending block (`SpendingBlock`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpendingBlock {
    /// The block reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The block message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The limit that blocks requests.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub limit: Nullable<SpendingBlockLimit>,
    /// Every other field of the block.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The spending blocks by product (`SpendingBlocksByProduct`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpendingBlocksByProduct {
    /// The API product block.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub api: Nullable<SpendingBlock>,
    /// The Vibe product block.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub vibe: Nullable<SpendingBlock>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/billing/spending-limits/me`
/// (`GetMySpendingLimitsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MySpendingLimits {
    /// The caller user's limits.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub user: Nullable<MyUserSpendingLimits>,
    /// The limits of each of the caller's API keys.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_keys: Option<Vec<MyApiKeySpendingLimits>>,
    /// The shared limits currently blocking requests.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<SpendingBlocksByProduct>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Billing<'_> {
    /// Gets the spending limits that apply to the caller (`GET
    /// /v1/billing/spending-limits/me`).
    ///
    /// # Errors
    ///
    /// As in [`Billing::get_budget`].
    pub async fn get_my_spending_limits(
        &self,
        opts: &RequestOptions,
    ) -> Result<MySpendingLimits, Error> {
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/spending-limits/me")), opts)
            .await?;
        decode(&response.body)
    }
}
