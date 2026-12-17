//! Formatting helpers converting Mistral API payloads to `OTEL` `GenAI`
//! convention formats: the Rust port of client-python
//! `extra/observability/formatting.py`.
//!
//! Pure functions with no OTEL dependencies — they transform
//! [`serde_json::Value`] dicts into the `GenAI` semantic-convention schemas
//! for input messages, output messages and tool definitions. The caller is
//! responsible for the final JSON serialization (a single `to_string` on
//! the whole collection) before setting span attributes.
//!
//! Schemas:
//! - Input messages: <https://github.com/open-telemetry/semantic-conventions/blob/main/docs/gen-ai/gen-ai-input-messages.json>
//! - Output messages: <https://github.com/open-telemetry/semantic-conventions/blob/main/docs/gen-ai/gen-ai-output-messages.json>
//! - Tool definitions: <https://github.com/Cirilla-zmh/semantic-conventions/blob/cc4d07e7e56b80e9aa5904a3d524c134699da37f/docs/gen-ai/gen-ai-tool-definitions.json>

use serde_json::{Map, Value};

/// Python's `str()` on a JSON value, used by the fallback branches of
/// [`content_to_parts`] (e.g. a non-list `thinking` field).
fn py_str(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => "None".to_string(),
        Value::Bool(b) => {
            if *b {
                "True".to_string()
            } else {
                "False".to_string()
            }
        }
        Value::Number(n) => n.to_string(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// Python truthiness of a JSON value (`if not x`): null, false, zero, ""
/// and empty arrays/objects are falsy.
fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_none_or(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn insert_str(map: &mut Map<String, Value>, key: &str, value: &str) {
    map.insert(key.to_string(), Value::String(value.to_string()));
}

fn text_part(content: &str) -> Value {
    let mut part = Map::new();
    insert_str(&mut part, "type", "text");
    insert_str(&mut part, "content", content);
    Value::Object(part)
}

/// Maps one content chunk object to its `OTEL` part, per the Python
/// `_content_to_parts` chunk mapping.
fn chunk_to_part(chunk: &Map<String, Value>) -> Value {
    let chunk_type = chunk
        .get("type")
        .cloned()
        .unwrap_or_else(|| Value::String(String::new()));
    match chunk_type.as_str() {
        Some("text") => {
            let content = chunk
                .get("text")
                .cloned()
                .unwrap_or_else(|| Value::String(String::new()));
            let mut part = Map::new();
            insert_str(&mut part, "type", "text");
            part.insert("content".to_string(), content);
            Value::Object(part)
        }
        Some("thinking") => {
            let thinking = chunk
                .get("thinking")
                .cloned()
                .unwrap_or_else(|| Value::String(String::new()));
            let content = match &thinking {
                Value::Array(subs) => subs
                    .iter()
                    .filter_map(|sub| {
                        if sub.get("type").and_then(Value::as_str) == Some("text") {
                            Some(
                                sub.get("text")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                            )
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
                other => py_str(other),
            };
            let mut part = Map::new();
            insert_str(&mut part, "type", "reasoning");
            insert_str(&mut part, "content", &content);
            Value::Object(part)
        }
        Some("image_url") => {
            let url = chunk
                .get("image_url")
                .cloned()
                .unwrap_or_else(|| Value::Object(Map::new()));
            let uri = match &url {
                Value::Object(o) => o
                    .get("url")
                    .cloned()
                    .unwrap_or_else(|| Value::String(String::new())),
                other => Value::String(py_str(other)),
            };
            let mut part = Map::new();
            insert_str(&mut part, "type", "uri");
            insert_str(&mut part, "modality", "image");
            part.insert("uri".to_string(), uri);
            Value::Object(part)
        }
        // Catch-all for other content chunk types.
        _ => {
            let mut part = Map::new();
            part.insert("type".to_string(), chunk_type);
            Value::Object(part)
        }
    }
}

/// Converts Mistral message content to an `OTEL` parts array
/// (Python `_content_to_parts`).
///
/// Mistral content is either a string or an array of content chunks.
/// `None` (missing or JSON null) yields no parts; a bare string yields one
/// text part. Non-string, non-object chunks inside the array are skipped,
/// exactly like the Python helper.
#[must_use]
pub fn content_to_parts(content: Option<&Value>) -> Vec<Value> {
    match content {
        Some(Value::String(s)) => vec![text_part(s)],
        Some(Value::Array(chunks)) => {
            let mut parts = Vec::new();
            for chunk in chunks {
                match chunk {
                    Value::String(s) => parts.push(text_part(s)),
                    Value::Object(map) => parts.push(chunk_to_part(map)),
                    _ => {}
                }
            }
            parts
        }
        // Python iterates a dict's keys, so an object content yields one
        // text part per key.
        Some(Value::Object(map)) => map.keys().map(|k| text_part(k)).collect(),
        // None, JSON null and scalars: Python raises TypeError iterating a
        // scalar; leniently no parts.
        _ => Vec::new(),
    }
}

/// Converts Mistral `tool_calls` to `OTEL` `tool_call` parts
/// (Python `_tool_calls_to_parts`).
#[must_use]
pub fn tool_calls_to_parts(tool_calls: Option<&Value>) -> Vec<Value> {
    let Some(Value::Array(calls)) = tool_calls else {
        return Vec::new();
    };
    let mut parts = Vec::new();
    for tc in calls {
        let Some(tc_obj) = tc.as_object() else {
            continue;
        };
        let func = tc_obj
            .get("function")
            .filter(|f| is_truthy(f))
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut part = Map::new();
        insert_str(&mut part, "type", "tool_call");
        part.insert(
            "name".to_string(),
            func.get("name")
                .cloned()
                .unwrap_or_else(|| Value::String(String::new())),
        );
        if let Some(id) = tc_obj.get("id")
            && !id.is_null()
        {
            part.insert("id".to_string(), id.clone());
        }
        if let Some(arguments) = func.get("arguments")
            && !arguments.is_null()
        {
            part.insert("arguments".to_string(), arguments.clone());
        }
        parts.push(Value::Object(part));
    }
    parts
}

/// Formats a single input message per the `OTEL` `GenAI` convention
/// (Python `format_input_message`).
///
/// `ChatMessage`: `{role (required), parts (required), name?}`.
/// Conversation entry objects (e.g. `function.result`) carry no `role` —
/// they are detected via their `type` and mapped to the closest `OTEL` role.
#[must_use]
pub fn format_input_message(message: &Value) -> Value {
    let obj = message.as_object().cloned().unwrap_or_default();

    // Conversation entry: `function.result` -> `OTEL` tool role.
    if obj.get("type").and_then(Value::as_str) == Some("function.result") {
        let mut part = Map::new();
        insert_str(&mut part, "type", "tool_call_response");
        part.insert(
            "response".to_string(),
            obj.get("result").cloned().unwrap_or(Value::Null),
        );
        if let Some(id) = obj.get("tool_call_id")
            && !id.is_null()
        {
            part.insert("id".to_string(), id.clone());
        }
        let mut out = Map::new();
        insert_str(&mut out, "role", "tool");
        out.insert("parts".to_string(), Value::Array(vec![Value::Object(part)]));
        return Value::Object(out);
    }

    let role = obj
        .get("role")
        .cloned()
        .unwrap_or_else(|| Value::String("unknown".to_string()));
    let parts = if role.as_str() == Some("tool") {
        // Tool messages are responses to tool calls.
        let mut tool_part = Map::new();
        insert_str(&mut tool_part, "type", "tool_call_response");
        tool_part.insert(
            "response".to_string(),
            obj.get("content").cloned().unwrap_or(Value::Null),
        );
        if let Some(id) = obj.get("tool_call_id")
            && !id.is_null()
        {
            tool_part.insert("id".to_string(), id.clone());
        }
        vec![Value::Object(tool_part)]
    } else {
        let mut parts = content_to_parts(obj.get("content"));
        parts.extend(tool_calls_to_parts(obj.get("tool_calls")));
        parts
    };

    let mut out = Map::new();
    out.insert("role".to_string(), role);
    out.insert("parts".to_string(), Value::Array(parts));
    Value::Object(out)
}

/// Formats a single output choice/message per the `OTEL` `GenAI` convention
/// (Python `format_output_message`).
///
/// `OutputMessage`: `{role (required), parts (required), finish_reason (required), name?}`.
#[must_use]
pub fn format_output_message(choice: &Value) -> Value {
    let obj = choice.as_object().cloned().unwrap_or_default();
    let message = obj
        .get("message")
        .filter(|m| is_truthy(m))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut parts = content_to_parts(message.get("content"));
    parts.extend(tool_calls_to_parts(message.get("tool_calls")));

    let mut out = Map::new();
    out.insert(
        "role".to_string(),
        message
            .get("role")
            .cloned()
            .unwrap_or_else(|| Value::String("assistant".to_string())),
    );
    out.insert("parts".to_string(), Value::Array(parts));
    out.insert(
        "finish_reason".to_string(),
        obj.get("finish_reason")
            .cloned()
            .unwrap_or_else(|| Value::String(String::new())),
    );
    Value::Object(out)
}

/// Flattens a Mistral tool definition to the `OTEL` `GenAI` convention schema
/// (Python `format_tool_definition`).
///
/// Mistral format: `{"type": "function", "function": {"name": ..., "description": ..., "parameters": ...}}`
/// OTEL format: `{"type": "function", "name": ..., "description": ..., "parameters": ...}`
///
/// Returns `None` when the `function` member is absent/empty or the name is
/// missing (only functions are supported for now).
#[must_use]
pub fn format_tool_definition(tool: &Value) -> Option<Value> {
    let obj = tool.as_object()?;
    let tool_type = obj
        .get("type")
        .cloned()
        .unwrap_or_else(|| Value::String("function".to_string()));
    let func = obj
        .get("function")
        .filter(|f| is_truthy(f))
        .and_then(Value::as_object)?;
    let name = func.get("name").filter(|n| is_truthy(n))?;
    let mut formatted = Map::new();
    formatted.insert("type".to_string(), tool_type);
    formatted.insert("name".to_string(), name.clone());
    if let Some(description) = func.get("description")
        && !description.is_null()
    {
        formatted.insert("description".to_string(), description.clone());
    }
    if let Some(parameters) = func.get("parameters")
        && !parameters.is_null()
    {
        formatted.insert("parameters".to_string(), parameters.clone());
    }
    Some(Value::Object(formatted))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "formatting tests pin the Python parity rules"
)]
mod tests {
    use serde_json::{Value, json};

    use super::{
        content_to_parts, format_input_message, format_output_message, format_tool_definition,
        tool_calls_to_parts,
    };

    /// `content_to_parts(Some(&v))` as a `Value` for direct `json!` comparison.
    fn c2p(v: &Value) -> Value {
        Value::Array(content_to_parts(Some(v)))
    }

    /// `tool_calls_to_parts(Some(&v))` as a `Value` for direct `json!` comparison.
    fn tcp(v: &Value) -> Value {
        Value::Array(tool_calls_to_parts(Some(v)))
    }

    // -- content_to_parts ------------------------------------------------------

    #[test]
    fn content_none() {
        assert_eq!(content_to_parts(None), Vec::<Value>::new());
        assert_eq!(content_to_parts(Some(&json!(null))), Vec::<Value>::new());
    }

    #[test]
    fn content_string() {
        assert_eq!(
            c2p(&json!("hello")),
            json!([{"type": "text", "content": "hello"}])
        );
    }

    #[test]
    fn content_empty_string() {
        assert_eq!(c2p(&json!("")), json!([{"type": "text", "content": ""}]));
    }

    #[test]
    fn content_empty_list() {
        assert_eq!(content_to_parts(Some(&json!([]))), Vec::<Value>::new());
    }

    #[test]
    fn content_list_of_strings() {
        assert_eq!(
            c2p(&json!(["a", "b"])),
            json!([
                {"type": "text", "content": "a"},
                {"type": "text", "content": "b"}
            ])
        );
    }

    #[test]
    fn content_text_chunk() {
        assert_eq!(
            c2p(&json!([{"type": "text", "text": "hello"}])),
            json!([{"type": "text", "content": "hello"}])
        );
    }

    #[test]
    fn content_text_chunk_missing_text_field() {
        assert_eq!(
            c2p(&json!([{"type": "text"}])),
            json!([{"type": "text", "content": ""}])
        );
    }

    #[test]
    fn content_thinking_chunk_with_sub_chunks() {
        let chunk = json!({
            "type": "thinking",
            "thinking": [
                {"type": "text", "text": "step 1"},
                {"type": "text", "text": "step 2"}
            ]
        });
        assert_eq!(
            c2p(&json!([chunk])),
            json!([{"type": "reasoning", "content": "step 1\nstep 2"}])
        );
    }

    #[test]
    fn content_thinking_chunk_filters_non_text_sub_chunks() {
        let chunk = json!({
            "type": "thinking",
            "thinking": [
                {"type": "text", "text": "kept"},
                {"type": "other", "text": "ignored"},
                "also ignored"
            ]
        });
        assert_eq!(
            c2p(&json!([chunk])),
            json!([{"type": "reasoning", "content": "kept"}])
        );
    }

    #[test]
    fn content_thinking_chunk_fallback_plain_string() {
        let chunk = json!({"type": "thinking", "thinking": "raw thought"});
        assert_eq!(
            c2p(&json!([chunk])),
            json!([{"type": "reasoning", "content": "raw thought"}])
        );
    }

    #[test]
    fn content_thinking_chunk_missing_thinking_field() {
        let chunk = json!({"type": "thinking"});
        assert_eq!(
            c2p(&json!([chunk])),
            json!([{"type": "reasoning", "content": ""}])
        );
    }

    #[test]
    fn content_image_url_chunk_dict() {
        let chunk = json!({"type": "image_url", "image_url": {"url": "https://img.png"}});
        assert_eq!(
            c2p(&json!([chunk])),
            json!([{"type": "uri", "modality": "image", "uri": "https://img.png"}])
        );
    }

    #[test]
    fn content_image_url_chunk_string_fallback() {
        let chunk = json!({"type": "image_url", "image_url": "https://img.png"});
        assert_eq!(
            c2p(&json!([chunk])),
            json!([{"type": "uri", "modality": "image", "uri": "https://img.png"}])
        );
    }

    #[test]
    fn content_image_url_chunk_missing_url() {
        let chunk = json!({"type": "image_url", "image_url": {}});
        assert_eq!(
            c2p(&json!([chunk])),
            json!([{"type": "uri", "modality": "image", "uri": ""}])
        );
    }

    #[test]
    fn content_unknown_chunk_type() {
        let chunk = json!({"type": "audio", "data": "..."});
        assert_eq!(c2p(&json!([chunk])), json!([{"type": "audio"}]));
    }

    #[test]
    fn content_mixed_chunk_types() {
        let parts = c2p(&json!([
            {"type": "text", "text": "look at this"},
            {"type": "image_url", "image_url": {"url": "https://img.png"}},
            "plain string"
        ]));
        assert_eq!(
            parts,
            json!([
                {"type": "text", "content": "look at this"},
                {"type": "uri", "modality": "image", "uri": "https://img.png"},
                {"type": "text", "content": "plain string"}
            ])
        );
    }

    // -- tool_calls_to_parts ---------------------------------------------------

    #[test]
    fn tool_calls_none_and_empty() {
        assert_eq!(tool_calls_to_parts(None), Vec::<Value>::new());
        assert_eq!(tool_calls_to_parts(Some(&json!([]))), Vec::<Value>::new());
    }

    #[test]
    fn tool_calls_full() {
        let tc = json!({
            "id": "call_123",
            "function": {"name": "get_weather", "arguments": "{\"city\": \"Paris\"}"}
        });
        assert_eq!(
            tcp(&json!([tc])),
            json!([{
                "type": "tool_call",
                "name": "get_weather",
                "id": "call_123",
                "arguments": "{\"city\": \"Paris\"}"
            }])
        );
    }

    #[test]
    fn tool_calls_missing_id() {
        let tc = json!({"function": {"name": "f"}});
        assert_eq!(
            tcp(&json!([tc])),
            json!([{"type": "tool_call", "name": "f"}])
        );
    }

    #[test]
    fn tool_calls_missing_arguments() {
        let tc = json!({"id": "1", "function": {"name": "f"}});
        assert_eq!(
            tcp(&json!([tc])),
            json!([{"type": "tool_call", "name": "f", "id": "1"}])
        );
    }

    #[test]
    fn tool_calls_missing_function() {
        let tc = json!({"id": "1"});
        assert_eq!(
            tcp(&json!([tc])),
            json!([{"type": "tool_call", "name": "", "id": "1"}])
        );
    }

    #[test]
    fn tool_calls_function_is_none() {
        let tc = json!({"id": "1", "function": null});
        assert_eq!(
            tcp(&json!([tc])),
            json!([{"type": "tool_call", "name": "", "id": "1"}])
        );
    }

    // -- format_input_message --------------------------------------------------

    #[test]
    fn input_user_message() {
        assert_eq!(
            format_input_message(&json!({"role": "user", "content": "hi"})),
            json!({"role": "user", "parts": [{"type": "text", "content": "hi"}]})
        );
    }

    #[test]
    fn input_system_message() {
        assert_eq!(
            format_input_message(&json!({"role": "system", "content": "be helpful"})),
            json!({"role": "system", "parts": [{"type": "text", "content": "be helpful"}]})
        );
    }

    #[test]
    fn input_assistant_message_with_tool_calls() {
        let msg = json!({
            "role": "assistant",
            "content": "",
            "tool_calls": [{"id": "tc1", "function": {"name": "f", "arguments": "{}"}}]
        });
        let result = format_input_message(&msg);
        assert_eq!(result["role"], json!("assistant"));
        let types: Vec<&str> = result["parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["type"].as_str().unwrap())
            .collect();
        assert_eq!(types, ["text", "tool_call"]);
    }

    #[test]
    fn input_tool_message() {
        let msg = json!({"role": "tool", "content": "22C sunny", "tool_call_id": "tc1"});
        assert_eq!(
            format_input_message(&msg),
            json!({
                "role": "tool",
                "parts": [{"type": "tool_call_response", "response": "22C sunny", "id": "tc1"}]
            })
        );
    }

    #[test]
    fn input_tool_message_without_tool_call_id() {
        let msg = json!({"role": "tool", "content": "result"});
        let result = format_input_message(&msg);
        assert!(result["parts"][0].get("id").is_none());
    }

    #[test]
    fn input_function_result_entry() {
        let msg = json!({
            "type": "function.result",
            "result": "{\"status\": \"ok\"}",
            "tool_call_id": "tc1"
        });
        assert_eq!(
            format_input_message(&msg),
            json!({
                "role": "tool",
                "parts": [{
                    "type": "tool_call_response",
                    "response": "{\"status\": \"ok\"}",
                    "id": "tc1"
                }]
            })
        );
    }

    #[test]
    fn input_function_result_entry_without_tool_call_id() {
        let msg = json!({"type": "function.result", "result": "data"});
        let result = format_input_message(&msg);
        assert!(result["parts"][0].get("id").is_none());
    }

    #[test]
    fn input_missing_role_defaults_to_unknown() {
        assert_eq!(
            format_input_message(&json!({"content": "orphan"})),
            json!({"role": "unknown", "parts": [{"type": "text", "content": "orphan"}]})
        );
    }

    #[test]
    fn input_no_content_no_tool_calls() {
        assert_eq!(
            format_input_message(&json!({"role": "user"})),
            json!({"role": "user", "parts": []})
        );
    }

    // -- format_output_message -------------------------------------------------

    #[test]
    fn output_simple_assistant_response() {
        let choice = json!({
            "message": {"role": "assistant", "content": "hello"},
            "finish_reason": "stop"
        });
        assert_eq!(
            format_output_message(&choice),
            json!({
                "role": "assistant",
                "parts": [{"type": "text", "content": "hello"}],
                "finish_reason": "stop"
            })
        );
    }

    #[test]
    fn output_tool_calls_response() {
        let choice = json!({
            "message": {
                "role": "assistant",
                "content": null,
                "tool_calls": [{"id": "tc1", "function": {"name": "f", "arguments": "{}"}}]
            },
            "finish_reason": "tool_calls"
        });
        let result = format_output_message(&choice);
        assert_eq!(result["finish_reason"], json!("tool_calls"));
        let types: Vec<&str> = result["parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["type"].as_str().unwrap())
            .collect();
        assert_eq!(types, ["tool_call"]);
    }

    #[test]
    fn output_missing_message() {
        assert_eq!(
            format_output_message(&json!({})),
            json!({"role": "assistant", "parts": [], "finish_reason": ""})
        );
    }

    #[test]
    fn output_message_is_none() {
        assert_eq!(
            format_output_message(&json!({"message": null})),
            json!({"role": "assistant", "parts": [], "finish_reason": ""})
        );
    }

    #[test]
    fn output_defaults_role_to_assistant() {
        let choice = json!({"message": {"content": "hi"}, "finish_reason": "stop"});
        assert_eq!(
            format_output_message(&choice),
            json!({
                "role": "assistant",
                "parts": [{"type": "text", "content": "hi"}],
                "finish_reason": "stop"
            })
        );
    }

    // -- format_tool_definition ------------------------------------------------

    #[test]
    fn tool_definition_full() {
        let tool = json!({
            "type": "function",
            "function": {
                "name": "get_weather",
                "description": "Get weather",
                "parameters": {"type": "object", "properties": {}}
            }
        });
        assert_eq!(
            format_tool_definition(&tool),
            Some(json!({
                "type": "function",
                "name": "get_weather",
                "description": "Get weather",
                "parameters": {"type": "object", "properties": {}}
            }))
        );
    }

    #[test]
    fn tool_definition_minimal() {
        let tool = json!({"function": {"name": "f"}});
        assert_eq!(
            format_tool_definition(&tool),
            Some(json!({"type": "function", "name": "f"}))
        );
    }

    #[test]
    fn tool_definition_missing_function_returns_none() {
        assert_eq!(format_tool_definition(&json!({"type": "function"})), None);
    }

    #[test]
    fn tool_definition_empty_function_returns_none() {
        assert_eq!(format_tool_definition(&json!({"function": {}})), None);
    }

    #[test]
    fn tool_definition_missing_name_returns_none() {
        assert_eq!(
            format_tool_definition(&json!({"function": {"description": "no name"}})),
            None
        );
    }

    #[test]
    fn tool_definition_custom_type_preserved() {
        let tool = json!({"type": "custom_tool", "function": {"name": "f"}});
        assert_eq!(
            format_tool_definition(&tool),
            Some(json!({"type": "custom_tool", "name": "f"}))
        );
    }
}
