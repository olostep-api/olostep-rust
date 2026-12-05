//! Exact JSON numbers. serde_json reads a number with a fraction or an
//! exponent as an `f64`, which can round. These helpers read the number
//! token as the API wrote it, so `2.0000000000000001` is not taken for `2`.
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use serde_json::value::RawValue;
use std::{fmt, str::FromStr};

/// The largest integer that the API accepts and returns: 2^53 - 1.
pub(crate) const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
/// The number of decimal digits of `i64::MAX`.
const MAX_I64_DIGITS: i64 = 19;
/// Larger exponents cannot give an `i64` and could overflow the arithmetic.
const MAX_EXPONENT: i64 = 1 << 40;
const SAFE_INTEGER_EXPECTED: &str = "a whole number from -(2^53 - 1) to 2^53 - 1";
const NON_NEGATIVE_EXPECTED: &str = "a whole number from 0 to 2^53 - 1";

/// Returns whether `text` is a JSON number, such as `-1`, `2.50`, or `3e2`.
pub(crate) fn is_json_number(text: &str) -> bool {
    parts(text).is_some()
}

/// A JSON number split into its sign, digits, fraction digits, and exponent.
struct Parts<'a> {
    negative: bool,
    whole: &'a str,
    fraction: &'a str,
    exponent: Option<&'a str>,
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn parts(text: &str) -> Option<Parts<'_>> {
    let (negative, rest) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (mantissa, exponent) = match rest.find(['e', 'E']) {
        Some(i) => (&rest[..i], Some(&rest[i + 1..])),
        None => (rest, None),
    };
    let (whole, fraction) = match mantissa.find('.') {
        Some(i) => (&mantissa[..i], Some(&mantissa[i + 1..])),
        None => (mantissa, None),
    };
    let whole_ok = digits(whole) && (whole == "0" || !whole.starts_with('0'));
    let fraction_ok = fraction.is_none_or(digits);
    let exponent_ok = exponent.is_none_or(|e| digits(e.strip_prefix(['+', '-']).unwrap_or(e)));
    (whole_ok && fraction_ok && exponent_ok).then_some(Parts {
        negative,
        whole,
        fraction: fraction.unwrap_or(""),
        exponent,
    })
}

/// Converts a JSON number with a whole value, such as `3`, `3.0`, `30e-1`,
/// or `3e0`, to an `i64` without rounding. Returns `None` for a fraction,
/// for text that is not a JSON number, and outside the `i64` range.
pub(crate) fn exact_i64(text: &str) -> Option<i64> {
    let parts = parts(text)?;
    let all_digits = format!("{}{}", parts.whole, parts.fraction);
    let digits = all_digits.trim_start_matches('0');
    if digits.is_empty() {
        return Some(0);
    }
    let mut exponent: i64 = match parts.exponent {
        None => 0,
        Some(text) => {
            let value = text.strip_prefix('+').unwrap_or(text);
            match value.parse::<i64>() {
                Ok(value) if value.unsigned_abs() <= MAX_EXPONENT as u64 => value,
                _ => return None,
            }
        }
    };
    let significant = digits.trim_end_matches('0');
    exponent += (digits.len() - significant.len()) as i64 - parts.fraction.len() as i64;
    if exponent < 0 || significant.len() as i64 + exponent > MAX_I64_DIGITS {
        return None;
    }
    let sign = if parts.negative { "-" } else { "" };
    format!("{sign}{significant}{}", "0".repeat(exponent as usize))
        .parse()
        .ok()
}

/// Like [`exact_i64`], and also inside -(2^53 - 1) to 2^53 - 1.
pub(crate) fn safe_i64(text: &str) -> Option<i64> {
    exact_i64(text).filter(|value| value.unsigned_abs() <= MAX_SAFE_INTEGER as u64)
}

/// Reads a required JSON integer exactly, within the safe-integer range.
pub(crate) fn safe_int<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    let raw = Box::<RawValue>::deserialize(d)?;
    safe_i64(raw.get()).ok_or_else(|| D::Error::custom(SAFE_INTEGER_EXPECTED))
}

/// Reads a required JSON integer exactly, from 0 to 2^53 - 1.
pub(crate) fn non_negative_int<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    let raw = Box::<RawValue>::deserialize(d)?;
    safe_i64(raw.get())
        .filter(|value| *value >= 0)
        .ok_or_else(|| D::Error::custom(NON_NEGATIVE_EXPECTED))
}

/// Reads an optional JSON integer exactly. `null` gives `None`.
pub(crate) fn option_safe_int<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    Option::<Box<RawValue>>::deserialize(d)?
        .map(|raw| safe_i64(raw.get()).ok_or_else(|| D::Error::custom(SAFE_INTEGER_EXPECTED)))
        .transpose()
}

/// A JSON number exactly as the API wrote it, such as `2`, `2.0`, or `1.5e3`.
///
/// [`JsonNumber::as_safe_integer`] converts it without rounding.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct JsonNumber(String);

impl JsonNumber {
    /// The number as the API wrote it.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The value as a whole number, when it has no fraction and is inside
    /// -(2^53 - 1) to 2^53 - 1. `2.0` and `2e0` give `Some(2)`, and
    /// `2.0000000000000001` gives `None`.
    pub fn as_safe_integer(&self) -> Option<i64> {
        safe_i64(&self.0)
    }

    /// The value as the nearest `f64`.
    pub fn as_f64(&self) -> f64 {
        self.0.parse().unwrap_or(f64::NAN)
    }
}

impl fmt::Display for JsonNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for JsonNumber {
    type Err = crate::Error;

    fn from_str(text: &str) -> crate::Result<Self> {
        if is_json_number(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(crate::Error::invalid("the text is not a JSON number"))
        }
    }
}

impl<'de> Deserialize<'de> for JsonNumber {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = Box::<RawValue>::deserialize(d)?;
        let text = raw.get();
        if is_json_number(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(D::Error::custom("expected a JSON number"))
        }
    }
}

impl Serialize for JsonNumber {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        RawValue::from_string(self.0.clone())
            .map_err(serde::ser::Error::custom)?
            .serialize(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_i64_reads_every_whole_form_and_refuses_fractions() {
        let whole = [
            ("0", 0),
            ("-0", 0),
            ("0.0", 0),
            ("0e999999999999999999999", 0),
            ("2", 2),
            ("2.0", 2),
            ("2e0", 2),
            ("2E+0", 2),
            ("20e-1", 2),
            ("0.2e1", 2),
            ("-3.000", -3),
            ("1e18", 1_000_000_000_000_000_000),
            ("9223372036854775807", i64::MAX),
            ("-9223372036854775808", i64::MIN),
            ("9007199254740993", 9_007_199_254_740_993),
            ("1.8e12", 1_800_000_000_000),
        ];
        for (text, want) in whole {
            assert_eq!(exact_i64(text), Some(want), "{text}");
        }
        for text in [
            "2.5",
            "2.0000000000000001",
            "1e-1",
            "9223372036854775808",
            "1e19",
            "1e999999999999999999999",
            "1e-999999999999999999999",
            "",
            "abc",
            "01",
            "1.",
            ".5",
            "+1",
            "0x10",
            " 1",
            "1 ",
            "NaN",
            "Infinity",
            "\"1\"",
            "-",
            "1e",
            "1e+",
            "1e-9223372036854775808",
        ] {
            assert_eq!(exact_i64(text), None, "{text:?}");
        }
        assert_eq!(safe_i64("9007199254740991"), Some(MAX_SAFE_INTEGER));
        assert_eq!(safe_i64("-9007199254740991"), Some(-MAX_SAFE_INTEGER));
        assert_eq!(safe_i64("9007199254740992"), None);
        assert_eq!(safe_i64("9.007199254740992e15"), None);
    }

    #[test]
    fn typed_views_also_decode_from_a_json_value() {
        let value = serde_json::json!({"id": "b", "object": "batch", "status": "s", "created": 1,
            "total_urls": 3.0, "completed_urls": 0});
        let batch: crate::Batch = serde_json::from_value(value).unwrap();
        assert_eq!(batch.total_urls, 3);
        let number: JsonNumber = serde_json::from_value(serde_json::json!(2.5)).unwrap();
        assert_eq!(number.as_str(), "2.5");
    }
}
