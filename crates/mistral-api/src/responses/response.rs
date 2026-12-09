//! Response-side types of the Responses API: [`ResponseObject`],
//! [`CountInputTokensResponse`], the output items, errors and usage.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use super::request::{
    FunctionToolCall, OutputMessage, ReasoningConfig, ReasoningItem, ResponseTool, TextConfig,
    ToolChoice, Truncation,
};
use super::{decode_variant, serialize_tagged};
use crate::Nullable;

wire_enum! {
    /// The status of a response object.
    ResponseStatus {
        /// `"completed"`.
        Completed => "completed",
        /// `"failed"`.
        Failed => "failed",
        /// `"in_progress"`.
        InProgress => "in_progress",
        /// `"cancelled"`.
        Cancelled => "cancelled",
        /// `"queued"`.
        Queued => "queued",
        /// `"incomplete"`.
        Incomplete => "incomplete",
    }
}

wire_enum! {
    /// The service tier a response was processed at.
    ServiceTier {
        /// `"auto"`.
        Auto => "auto",
        /// `"default"`.
        Default => "default",
        /// `"flex"`.
        Flex => "flex",
        /// `"scale"`.
        Scale => "scale",
        /// `"priority"`.
        Priority => "priority",
        /// `"fast"`.
        Fast => "fast",
        /// `"ultrafast"`.
        Ultrafast => "ultrafast",
    }
}

wire_enum! {
    /// The prompt-cache retention of a response.
    PromptCacheRetention {
        /// `"in_memory"`.
        InMemory => "in_memory",
        /// `"24h"`.
        H24 => "24h",
    }
}

wire_enum! {
    /// The `code` of a [`ResponseError`].
    ErrorCode {
        /// `"server_error"`.
        ServerError => "server_error",
        /// `"rate_limit_exceeded"`.
        RateLimitExceeded => "rate_limit_exceeded",
        /// `"invalid_prompt"`.
        InvalidPrompt => "invalid_prompt",
        /// `"data_residency_mismatch"`.
        DataResidencyMismatch => "data_residency_mismatch",
        /// `"bio_policy"`.
        BioPolicy => "bio_policy",
        /// `"misalignment_policy_violation"`.
        MisalignmentPolicyViolation => "misalignment_policy_violation",
        /// `"vector_store_timeout"`.
        VectorStoreTimeout => "vector_store_timeout",
        /// `"invalid_image"`.
        InvalidImage => "invalid_image",
        /// `"invalid_image_format"`.
        InvalidImageFormat => "invalid_image_format",
        /// `"invalid_base64_image"`.
        InvalidBase64Image => "invalid_base64_image",
        /// `"invalid_image_url"`.
        InvalidImageUrl => "invalid_image_url",
        /// `"image_too_large"`.
        ImageTooLarge => "image_too_large",
        /// `"image_too_small"`.
        ImageTooSmall => "image_too_small",
        /// `"image_parse_error"`.
        ImageParseError => "image_parse_error",
        /// `"image_content_policy_violation"`.
        ImageContentPolicyViolation => "image_content_policy_violation",
        /// `"invalid_image_mode"`.
        InvalidImageMode => "invalid_image_mode",
        /// `"image_file_too_large"`.
        ImageFileTooLarge => "image_file_too_large",
        /// `"unsupported_image_media_type"`.
        UnsupportedImageMediaType => "unsupported_image_media_type",
        /// `"empty_image_file"`.
        EmptyImageFile => "empty_image_file",
        /// `"failed_to_download_image"`.
        FailedToDownloadImage => "failed_to_download_image",
        /// `"image_file_not_found"`.
        ImageFileNotFound => "image_file_not_found",
    }
}

wire_enum! {
    /// The `reason` of a [`ResponseError`].
    ErrorReason {
        /// `"invalid_output_format"`.
        InvalidOutputFormat => "invalid_output_format",
        /// `"generation_failed"`.
        GenerationFailed => "generation_failed",
        /// `"missing_finish_reason"`.
        MissingFinishReason => "missing_finish_reason",
    }
}

wire_enum! {
    /// The `reason` of [`IncompleteDetails`].
    IncompleteReason {
        /// `"max_output_tokens"`.
        MaxOutputTokens => "max_output_tokens",
        /// `"max_messages"`.
        MaxMessages => "max_messages",
        /// `"content_filter"`.
        ContentFilter => "content_filter",
        /// `"steered"`.
        Steered => "steered",
    }
}

tagged_union! {
/// One output item of a [`ResponseObject`], tagged by `type`.
    /// An output item of a response.
    OutputItem {
        /// `"message"`.
        Message(OutputMessage) => "message",
        /// `"function_call"`.
        FunctionCall(FunctionToolCall) => "function_call",
        /// `"reasoning"`.
        Reasoning(ReasoningItem) => "reasoning",
    }
}

/// The response of `POST /v1/responses` (`object: "response"`). Decoding is
/// lenient: every field is optional and unmodelled keys are kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResponseObject {
    /// The response id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The creation time, as a unix timestamp.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<f64>,
    /// The model that produced the response.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The output items.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub output: Vec<OutputItem>,
    /// Whether parallel tool calls were enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parallel_tool_calls: Option<bool>,
    /// The tool choice that was applied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ToolChoice>,
    /// The tools that were available.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ResponseTool>,
    /// The error, when the response failed.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub error: Nullable<ResponseError>,
    /// Why the response is incomplete.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub incomplete_details: Nullable<IncompleteDetails>,
    /// The instructions that were applied.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub instructions: Nullable<String>,
    /// The metadata attached to the request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<BTreeMap<String, String>>,
    /// The object type (`"response"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// The temperature that was applied.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub temperature: Nullable<f64>,
    /// The nucleus sampling parameter that was applied.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub top_p: Nullable<f64>,
    /// Whether the response ran in the background.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub background: Nullable<bool>,
    /// The completion time, as a unix timestamp.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub completed_at: Nullable<f64>,
    /// The maximum number of output tokens that was applied.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub max_output_tokens: Nullable<i64>,
    /// The maximum number of tool calls that was applied.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub max_tool_calls: Nullable<i64>,
    /// The id of the previous response.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub previous_response_id: Nullable<String>,
    /// The prompt cache key that was applied.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prompt_cache_key: Nullable<String>,
    /// The prompt-cache retention that was applied.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub prompt_cache_retention: Nullable<PromptCacheRetention>,
    /// The reasoning configuration that was applied.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub reasoning: Nullable<ReasoningConfig>,
    /// The safety identifier of the request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub safety_identifier: Nullable<String>,
    /// The service tier the request was processed at.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub service_tier: Nullable<ServiceTier>,
    /// The status of the response.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub status: Nullable<ResponseStatus>,
    /// The output text configuration that was applied.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub text: Nullable<TextConfig>,
    /// The number of top logprobs that was applied.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub top_logprobs: Nullable<i64>,
    /// The truncation strategy that was applied.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub truncation: Nullable<Truncation>,
    /// The token usage of the response.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub usage: Nullable<ResponsesUsage>,
    /// The user the response belongs to.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub user: Nullable<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The error of a failed response.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResponseError {
    /// The error code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<ErrorCode>,
    /// The error message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The error reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<ErrorReason>,
    /// The misalignment details, for policy errors.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub misalignment: Nullable<Misalignment>,
    /// The parameter the error concerns.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub param: Nullable<String>,
    /// The error type.
    #[serde(rename = "type", default, skip_serializing_if = "Nullable::is_absent")]
    pub error_type: Nullable<String>,
    /// Every other field of the error.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The misalignment details of a policy error.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Misalignment {
    /// The detailed explanation.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub detailed_explanation: Nullable<String>,
    /// The error type.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub error_type: Nullable<String>,
    /// What was reviewed.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub review_target: Nullable<String>,
    /// The steer that was applied.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub steer: Nullable<MisalignmentSteer>,
    /// Every other field of the misalignment.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The steer of a [`Misalignment`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MisalignmentSteer {
    /// The steer message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Every other field of the steer.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Why a response is incomplete.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IncompleteDetails {
    /// The reason.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub reason: Nullable<IncompleteReason>,
    /// Every other field of the details.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The token usage of a response.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResponsesUsage {
    /// The input tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<i64>,
    /// The input token details.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_tokens_details: Option<InputTokensDetails>,
    /// The output tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<i64>,
    /// The output token details.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_tokens_details: Option<OutputTokensDetails>,
    /// Every other field of the usage.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The input token details of a [`ResponsesUsage`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InputTokensDetails {
    /// The tokens written to the cache.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<i64>,
    /// The tokens read from the cache.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_tokens: Option<i64>,
    /// Every other field of the details.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The output token details of a [`ResponsesUsage`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OutputTokensDetails {
    /// The reasoning tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_tokens: Option<i64>,
    /// Every other field of the details.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/responses/input_tokens` (`object:
/// "response.input_tokens"`). Decoding is lenient: every field is optional
/// and unmodelled keys are kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CountInputTokensResponse {
    /// The counted input tokens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<i64>,
    /// The object type (`"response.input_tokens"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
