//! The tri-state for wire fields that distinguish JSON `null` from absent.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A wire field that distinguishes JSON `null` from a missing field:
/// `Absent` when the field was omitted (the serde default), `Null` when it
/// was JSON `null`, `Value` when it carried a value.
///
/// Serialising `Null` writes `null`; serialising `Absent` on its own (without
/// `skip_serializing_if`) also writes `null`, so a bare `Absent` round-trips
/// as `null` rather than vanishing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Nullable<T> {
    /// The field was absent.
    #[default]
    Absent,
    /// The field was JSON `null`.
    Null,
    /// The field carried a value.
    Value(T),
}

impl<T> Nullable<T> {
    /// Whether this is [`Nullable::Absent`], for
    /// `skip_serializing_if = "Nullable::is_absent"`.
    #[must_use]
    pub fn is_absent(&self) -> bool {
        matches!(self, Nullable::Absent)
    }
}

impl<T: Serialize> Serialize for Nullable<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Nullable::Absent | Nullable::Null => serializer.serialize_none(),
            Nullable::Value(value) => value.serialize(serializer),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Nullable<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // A missing field never reaches this impl when the field carries
        // `#[serde(default)]` (it becomes `Absent`); JSON `null` deserialises
        // as `None` here and maps to `Null`.
        Ok(match Option::<T>::deserialize(deserializer)? {
            Some(value) => Nullable::Value(value),
            None => Nullable::Null,
        })
    }
}
