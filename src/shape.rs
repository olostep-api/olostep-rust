//! Readers for nested response objects. Serde's derived structs also accept
//! a JSON array in field order; the API never sends one, so these readers
//! require a JSON object. They read the raw JSON text, so exact numbers stay
//! exact.
use serde::{Deserialize, Deserializer, de::DeserializeOwned, de::Error as _};
use serde_json::value::RawValue;

fn parse<T: DeserializeOwned, E: serde::de::Error>(raw: &RawValue) -> Result<T, E> {
    if !raw.get().trim_start().starts_with('{') {
        return Err(E::custom("expected a JSON object"));
    }
    serde_json::from_str(raw.get()).map_err(E::custom)
}

/// A required nested object.
pub(crate) fn object<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<T, D::Error> {
    parse(&Box::<RawValue>::deserialize(d)?)
}

/// An optional nested object. `null` gives `None`.
pub(crate) fn option_object<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Option::<Box<RawValue>>::deserialize(d)?
        .map(|raw| parse(&raw))
        .transpose()
}

/// A list of objects.
pub(crate) fn objects<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    Vec::<Box<RawValue>>::deserialize(d)?
        .iter()
        .map(|raw| parse(raw))
        .collect()
}

/// An optional list of objects. `null` gives `None`.
pub(crate) fn option_objects<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    d: D,
) -> Result<Option<Vec<T>>, D::Error> {
    Option::<Vec<Box<RawValue>>>::deserialize(d)?
        .map(|list| list.iter().map(|raw| parse(raw)).collect())
        .transpose()
}

/// A list of objects where `null` means an empty list, as an absent field does.
pub(crate) fn objects_or_null<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    Ok(option_objects(d)?.unwrap_or_default())
}

/// A list where `null` means an empty list, as an absent field does.
pub(crate) fn list_or_null<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default())
}

/// A boolean that the specification fixes to `true`. It can be absent, but
/// when it is present, `false` and `null` are errors.
pub(crate) fn true_if_present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    match Option::<bool>::deserialize(d)? {
        Some(true) => Ok(Some(true)),
        _ => Err(D::Error::custom("expected true")),
    }
}
