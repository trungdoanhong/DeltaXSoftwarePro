//! Numbers and values as GScript sees them.
//!
//! Inside the language every value is text: `3`, `1.5`, `true`, `Ok`, `10,20,-300`. This
//! module converts between that text and the typed [`VarValue`]s of the variable store, and
//! formats numbers the way programs have always seen them.

use deltax_contract::{Point2, Point3, VarValue};

/// Parse a number as the language reads it: decimal, optional sign and exponent, surrounding
/// spaces ignored. `inf`/`nan` read as non-finite numbers; anything else is not a number.
pub fn parse_number(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let unsigned = trimmed
        .strip_prefix('+')
        .or_else(|| trimmed.strip_prefix('-'))
        .unwrap_or(trimmed);
    if unsigned.eq_ignore_ascii_case("inf") {
        return Some(if trimmed.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        });
    }
    if unsigned.eq_ignore_ascii_case("nan") {
        return Some(f64::NAN);
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E'))
    {
        return None;
    }
    match trimmed.parse::<f64>() {
        Ok(value) if value.is_finite() => Some(value),
        _ => None,
    }
}

/// A finite number or the standard error text naming what needed it.
pub fn finite_number(value: &str, context: &str) -> Result<f64, String> {
    match parse_number(value) {
        Some(number) if number.is_finite() => Ok(number),
        _ => Err(format!(
            "{context} requires a finite number; received '{}'.",
            value.trim()
        )),
    }
}

/// An integer inside a range or the standard error text.
pub fn bounded_integer(
    value: f64,
    minimum: i64,
    maximum: i64,
    context: &str,
) -> Result<i64, String> {
    if !value.is_finite()
        || value.trunc() != value
        || value < minimum as f64
        || value > maximum as f64
    {
        return Err(format!(
            "{context} requires an integer from {minimum} to {maximum}."
        ));
    }
    Ok(value as i64)
}

/// `true`/`false` count as 1/0 in conditions.
pub fn condition_number(value: &str) -> &str {
    let trimmed = value.trim();
    if trimmed.eq_ignore_ascii_case("true") {
        "1"
    } else if trimmed.eq_ignore_ascii_case("false") {
        "0"
    } else {
        value
    }
}

/// Format like C's `%.<precision>g`.
pub fn format_g(value: f64, precision: usize) -> String {
    if value.is_nan() {
        return "nan".to_string();
    }
    if value.is_infinite() {
        return if value < 0.0 { "-inf" } else { "inf" }.to_string();
    }
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.to_string();
    }
    let precision = precision.max(1);
    let scientific = format!("{:.*e}", precision - 1, value);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if exponent < -4 || exponent >= precision as i32 {
        let mantissa = strip_trailing_zeros(mantissa);
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{mantissa}e{sign}{:02}", exponent.abs())
    } else {
        let decimals = (precision as i32 - 1 - exponent).max(0) as usize;
        strip_trailing_zeros(&format!("{value:.decimals$}")).to_string()
    }
}

fn strip_trailing_zeros(text: &str) -> &str {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text
    }
}

/// Result of an expression: 12 significant digits.
pub fn format_number(value: f64) -> String {
    format_g(value, 12)
}

/// Result of a math function or a loop counter: single precision, 6 significant digits.
pub fn format_single(value: f32) -> String {
    format_g(value as f64, 6)
}

/// A stored number as text: the shortest text that reads back as the same number.
pub fn number_text(value: f64) -> String {
    if value.is_finite() {
        if value == value.trunc() && value.abs() < 1e15 {
            format!("{}", value as i64)
        } else {
            format!("{value}")
        }
    } else {
        format_g(value, 12)
    }
}

/// A number written into a device command by `[expression]`: rounded to 3 decimals, without
/// trailing zeros, never in exponent notation, and `0` rather than `-0`. Firmware reads plain
/// decimals, and floating-point noise such as `-6.6e-15` from `sin`/`cos` becomes `0`.
pub fn device_number(value: f64) -> String {
    let text = format!("{value:.3}");
    let text = strip_trailing_zeros(&text);
    if text == "-0" {
        "0".to_string()
    } else {
        text.to_string()
    }
}

/// `x,y` or `x,y,z` (optionally in parentheses): a point written as text.
pub fn parse_point(text: &str) -> Option<VarValue> {
    let trimmed = text.trim();
    let inner = match trimmed.strip_prefix('(') {
        Some(rest) => rest.strip_suffix(')')?,
        None => trimmed,
    };
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    if parts.len() != 2 && parts.len() != 3 {
        return None;
    }
    let mut numbers = [0.0f64; 3];
    for (slot, part) in numbers.iter_mut().zip(&parts) {
        if !is_plain_decimal(part) {
            return None;
        }
        *slot = part.parse::<f64>().ok()?;
    }
    Some(if parts.len() == 2 {
        VarValue::Point2(Point2 {
            x: numbers[0],
            y: numbers[1],
        })
    } else {
        VarValue::Point3(Point3::at(numbers[0], numbers[1], numbers[2]))
    })
}

fn is_plain_decimal(text: &str) -> bool {
    let unsigned = text
        .strip_prefix('-')
        .or_else(|| text.strip_prefix('+'))
        .unwrap_or(text);
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, "0"));
    !whole.is_empty()
        && whole.chars().all(|c| c.is_ascii_digit())
        && !fraction.is_empty()
        && fraction.chars().all(|c| c.is_ascii_digit())
}

/// The value a script stores when an expression produced `text`.
pub fn from_result(text: &str) -> VarValue {
    if let Some(point) = parse_point(text) {
        return point;
    }
    match parse_number(text) {
        Some(number) if number.is_finite() => VarValue::Number(number),
        _ => VarValue::Text(text.to_string()),
    }
}

/// The value a script stores for a quoted literal: text, unless it spells a point.
pub fn from_literal(text: &str) -> VarValue {
    parse_point(text).unwrap_or_else(|| VarValue::Text(text.to_string()))
}

/// A stored value as the text a script reads.
pub fn to_text(value: &VarValue) -> String {
    match value {
        VarValue::Null => String::new(),
        VarValue::Number(number) => number_text(*number),
        VarValue::Text(text) => text.clone(),
        VarValue::Bool(flag) => flag.to_string(),
        VarValue::Point2(Point2 { x, y }) => format!("{},{}", number_text(*x), number_text(*y)),
        VarValue::Point3(Point3 { x, y, z, .. }) => format!(
            "{},{},{}",
            number_text(*x),
            number_text(*y),
            number_text(*z)
        ),
        VarValue::Matrix(rows) => rows
            .iter()
            .flatten()
            .map(|n| number_text(*n))
            .collect::<Vec<_>>()
            .join(","),
        VarValue::List(_) | VarValue::Map(_) => String::new(),
    }
}

/// Follow a dotted path (`2.X`, `Count`) into a stored value.
pub fn navigate(value: &VarValue, path: &str) -> Option<VarValue> {
    if path.is_empty() {
        return Some(value.clone());
    }
    let (head, rest) = path.split_once('.').unwrap_or((path, ""));
    match value {
        VarValue::Map(map) => {
            let child = map.get(head).or_else(|| {
                map.iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(head))
                    .map(|(_, v)| v)
            })?;
            navigate(child, rest)
        }
        VarValue::List(items) => {
            if head.eq_ignore_ascii_case("count") && rest.is_empty() {
                return Some(VarValue::Number(items.len() as f64));
            }
            let index: usize = head.parse().ok()?;
            navigate(items.get(index)?, rest)
        }
        VarValue::Point2(Point2 { x, y }) if rest.is_empty() => {
            match head.to_ascii_uppercase().as_str() {
                "X" => Some(VarValue::Number(*x)),
                "Y" => Some(VarValue::Number(*y)),
                "Z" => Some(VarValue::Number(0.0)),
                _ => None,
            }
        }
        VarValue::Point3(point @ Point3 { x, y, z, .. }) if rest.is_empty() => {
            match head.to_ascii_uppercase().as_str() {
                "X" => Some(VarValue::Number(*x)),
                "Y" => Some(VarValue::Number(*y)),
                "Z" => Some(VarValue::Number(*z)),
                "W" => point.w.map(VarValue::Number),
                "U" => point.u.map(VarValue::Number),
                "V" => point.v.map(VarValue::Number),
                _ => None,
            }
        }
        VarValue::Matrix(rows) => {
            let row: usize = head.parse().ok()?;
            let row = rows.get(row)?;
            if rest.is_empty() {
                return Some(VarValue::List(
                    row.iter().map(|n| VarValue::Number(*n)).collect(),
                ));
            }
            let column: usize = rest.parse().ok()?;
            row.get(column).map(|n| VarValue::Number(*n))
        }
        _ => None,
    }
}

/// A three-component vector from a stored value, as `MOVE` and `SYNC` need it.
pub fn to_vector(value: &VarValue) -> Option<[f64; 3]> {
    match value {
        VarValue::Point3(Point3 { x, y, z, .. }) => Some([*x, *y, *z]),
        VarValue::Point2(Point2 { x, y }) => Some([*x, *y, 0.0]),
        VarValue::Text(text) => parse_vector_text(text),
        VarValue::List(items) if items.len() >= 3 => {
            let mut out = [0.0; 3];
            for (slot, item) in out.iter_mut().zip(items) {
                *slot = match item {
                    VarValue::Number(n) => *n,
                    VarValue::Text(t) => parse_number(t)?,
                    _ => return None,
                };
            }
            Some(out)
        }
        _ => None,
    }
}

/// `(x, y, z)` or `x y z` written as text.
pub fn parse_vector_text(text: &str) -> Option<[f64; 3]> {
    let trimmed = text.trim();
    let inner = if trimmed.starts_with('(') && trimmed.ends_with(')') && trimmed.len() >= 2 {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    let mut parts = inner
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|p| !p.is_empty());
    let x = parse_number(parts.next()?)?;
    let y = parse_number(parts.next()?)?;
    let z = parse_number(parts.next()?)?;
    Some([x, y, z])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_numbers_are_short_plain_decimals() {
        let rows = [
            (-6.613083e-15, "0"),
            (12.34567, "12.346"),
            (-0.0004, "0"),
            (-0.0005001, "-0.001"),
            (1e-20, "0"),
            (-0.0, "0"),
            (40.0, "40"),
            (-300.5, "-300.5"),
            (1e20, "100000000000000000000"),
        ];
        for (value, text) in rows {
            assert_eq!(device_number(value), text, "{value:e}");
        }
    }

    #[test]
    fn formats_like_printf_g() {
        assert_eq!(format_number(3.0), "3");
        assert_eq!(format_number(0.25), "0.25");
        assert_eq!(format_number(1.0 / 3.0), "0.333333333333");
        assert_eq!(format_number(1e20), "1e+20");
        assert_eq!(format_number(1.5e-7), "1.5e-07");
        assert_eq!(format_number(-0.0001), "-0.0001");
        assert_eq!(format_number(123456789012.0), "123456789012");
        assert_eq!(format_number(1234567890123.0), "1.23456789012e+12");
        assert_eq!(format_single(0.1), "0.1");
        assert_eq!(format_single(1234567.0), "1.23457e+06");
        assert_eq!(format_single(-300.0), "-300");
    }

    #[test]
    fn reads_numbers_like_the_language() {
        assert_eq!(parse_number(" 1.50 "), Some(1.5));
        assert_eq!(parse_number("1e3"), Some(1000.0));
        assert_eq!(parse_number("+.5"), Some(0.5));
        assert_eq!(parse_number("abc"), None);
        assert_eq!(parse_number("0x10"), None);
        assert_eq!(parse_number("1e999"), None);
        assert!(parse_number("inf").is_some_and(|n| n.is_infinite()));
        assert!(finite_number("nan", "IF condition").is_err());
        assert_eq!(condition_number("TRUE"), "1");
    }

    #[test]
    fn a_point_taught_on_an_arm_keeps_its_tool_turn() {
        let point = VarValue::Point3(Point3 {
            w: Some(180.0),
            u: Some(0.0),
            v: Some(-90.0),
            ..Point3::at(1.0, 2.0, 3.0)
        });
        assert_eq!(navigate(&point, "W"), Some(VarValue::Number(180.0)));
        assert_eq!(navigate(&point, "v"), Some(VarValue::Number(-90.0)));
        // A point without one has none; its text is its X Y Z either way.
        assert_eq!(
            navigate(&VarValue::Point3(Point3::at(1.0, 2.0, 3.0)), "W"),
            None
        );
        assert_eq!(to_text(&point), "1,2,3");
    }

    #[test]
    fn stores_typed_values() {
        assert_eq!(from_result("1.50"), VarValue::Number(1.5));
        assert_eq!(from_result("Ok"), VarValue::Text("Ok".into()));
        assert_eq!(
            from_result("(2,3,-300)"),
            VarValue::Point3(Point3::at(2.0, 3.0, -300.0))
        );
        assert_eq!(from_literal("007"), VarValue::Text("007".into()));
        assert_eq!(
            from_literal("1,0,0,1,10,20"),
            VarValue::Text("1,0,0,1,10,20".into())
        );
        assert_eq!(to_text(&VarValue::Number(42.0)), "42");
        assert_eq!(to_text(&VarValue::Number(0.1)), "0.1");
        assert_eq!(to_text(&VarValue::Bool(true)), "true");
        assert_eq!(
            to_text(&VarValue::Point2(Point2 { x: 1.0, y: 2.5 })),
            "1,2.5".to_string()
        );
    }
}
