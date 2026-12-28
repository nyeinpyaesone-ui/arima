//! Shared input-validation helpers.
//!
//! Exact-decimal validation is string based so request validation never accepts
//! floating-point notation or silently rounds money/quantity values.

/// Parse the shape of a fixed-point decimal string.
///
/// Returns the whole and optional fractional parts when the value consists of
/// ASCII digits within the `max_whole`/`max_fraction` bounds. A leading `-` is
/// accepted only when `allow_negative` is true; leading `+`, empty parts, and
/// extra decimal points are always rejected.
fn fixed_decimal_parts(
    value: &str,
    allow_negative: bool,
    max_whole: usize,
    max_fraction: usize,
) -> Option<(&str, Option<&str>)> {
    if value.is_empty() || value.starts_with('+') || (!allow_negative && value.starts_with('-')) {
        return None;
    }
    let raw = value.strip_prefix('-').unwrap_or(value);
    let mut parts = raw.split('.');
    let whole = parts.next().unwrap_or_default();
    let fraction = parts.next();
    if parts.next().is_some()
        || whole.is_empty()
        || whole.len() > max_whole
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fraction.is_some_and(|part| {
            part.is_empty()
                || part.len() > max_fraction
                || !part.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return None;
    }
    Some((whole, fraction))
}

fn has_nonzero_digit(whole: &str, fraction: Option<&str>) -> bool {
    whole.bytes().any(|byte| byte != b'0')
        || fraction.is_some_and(|part| part.bytes().any(|byte| byte != b'0'))
}

/// Validate an unsigned fixed-point decimal string with configurable precision.
///
/// Rejects signs, exponents, empty parts, and values with a fractional part
/// longer than `max_fraction`. When `allow_zero` is false the value must have at
/// least one non-zero digit.
pub(crate) fn valid_unsigned_decimal(
    value: &str,
    max_whole: usize,
    max_fraction: usize,
    allow_zero: bool,
) -> bool {
    let Some((whole, fraction)) = fixed_decimal_parts(value, false, max_whole, max_fraction) else {
        return false;
    };
    allow_zero || has_nonzero_digit(whole, fraction)
}

/// Validate a signed fixed-point decimal string (optional leading `-`, no `+`).
pub(crate) fn valid_signed_decimal(value: &str, allow_negative: bool, allow_zero: bool) -> bool {
    let Some((whole, fraction)) = fixed_decimal_parts(value, allow_negative, 16, 4) else {
        return false;
    };
    allow_zero || has_nonzero_digit(whole, fraction)
}

/// NUMERIC(20, 4) unsigned decimal; `positive` rejects zero.
pub(crate) fn decimal(value: &str, positive: bool) -> bool {
    valid_unsigned_decimal(value, 16, 4, !positive)
}

pub(crate) fn positive_decimal(value: &str) -> bool {
    decimal(value, true)
}

pub(crate) fn nonnegative_decimal(value: &str) -> bool {
    decimal(value, false)
}

fn valid_currency_shape(value: &str) -> bool {
    value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

/// Validate a three-letter ASCII currency code, normalized to uppercase.
pub(crate) fn currency_code(value: &str) -> Option<String> {
    let normalized = value.to_uppercase();
    valid_currency_shape(&normalized).then_some(normalized)
}

/// Uppercase the supplied currency or default to `MMK` without validating its
/// shape. Used where PostgreSQL's currency check constraint owns validation.
pub(crate) fn normalize_currency_or_default(value: Option<&str>) -> String {
    value.unwrap_or("MMK").to_uppercase()
}

pub(crate) fn currency_or_default(value: Option<&str>) -> Option<String> {
    let normalized = normalize_currency_or_default(value);
    valid_currency_shape(&normalized).then_some(normalized)
}

/// Validate non-empty trimmed text up to `max` bytes.
pub(crate) fn valid_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.trim().len() <= max
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positive_and_nonnegative_decimals_have_strict_precision() {
        assert!(positive_decimal("1"));
        assert!(positive_decimal("1250.2500"));
        assert!(positive_decimal("0.0001"));
        assert!(!positive_decimal("0"));
        assert!(!positive_decimal("0.0000"));
        assert!(!positive_decimal("-1.00"));
        assert!(!positive_decimal("+1.00"));
        assert!(!positive_decimal("1e3"));
        assert!(!positive_decimal("1.00000"));
        assert!(!positive_decimal(".25"));
        assert!(!positive_decimal("1."));
        assert!(!positive_decimal("10000000000000000"));

        assert!(nonnegative_decimal("0"));
        assert!(nonnegative_decimal("0.0000"));
        assert!(nonnegative_decimal("0.5"));
        assert!(nonnegative_decimal("9999999999999999"));
        assert!(!nonnegative_decimal(""));
        assert!(!nonnegative_decimal("-1"));
        assert!(!nonnegative_decimal("+1"));
        assert!(!nonnegative_decimal("1.2.3"));
        assert!(!nonnegative_decimal("abc"));
        assert!(!nonnegative_decimal("1e5"));
        assert!(!nonnegative_decimal("1.12345"));
        assert!(!nonnegative_decimal("100000000000000000"));
    }

    #[test]
    fn unsigned_decimal_supports_alternate_precision() {
        assert!(valid_unsigned_decimal(
            "123456789012.12345678",
            12,
            8,
            false
        ));
        assert!(valid_unsigned_decimal(
            "999999999999.99999999",
            12,
            8,
            false
        ));
        assert!(!valid_unsigned_decimal("1234567890123.1", 12, 8, false));
        assert!(!valid_unsigned_decimal(
            "123456789012.123456789",
            12,
            8,
            false
        ));
        assert!(!valid_unsigned_decimal("0", 12, 8, false));
        assert!(valid_unsigned_decimal("0", 12, 8, true));
        assert!(valid_unsigned_decimal("0.00000000", 12, 8, true));
        assert!(!valid_unsigned_decimal("0.00000000", 12, 8, false));
        assert!(valid_unsigned_decimal(
            "000000000012.50000000",
            12,
            8,
            false
        ));
        assert!(!valid_unsigned_decimal("+1", 12, 8, true));
        assert!(!valid_unsigned_decimal("-1", 12, 8, true));
        assert!(!valid_unsigned_decimal("1.", 12, 8, true));
        assert!(!valid_unsigned_decimal(".1", 12, 8, true));
        assert!(!valid_unsigned_decimal(" 1", 12, 8, true));
        assert!(!valid_unsigned_decimal("1 ", 12, 8, true));
    }

    #[test]
    fn signed_decimal_handles_sign_and_zero_policy() {
        assert!(valid_signed_decimal("0", true, true));
        assert!(valid_signed_decimal("0.0000", true, true));
        assert!(valid_signed_decimal("-0", true, true));
        assert!(valid_signed_decimal("-125.50", true, true));
        assert!(valid_signed_decimal("-0.0001", true, false));
        assert!(valid_signed_decimal("125.50", true, false));
        assert!(valid_signed_decimal("9999999999999999.9999", true, true));
        assert!(!valid_signed_decimal("10000000000000000", true, true));
        assert!(!valid_signed_decimal("1.00000", true, true));
        assert!(!valid_signed_decimal("+1.00", true, true));
        assert!(!valid_signed_decimal("-1", false, true));
        assert!(!valid_signed_decimal("-0", true, false));
        assert!(!valid_signed_decimal("0.00", true, false));
        assert!(!valid_signed_decimal("1e3", true, true));
        assert!(!valid_signed_decimal("-", true, true));
        assert!(!valid_signed_decimal("", true, true));
    }

    #[test]
    fn currency_and_text_validation_match_contract() {
        assert_eq!(currency_code("mmk").as_deref(), Some("MMK"));
        assert_eq!(currency_code("USD").as_deref(), Some("USD"));
        assert_eq!(currency_code("US1"), None);
        assert_eq!(currency_code("USDT"), None);
        assert_eq!(currency_code(""), None);
        assert_eq!(normalize_currency_or_default(None), "MMK");
        assert_eq!(normalize_currency_or_default(Some("usd")), "USD");
        assert_eq!(normalize_currency_or_default(Some("bad")), "BAD");
        assert_eq!(currency_or_default(None).as_deref(), Some("MMK"));
        assert_eq!(currency_or_default(Some("usd")).as_deref(), Some("USD"));
        assert_eq!(currency_or_default(Some("")), None);
        assert_eq!(currency_or_default(Some("usdt")), None);
        assert!(valid_text("hello", 5));
        assert!(!valid_text("   ", 5));
        assert!(!valid_text("hello!", 5));
    }
}
