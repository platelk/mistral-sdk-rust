# Unit `api-chat`: interface decisions (binding)

Test: `checks/mistral-sdk/api-chat/chat.rs`, copied to `crates/mistral-api/tests/chat.rs`.
Example: `crates/mistral-api/examples/chat.rs` (compiles; uses `Client::from_env`).

## Accessor (`src/chat/**`)

- `Client::chat(&self) -> Chat<'_>` (`mistral_api::chat::Chat`).
- `Chat::create(&self, req: &ChatRequest, opts: &RequestOptions) -> Result<ChatResponse, Error>`:
  `POST /v1/chat/completions`, `Idempotency::Safe`, JSON body.
- `Chat::create_json<T: DeserializeOwned>(&self, req: &ChatRequest, opts: &RequestOptions) -> Result<T, Error>`:
  decodes the envelope as `ChatResponse`; no choice, a first choice without
  `message`, or `content_text(content)` = `None` -> `Error::EmptyResponse`;
  text that does not parse as `T` -> `Error::Decode`.
- `Chat::create_value(&self, req: &ChatRequest, opts: &RequestOptions) -> Result<serde_json::Value, Error>`:
  the raw envelope, unchanged; a non-JSON body -> `Error::Decode`.
- `mistral_api::chat::content_text(content: &serde_json::Value) -> Option<String>`:
  hm-llm 835c778 rule verbatim. Takes the `message.content` value (not the
  envelope): string -> itself (even empty); array -> concatenation of `text`
  string of parts whose `type == "text"`, `None` if that is empty; anything
  else -> `None`.

## Request types (all `Clone + Debug + Serialize`; enums/parts also `Deserialize + PartialEq`)

- `ChatRequest::new(model: impl Into<String>, messages: Vec<Message>)`; pub
  fields: `model: String`, `messages: Vec<Message>`, `temperature: Option<f64>`,
  `top_p: Option<f64>`, `max_tokens: Option<u32>`, `random_seed: Option<u64>`,
  `stop: Option<Vec<String>>`, `response_format: Option<ResponseFormat>`,
  `tools: Option<Vec<Tool>>`, `tool_choice: Option<ToolChoice>`,
  `reasoning_effort: Option<ReasoningEffort>`, `extra: serde_json::Map<String, Value>`
  (flattened last). `None` fields are omitted; `stream` is never sent.
- Serialised key order (checked on raw bytes): `model`, `temperature`,
  `messages`, `response_format`, then the rest (`reasoning_effort` after
  `response_format`), `extra` last.
- A finite integral `temperature`/`top_p` serialises as a JSON integer
  (`0.0` -> `0`, as hm-llm sent `"temperature":0`); otherwise as a float.
- `Message` constructors: `system(impl Into<String>)`, `user(impl Into<String>)`,
  `user_parts(Vec<ContentPart>)`, `assistant(impl Into<String>)`,
  `tool(tool_call_id: impl Into<String>, content: impl Into<String>)`. Wire:
  `{"role":"system","content":..}` (`role` first), user content string or
  parts array, tool `{"role":"tool","tool_call_id":..,"content":..}`.
- `ContentPart::{Text{text: String}, ImageUrl{image_url: ImageUrl}, Unknown(Value)}`,
  tagged by `type` (`text`, `image_url`); unknown `type` keeps the whole object
  and re-serialises it unchanged. Helpers `ContentPart::text(impl Into<String>)`,
  `ContentPart::image_url(ImageUrl)`.
- `ImageUrl::{Url(String), Object{url: String, detail: Option<String>}}`
  (untagged; `Url` is a bare string, `Object` omits `detail` when `None`).
  `ImageUrl::png_data_uri(png: &[u8]) -> ImageUrl` returns
  `Object{url: "data:image/png;base64,<STANDARD base64>", detail: None}` (hm-llm object form).
- `ResponseFormat::JsonSchema{name: String, schema: Value, strict: bool}`;
  `ResponseFormat::json_schema(name: impl Into<String>, schema: Value)` sets
  `strict: true`; serialises `{"type":"json_schema","json_schema":{"name","strict","schema"}}`.
- `Tool::function(name: impl Into<String>, description: impl Into<String>, parameters: Value)`
  -> `{"type":"function","function":{"name","description","parameters"}}`.
- `ToolChoice` open string enum: `Auto`="auto", `None`="none", `Any`="any",
  `Required`="required", `Unknown(String)`.
- `ReasoningEffort` open string enum: `None`, `Minimal`, `Low`, `Medium`,
  `High`, `Xhigh`, `Max` (lowercase wire names), `Unknown(String)`.

## Response types (`Clone + Debug + Deserialize + Serialize`, lenient)

Every field is `Option` or a defaulted `Vec`; a missing field never fails;
unmodelled keys go to `#[serde(flatten)] extra: Map<String, Value>`.

- `ChatResponse{id: Option<String>, object: Option<String>, model: Option<String>,
  created: Option<i64>, usage: Option<Usage>, choices: Vec<Choice>, extra}`.
  `Usage` is the crate's lenient `mistral_api::Usage`.
- `Choice{index: Option<u32>, message: Option<AssistantMessage>,
  finish_reason: Option<FinishReason>, extra}`.
- `AssistantMessage{role: Option<String>, content: Option<Value>,
  tool_calls: Option<Vec<ToolCall>>, extra}` (`prefix` is not modelled: it
  lands in `extra`); `AssistantMessage::text(&self) -> Option<String>` =
  `content_text` of `content`.
- `ToolCall{id: Option<String>, function: FunctionCall (#[serde(default)]), extra}`;
  `FunctionCall{name: Option<String>, arguments: Option<Arguments>, extra}`;
  `Arguments::{String(String), Object(Map<String, Value>)}` (untagged, `PartialEq`).
- `FinishReason` open string enum: `Stop`, `Length`, `ModelLength`
  ("model_length"), `Error`, `ToolCalls` ("tool_calls"), `Unknown(String)`.

## Errors

Transport mapping unchanged: 422 -> `Error::Validation` (not retried); 5xx
retried per `RetryPolicy` / `RequestOptions::max_retries`, then `Error::Api`.
