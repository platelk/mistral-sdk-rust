//! Strict JSON-schema helpers for structured outputs: the Rust port of
//! client-python `extra/utils/response_format.py` +
//! `extra/utils/_pydantic_helper.py`.
//!
//! [`strict_json_schema`] recursively sets `additionalProperties: false`
//! on every object schema that does not define it already (the Python
//! `rec_strict_json_schema`), making a generated schema strict.
//! [`response_format_json_schema`] wraps such a strict schema in the
//! `json_schema` response format (the Python
//! `response_format_from_pydantic_model`; in Rust the schema of `T` comes
//! from `schemars::schema_for!(T)`, see [`super::parse`]).
//! [`parse_json_object`] decodes a JSON value into `T`, rejecting
//! non-object values with the Python `pydantic_model_from_json` error
//! message, and [`json_type_name`] names a JSON value's type for it.

use serde::de::Error as _;
use serde_json::Value;

use super::request::ResponseFormat;
use crate::Error;

/// Recursively makes a JSON schema strict: every object schema
/// (`"type": "object"`) that does not define `additionalProperties` already
/// gets `additionalProperties: false`; an existing value (for example the
/// value schema of a `dict` field) is kept. Scalars (string, bool, number,
/// null) are terminal and returned unchanged, arrays recurse into their
/// items, and object values recurse — the Python `rec_strict_json_schema`.
///
/// Unlike the Python helper this cannot fail: a [`Value`] only holds JSON
/// types, so the Python `ValueError` branch for other types is unreachable.
#[must_use]
pub fn strict_json_schema(schema: Value) -> Value {
    match schema {
        Value::Object(mut object) => {
            if object.get("type").and_then(Value::as_str) == Some("object")
                && !object.contains_key("additionalProperties")
            {
                object.insert("additionalProperties".to_owned(), Value::Bool(false));
            }
            for value in object.values_mut() {
                *value = strict_json_schema(std::mem::take(value));
            }
            Value::Object(object)
        }
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(strict_json_schema)
                .collect::<Vec<_>>(),
        ),
        scalar => scalar,
    }
}

/// The JSON type name of a value, as used in the [`parse_json_object`]
/// error message: `"null"`, `"boolean"`, `"number"`, `"string"`, `"array"`
/// or `"object"` (the Python `_json_type_name`; bool before number, like
/// Python's `isinstance` checks).
#[must_use]
pub fn json_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Builds the strict `json_schema` response format from a schema: the
/// Python `response_format_from_pydantic_model` —
/// `{"type":"json_schema","json_schema":{"name","schema","strict":true}}`
/// with [`strict_json_schema`] applied to `schema`.
#[must_use]
pub fn response_format_json_schema(name: impl Into<String>, schema: Value) -> ResponseFormat {
    ResponseFormat::json_schema(name, strict_json_schema(schema))
}

/// Decodes a JSON value into `T`, the Python `pydantic_model_from_json`:
/// a non-object value is rejected with `Expected a JSON object to parse
/// into {model_name}, got a JSON {json_type}` (mapped to [`Error::Decode`]),
/// an object is decoded as `T`.
///
/// # Errors
///
/// [`Error::Decode`] when `value` is not a JSON object, or when it does
/// not decode as `T`.
pub fn parse_json_object<T: serde::de::DeserializeOwned>(
    model_name: &str,
    value: Value,
) -> Result<T, Error> {
    if !value.is_object() {
        return Err(Error::Decode {
            source: serde_json::Error::custom(format!(
                "Expected a JSON object to parse into {model_name}, got a JSON {}",
                json_type_name(&value)
            )),
        });
    }
    serde_json::from_value(value).map_err(|source| Error::Decode { source })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "test code")]
mod tests {
    use serde::Deserialize;
    use serde_json::{Map, json};

    use super::*;

    #[derive(Clone, Debug, PartialEq, Deserialize)]
    struct Student {
        name: String,
        age: i64,
    }

    #[derive(Clone, Debug, PartialEq, Deserialize)]
    struct Explanation {
        explanation: String,
        output: String,
    }

    #[derive(Clone, Debug, PartialEq, Deserialize)]
    struct MathDemonstration {
        steps: Vec<Explanation>,
        final_answer: String,
    }

    fn mathdemo_schema() -> Value {
        json!({
            "$defs": {
                "Explanation": {
                    "properties": {
                        "explanation": {"title": "Explanation", "type": "string"},
                        "output": {"title": "Output", "type": "string"},
                    },
                    "required": ["explanation", "output"],
                    "title": "Explanation",
                    "type": "object",
                }
            },
            "properties": {
                "steps": {
                    "items": {"$ref": "#/$defs/Explanation"},
                    "title": "Steps",
                    "type": "array",
                },
                "final_answer": {"title": "Final Answer", "type": "string"},
            },
            "required": ["steps", "final_answer"],
            "title": "MathDemonstration",
            "type": "object",
        })
    }

    fn mathdemo_strict_schema() -> Value {
        json!({
            "$defs": {
                "Explanation": {
                    "properties": {
                        "explanation": {"title": "Explanation", "type": "string"},
                        "output": {"title": "Output", "type": "string"},
                    },
                    "required": ["explanation", "output"],
                    "title": "Explanation",
                    "type": "object",
                    "additionalProperties": false,
                }
            },
            "properties": {
                "steps": {
                    "items": {"$ref": "#/$defs/Explanation"},
                    "title": "Steps",
                    "type": "array",
                },
                "final_answer": {"title": "Final Answer", "type": "string"},
            },
            "required": ["steps", "final_answer"],
            "title": "MathDemonstration",
            "type": "object",
            "additionalProperties": false,
        })
    }

    #[test]
    fn strict_json_schema_sets_additional_properties_recursively() {
        assert_eq!(
            strict_json_schema(mathdemo_schema()),
            mathdemo_strict_schema()
        );
    }

    #[test]
    fn strict_json_schema_keeps_a_dict_value_schema() {
        // `stock: dict[str, int]` and `items: dict[str, Item]` produce
        // object schemas whose `additionalProperties` is the value schema;
        // it must be kept, not overwritten with `false`.
        let schema = json!({
            "type": "object",
            "properties": {
                "store": {"type": "string"},
                "stock": {"type": "object", "additionalProperties": {"type": "integer"}},
                "items": {"type": "object", "additionalProperties": {"$ref": "#/$defs/Item"}},
            },
            "$defs": {
                "Item": {"type": "object", "properties": {"name": {"type": "string"}}}
            },
        });
        let strict = strict_json_schema(schema);
        assert_eq!(strict.pointer("/additionalProperties"), Some(&json!(false)));
        assert_eq!(
            strict.pointer("/properties/stock/additionalProperties"),
            Some(&json!({"type": "integer"}))
        );
        assert_eq!(
            strict.pointer("/properties/items/additionalProperties"),
            Some(&json!({"$ref": "#/$defs/Item"}))
        );
        assert_eq!(
            strict.pointer("/$defs/Item/additionalProperties"),
            Some(&json!(false))
        );
    }

    #[test]
    fn strict_json_schema_keeps_numeric_constraint_keywords() {
        // Regression port of issue #300: numeric constraint keywords
        // (minItems, maxItems, minimum, maximum, multipleOf, ...) are
        // terminal scalars and must be preserved, not recursed into.
        let schema = json!({
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "items": {"type": "integer"},
                    "minItems": 1,
                    "maxItems": 10,
                },
                "name": {"type": "string", "minLength": 1, "maxLength": 100},
                "count": {
                    "type": "number",
                    "minimum": 0,
                    "maximum": 1000,
                    "multipleOf": 0.5,
                },
            },
            "required": ["items", "name"],
        });
        let strict = strict_json_schema(schema.clone());
        assert_eq!(strict.pointer("/additionalProperties"), Some(&json!(false)));
        assert_eq!(
            strict.pointer("/properties/items/minItems"),
            Some(&json!(1))
        );
        assert_eq!(
            strict.pointer("/properties/items/maxItems"),
            Some(&json!(10))
        );
        assert_eq!(
            strict.pointer("/properties/name/minLength"),
            Some(&json!(1))
        );
        assert_eq!(
            strict.pointer("/properties/count/multipleOf"),
            Some(&json!(0.5))
        );
        // Non-object schemas are untouched apart from recursion.
        assert_eq!(
            strict.pointer("/properties/items/items"),
            Some(&json!({"type": "integer"}))
        );
    }

    #[test]
    fn strict_json_schema_leaves_scalars_and_non_object_schemas_alone() {
        assert_eq!(strict_json_schema(json!("string")), json!("string"));
        assert_eq!(strict_json_schema(json!(42)), json!(42));
        assert_eq!(strict_json_schema(json!(true)), json!(true));
        assert_eq!(strict_json_schema(Value::Null), Value::Null);
        assert_eq!(
            strict_json_schema(json!({"type": "string", "minLength": 1})),
            json!({"type": "string", "minLength": 1})
        );
        assert_eq!(
            strict_json_schema(json!([{"type": "object"}, {"type": "string"}])),
            json!([{"type": "object", "additionalProperties": false}, {"type": "string"}])
        );
    }

    #[test]
    fn response_format_json_schema_wraps_the_strict_schema() {
        let format = response_format_json_schema("MathDemonstration", mathdemo_schema());
        let serialized = serde_json::to_value(&format).unwrap();
        assert_eq!(
            serialized,
            json!({
                "type": "json_schema",
                "json_schema": {
                    "name": "MathDemonstration",
                    "strict": true,
                    "schema": mathdemo_strict_schema(),
                }
            })
        );
    }

    #[test]
    fn parse_json_object_decodes_objects() {
        let student: Student = parse_json_object(
            "Student",
            json!({"name": "Jean Dupont", "age": 25, "extra_field": "extra_value"}),
        )
        .unwrap();
        assert_eq!(
            student,
            Student {
                name: "Jean Dupont".to_owned(),
                age: 25,
            }
        );
        let demo: MathDemonstration = parse_json_object(
            "MathDemonstration",
            json!({
                "final_answer": "x = -4",
                "steps": [{"explanation": "Start", "output": "8x + 7 = -23"}],
            }),
        )
        .unwrap();
        assert_eq!(demo.final_answer, "x = -4");
        assert_eq!(demo.steps.len(), 1);
    }

    #[test]
    fn parse_json_object_rejects_non_objects_with_the_python_message() {
        for (value, type_name) in [
            (json!([1, 2]), "array"),
            (json!("text"), "string"),
            (json!(42), "number"),
            (json!(true), "boolean"),
            (Value::Null, "null"),
        ] {
            let err = parse_json_object::<Student>("Student", value).unwrap_err();
            let Error::Decode { source } = err else {
                panic!("expected Decode, got {err:?}");
            };
            assert_eq!(
                source.to_string(),
                format!("Expected a JSON object to parse into Student, got a JSON {type_name}")
            );
        }
    }

    #[test]
    fn parse_json_object_maps_missing_fields_to_decode() {
        let err =
            parse_json_object::<Student>("Student", json!({"name": "Jean Dupont"})).unwrap_err();
        assert!(matches!(err, Error::Decode { .. }));
    }

    #[test]
    fn json_type_name_names_every_json_type() {
        assert_eq!(json_type_name(&Value::Null), "null");
        assert_eq!(json_type_name(&json!(false)), "boolean");
        assert_eq!(json_type_name(&json!(1.5)), "number");
        assert_eq!(json_type_name(&json!("s")), "string");
        assert_eq!(json_type_name(&json!([])), "array");
        assert_eq!(json_type_name(&json!({})), "object");
    }

    #[test]
    fn strict_json_schema_does_not_touch_a_map_of_values() {
        // `Map` values recurse even when the object itself is not
        // `"type": "object"` (e.g. a schema fragment keyed by field name).
        let schema = json!({
            "properties": {
                "nested": {"type": "object", "properties": {"leaf": {"type": "string"}}}
            }
        });
        let strict = strict_json_schema(schema);
        assert_eq!(
            strict.pointer("/properties/nested/additionalProperties"),
            Some(&json!(false))
        );
        assert!(strict.get("additionalProperties").is_none());
        let _: &Map<String, Value> = strict.as_object().unwrap();
    }
}
