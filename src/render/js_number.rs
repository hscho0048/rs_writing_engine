//! JavaScript numeric semantics, reproduced exactly.
//!
//! The ink path builders in `ink_path` are a port of the frontend's JS ribbon
//! code, and the parity gate that guards the port compares the SVG `d` strings
//! **byte for byte**. That makes three JS behaviours part of the contract rather
//! than incidental detail:
//!
//! * `Number#toString` — Rust's `{}` is also shortest-round-trip, but it never
//!   switches to exponent form, and it prints `-0` where JS prints `0`.
//! * `Math.round` — ties go toward `+Infinity` (JS), not away from zero (Rust).
//! * `Math.hypot` — V8's builtin is a Kahan-compensated, max-normalized sum, not
//!   `sqrt(a*a + b*b)`; the two disagree in the last ulp, which is enough to move
//!   a coordinate across a 2-decimal rounding boundary.
//!
//! Every function here is pinned against real JS output in
//! `tests/fixtures/ink_path/number_format.json`.

/// `Math.round`: nearest integer, ties toward `+Infinity`.
pub fn js_round(value: f64) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return value;
    }
    if value > 0.0 && value < 0.5 {
        return 0.0;
    }
    if value < 0.0 && value >= -0.5 {
        return -0.0;
    }
    // Exact for |value| < 2^52, which is the only range that reaches here with a
    // fractional part at all.
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// The frontend's shared `round2` (render-core.js): `Math.round(v * 100) / 100`.
pub fn round2(value: f64) -> f64 {
    js_round(value * 100.0) / 100.0
}

/// `Math.hypot(a, b)` as V8 implements it: normalize by the larger magnitude,
/// then Kahan-compensate the sum of squares.
pub fn js_hypot(a: f64, b: f64) -> f64 {
    if a.is_infinite() || b.is_infinite() {
        return f64::INFINITY;
    }
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    let (abs_a, abs_b) = (a.abs(), b.abs());
    let max = if abs_a > abs_b { abs_a } else { abs_b };
    if max == 0.0 {
        return 0.0;
    }

    let mut sum = 0.0_f64;
    let mut compensation = 0.0_f64;
    for abs in [abs_a, abs_b] {
        let n = abs / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}

/// `String(value)` for a Number, per ECMA-262 `Number::toString`.
pub fn js_number_to_string(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_string();
    }
    // Covers -0.0, which JS prints as "0".
    if value == 0.0 {
        return "0".to_string();
    }
    if value < 0.0 {
        return format!("-{}", js_number_to_string(-value));
    }
    if value.is_infinite() {
        return "Infinity".to_string();
    }

    // Rust's `{:e}` yields the same shortest-round-trip digits JS picks, in a
    // form that hands us ECMA's `s` and `n` directly.
    let scientific = format!("{:e}", value);
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("Rust LowerExp always emits an exponent");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    // value == digits * 10^(exponent - (k - 1)) == s * 10^(n - k)  =>  n = exponent + 1
    let n = exponent
        .parse::<i32>()
        .expect("Rust LowerExp always emits an integer exponent")
        + 1;

    if k <= n && n <= 21 {
        let mut out = digits;
        out.push_str(&"0".repeat((n - k) as usize));
        out
    } else if 0 < n && n <= 21 {
        let split = n as usize;
        format!("{}.{}", &digits[..split], &digits[split..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{}", "0".repeat((-n) as usize), digits)
    } else {
        let exp = n - 1;
        let sign = if exp >= 0 { '+' } else { '-' };
        if k == 1 {
            format!("{}e{}{}", digits, sign, exp.abs())
        } else {
            format!("{}.{}e{}{}", &digits[..1], &digits[1..], sign, exp.abs())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_string_matches_js_formatting_rules() {
        assert_eq!(js_number_to_string(0.0), "0");
        assert_eq!(js_number_to_string(-0.0), "0");
        assert_eq!(js_number_to_string(1.0), "1");
        assert_eq!(js_number_to_string(-1.0), "-1");
        assert_eq!(js_number_to_string(100.0), "100");
        assert_eq!(js_number_to_string(0.07), "0.07");
        assert_eq!(js_number_to_string(1.23), "1.23");
        // Exponent thresholds: 1e21 and 1e-7 flip to scientific, their neighbours don't.
        assert_eq!(js_number_to_string(1e21), "1e+21");
        assert_eq!(js_number_to_string(1e20), "100000000000000000000");
        assert_eq!(js_number_to_string(1e-7), "1e-7");
        assert_eq!(js_number_to_string(1e-6), "0.000001");
        assert_eq!(js_number_to_string(1.5e300), "1.5e+300");
        assert_eq!(js_number_to_string(f64::NAN), "NaN");
        assert_eq!(js_number_to_string(f64::INFINITY), "Infinity");
        assert_eq!(js_number_to_string(f64::NEG_INFINITY), "-Infinity");
    }

    #[test]
    fn round_breaks_ties_toward_positive_infinity() {
        assert_eq!(js_round(0.5), 1.0);
        assert_eq!(js_round(-0.5), 0.0);
        assert_eq!(js_round(1.5), 2.0);
        assert_eq!(js_round(-1.5), -1.0);
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        // f64::round would answer 1.0 here; JS answers 0.
        assert_eq!(js_round(0.499_999_999_999_999_94), 0.0);
    }

    #[test]
    fn hypot_uses_the_compensated_builtin() {
        assert_eq!(js_hypot(3.0, 4.0), 5.0);
        assert_eq!(js_hypot(0.0, 0.0), 0.0);
        assert_eq!(js_hypot(-3.0, -4.0), 5.0);
        // Normalization is what keeps this finite instead of overflowing.
        assert!(js_hypot(1e155, 1e155).is_finite());
    }
}
