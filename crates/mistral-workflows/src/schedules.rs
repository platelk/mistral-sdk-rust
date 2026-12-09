//! The workflows schedules endpoints (`/v1/workflows/schedules*`),
//! mirroring `mistralai/client/schedules.py`: list, create, get, update
//! (PATCH), delete, pause, resume and trigger. The methods hang off
//! [`Workflows`](crate::control_plane::Workflows) and go through
//! [`mistral_api::Client::send`]. Decoding is lenient: every response field
//! is optional and unmodelled keys are kept in `extra`.

use mistral_api::{Error, Nullable, RawRequest, RequestOptions};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::control_plane::Workflows;

/// The `/v1/workflows/schedules` path.
const PATH: &str = "/v1/workflows/schedules";

/// The wire names of the typed fields of [`WorkflowScheduleRequest`]: a
/// top-level `extra` key reusing one of them is rejected before any request.
const CREATE_TYPED_KEYS: [&str; 7] = [
    "schedule",
    "workflow_registration_id",
    "workflow_version_id",
    "workflow_identifier",
    "workflow_task_queue",
    "schedule_id",
    "deployment_name",
];

/// The wire names of the typed fields of [`WorkflowScheduleUpdateRequest`].
const UPDATE_TYPED_KEYS: [&str; 1] = ["schedule"];

/// The wire names of the typed fields of [`WorkflowSchedulePauseRequest`].
const PAUSE_TYPED_KEYS: [&str; 1] = ["note"];

/// The wire names of the typed fields of [`WorkflowScheduleTriggerRequest`].
const TRIGGER_TYPED_KEYS: [&str; 1] = ["overlap"];

/// The schedule status filter (`active` / `paused`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleStatus {
    /// `"active"`.
    Active,
    /// `"paused"`.
    Paused,
    /// Any other value, kept as is.
    Unknown(String),
}

impl ScheduleStatus {
    /// The wire string of this status.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for ScheduleStatus {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ScheduleStatus {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "active" => Self::Active,
            "paused" => Self::Paused,
            _ => Self::Unknown(value),
        })
    }
}

/// Percent-encodes one path segment; empty, `.` and `..` are rejected.
fn encode_segment(segment: &str, field: &'static str) -> Result<String, Error> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    if segment.is_empty() || segment == "." || segment == ".." {
        return Err(Error::InvalidConfig { field });
    }
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0F)]));
        }
    }
    Ok(out)
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Serialises a request body, rejecting an `extra` key that names a typed
/// field of the request.
fn build_body<T: Serialize>(
    req: &T,
    extra: &Map<String, Value>,
    typed: &[&str],
) -> Result<Value, Error> {
    if extra.keys().any(|key| typed.contains(&key.as_str())) {
        return Err(Error::InvalidConfig { field: "extra" });
    }
    serde_json::to_value(req).map_err(|source| Error::Decode { source })
}

/// Appends the `Nullable` query pair when it carries a value.
fn nullable_query(request: RawRequest, key: &str, value: &Nullable<String>) -> RawRequest {
    match value {
        Nullable::Value(value) => request.query(key, value),
        Nullable::Absent | Nullable::Null => request,
    }
}

/// A schedule definition (`ScheduleDefinition`): the Temporal schedule
/// spec, passed through as a JSON object.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScheduleDefinition {
    /// The schedule spec fields (`calendars`, `intervals`,
    /// `cron_expressions`, …), kept as a JSON object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A partial schedule definition (`PartialScheduleDefinition`) for PATCH
/// updates: every field optional, passed through as a JSON object.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartialScheduleDefinition {
    /// The fields to update, kept as a JSON object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST /v1/workflows/schedules` (`WorkflowScheduleRequest`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorkflowScheduleRequest {
    /// Specification of the times scheduled actions may occur.
    pub schedule: ScheduleDefinition,
    /// The ID of the workflow registration to schedule.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workflow_registration_id: Nullable<String>,
    /// Deprecated: use `workflow_registration_id`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workflow_version_id: Nullable<String>,
    /// The name or ID of the workflow to schedule.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workflow_identifier: Nullable<String>,
    /// Deprecated task queue; use `deployment_name`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub workflow_task_queue: Nullable<String>,
    /// A custom schedule ID; a random one is generated when absent.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub schedule_id: Nullable<String>,
    /// Name of the deployment to route this schedule to.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub deployment_name: Nullable<String>,
    /// Extra fields the crate does not model, flattened last.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl WorkflowScheduleRequest {
    /// Builds a create request for `schedule`.
    #[must_use]
    pub fn new(schedule: ScheduleDefinition) -> Self {
        Self {
            schedule,
            workflow_registration_id: Nullable::Absent,
            workflow_version_id: Nullable::Absent,
            workflow_identifier: Nullable::Absent,
            workflow_task_queue: Nullable::Absent,
            schedule_id: Nullable::Absent,
            deployment_name: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The body of `PATCH /v1/workflows/schedules/{schedule_id}`
/// (`WorkflowScheduleUpdateRequest`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorkflowScheduleUpdateRequest {
    /// Schedule definition for partial updates.
    pub schedule: PartialScheduleDefinition,
    /// Extra fields the crate does not model, flattened last.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl WorkflowScheduleUpdateRequest {
    /// Builds an update request for `schedule`.
    #[must_use]
    pub fn new(schedule: PartialScheduleDefinition) -> Self {
        Self {
            schedule,
            extra: Map::new(),
        }
    }
}

/// The body of `POST .../pause` and `POST .../resume`
/// (`WorkflowSchedulePauseRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WorkflowSchedulePauseRequest {
    /// Optional note recorded when pausing or resuming.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub note: Nullable<String>,
    /// Extra fields the crate does not model, flattened last.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST .../trigger` (`WorkflowScheduleTriggerRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WorkflowScheduleTriggerRequest {
    /// Optional overlap policy override (Temporal `ScheduleOverlapPolicy`
    /// int) for the immediate trigger.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub overlap: Nullable<i64>,
    /// Extra fields the crate does not model, flattened last.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The query of `GET /v1/workflows/schedules`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListSchedules {
    /// Filter by exact workflow name.
    pub workflow_name: Nullable<String>,
    /// Filter by user ID; `"current"` resolves to the authenticated user.
    pub user_id: Nullable<String>,
    /// Filter by schedule status.
    pub status: Nullable<ScheduleStatus>,
    /// Fuzzy search over workflow name, display name, description, or ID.
    pub search: Nullable<String>,
    /// Number of items per page.
    pub page_size: Option<u32>,
    /// Token for the next page of results.
    pub next_page_token: Nullable<String>,
}

/// One schedule as returned by the API (`ScheduleDefinitionOutput`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScheduleDefinitionOutput {
    /// Input to provide to the workflow when starting it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    /// Unique identifier for the schedule.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schedule_id: Option<String>,
    /// Name of the workflow this schedule triggers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_name: Option<String>,
    /// Whether the schedule is paused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<bool>,
    /// The schedule status.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub status: Nullable<ScheduleStatus>,
    /// Every other field of the schedule.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/workflows/schedules`
/// (`WorkflowScheduleListResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowScheduleListResponse {
    /// A list of workflow schedules.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schedules: Vec<ScheduleDefinitionOutput>,
    /// Token for the next page of results, `null` on the last page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next_page_token: Nullable<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/workflows/schedules` and `PATCH
/// /v1/workflows/schedules/{schedule_id}` (`WorkflowScheduleResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowScheduleResponse {
    /// The ID of the schedule.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schedule_id: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Builds the query of `GET /v1/workflows/schedules`.
fn list_query(mut request: RawRequest, query: &ListSchedules) -> RawRequest {
    request = nullable_query(request, "workflow_name", &query.workflow_name);
    request = nullable_query(request, "user_id", &query.user_id);
    if let Nullable::Value(status) = &query.status {
        request = request.query("status", status.as_str());
    }
    request = nullable_query(request, "search", &query.search);
    if let Some(page_size) = query.page_size {
        request = request.query("page_size", page_size.to_string());
    }
    request = nullable_query(request, "next_page_token", &query.next_page_token);
    request
}

impl Workflows {
    /// Lists schedules (`GET /v1/workflows/schedules`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`mistral_api::Client::send`], with a 2xx body that
    /// is not a JSON object of the list shape mapped to [`Error::Decode`].
    pub async fn list_schedules(
        &self,
        query: &ListSchedules,
        opts: &RequestOptions,
    ) -> Result<WorkflowScheduleListResponse, Error> {
        let response = self
            .client()
            .send(list_query(RawRequest::get(PATH), query), opts)
            .await?;
        decode(&response.body)
    }

    /// Creates a schedule (`POST /v1/workflows/schedules`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise as in
    /// [`Workflows::list_schedules`].
    pub async fn create_schedule(
        &self,
        req: &WorkflowScheduleRequest,
        opts: &RequestOptions,
    ) -> Result<WorkflowScheduleResponse, Error> {
        let body = build_body(req, &req.extra, &CREATE_TYPED_KEYS)?;
        let response = self
            .client()
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets one schedule (`GET /v1/workflows/schedules/{schedule_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `schedule_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Workflows::list_schedules`].
    pub async fn get_schedule(
        &self,
        schedule_id: &str,
        opts: &RequestOptions,
    ) -> Result<ScheduleDefinitionOutput, Error> {
        let id = encode_segment(schedule_id, "schedule_id")?;
        let response = self
            .client()
            .send(RawRequest::get(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Deletes one schedule (`DELETE /v1/workflows/schedules/{schedule_id}`,
    /// `204 No Content` on success).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_schedule`].
    pub async fn delete_schedule(
        &self,
        schedule_id: &str,
        opts: &RequestOptions,
    ) -> Result<(), Error> {
        let id = encode_segment(schedule_id, "schedule_id")?;
        self.client()
            .send(RawRequest::delete(format!("{PATH}/{id}")), opts)
            .await?;
        Ok(())
    }

    /// Updates one schedule (`PATCH /v1/workflows/schedules/{schedule_id}`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::create_schedule`], with the update typed keys.
    pub async fn update_schedule(
        &self,
        schedule_id: &str,
        req: &WorkflowScheduleUpdateRequest,
        opts: &RequestOptions,
    ) -> Result<WorkflowScheduleResponse, Error> {
        let id = encode_segment(schedule_id, "schedule_id")?;
        let body = build_body(req, &req.extra, &UPDATE_TYPED_KEYS)?;
        let response = self
            .client()
            .send(RawRequest::patch_json(format!("{PATH}/{id}"), body), opts)
            .await?;
        decode(&response.body)
    }

    /// Pauses one schedule (`POST /v1/workflows/schedules/{schedule_id}/pause`,
    /// `204 No Content` on success).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_schedule`], plus [`Error::InvalidConfig`] for an
    /// `extra` key naming `note`.
    pub async fn pause_schedule(
        &self,
        schedule_id: &str,
        req: &WorkflowSchedulePauseRequest,
        opts: &RequestOptions,
    ) -> Result<(), Error> {
        let id = encode_segment(schedule_id, "schedule_id")?;
        let body = build_body(req, &req.extra, &PAUSE_TYPED_KEYS)?;
        self.client()
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/pause"), body),
                opts,
            )
            .await?;
        Ok(())
    }

    /// Resumes one schedule (`POST
    /// /v1/workflows/schedules/{schedule_id}/resume`, `204 No Content` on
    /// success).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::pause_schedule`].
    pub async fn resume_schedule(
        &self,
        schedule_id: &str,
        req: &WorkflowSchedulePauseRequest,
        opts: &RequestOptions,
    ) -> Result<(), Error> {
        let id = encode_segment(schedule_id, "schedule_id")?;
        let body = build_body(req, &req.extra, &PAUSE_TYPED_KEYS)?;
        self.client()
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/resume"), body),
                opts,
            )
            .await?;
        Ok(())
    }

    /// Triggers one schedule immediately (`POST
    /// /v1/workflows/schedules/{schedule_id}/trigger`, `204 No Content` on
    /// success).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::pause_schedule`], with the trigger typed keys.
    pub async fn trigger_schedule(
        &self,
        schedule_id: &str,
        req: &WorkflowScheduleTriggerRequest,
        opts: &RequestOptions,
    ) -> Result<(), Error> {
        let id = encode_segment(schedule_id, "schedule_id")?;
        let body = build_body(req, &req.extra, &TRIGGER_TYPED_KEYS)?;
        self.client()
            .send(
                RawRequest::post_json(format!("{PATH}/{id}/trigger"), body),
                opts,
            )
            .await?;
        Ok(())
    }
}
