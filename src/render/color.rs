//! Stored colour strings -> straight sRGB, for every consumer that paints them
//! (the reference renderer and the PDF writer). The notations are the ones the
//! app actually stores: `#rrggbb`, `#rrggbbaa`, `rgb()`/`rgba()` (tool defaults
//! and colour pickers) and `oklch()` (the stock pen palette).

/// Straight (unpremultiplied) RGBA, each channel in 0..=1.
pub type Rgba = (f32, f32, f32, f32);

/// `None` for anything else — `#rgb`, named colours and `hsl()` included.
pub(crate) fn parse(text: &str) -> Option<Rgba> {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        return parse_hex(hex);
    }
    let lowered = text.to_ascii_lowercase();
    if let Some(inner) = function_body(&lowered, "oklch") {
        return parse_oklch(inner);
    }
    let inner = function_body(&lowered, "rgba").or_else(|| function_body(&lowered, "rgb"))?;
    parse_rgb_function(inner)
}

fn function_body<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.strip_prefix(name)?.trim_start().strip_prefix('(')?.strip_suffix(')')
}

fn parse_hex(hex: &str) -> Option<Rgba> {
    // `len()` counts bytes, and `get` refuses to split a multibyte char: the
    // colour comes from untrusted document JSON.
    if hex.len() != 6 && hex.len() != 8 {
        return None;
    }
    let byte = |index: usize| u8::from_str_radix(hex.get(index..index + 2)?, 16).ok();
    Some((
        byte(0)? as f32 / 255.0,
        byte(2)? as f32 / 255.0,
        byte(4)? as f32 / 255.0,
        if hex.len() == 8 {
            byte(6)? as f32 / 255.0
        } else {
            1.0
        },
    ))
}

/// A number, or a percentage of `full_percent`, divided by `full`.
fn component(part: &str, full: f32, full_percent: f32) -> Option<f32> {
    let value = match part.strip_suffix('%') {
        Some(percent) => percent.trim().parse::<f32>().ok()? / 100.0 * full_percent,
        None => part.parse::<f32>().ok()?,
    };
    value.is_finite().then(|| value / full)
}

/// The comma- or space-separated body of `rgb()`/`rgba()`. Channels are 0..255
/// (or a percentage), alpha is 0..1 (or a percentage) — the CSS rules, minus the
/// `/` alpha separator, which no producer here emits.
fn parse_rgb_function(inner: &str) -> Option<Rgba> {
    let parts: Vec<&str> = inner
        .split([',', ' ', '\t'])
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != 3 && parts.len() != 4 {
        return None;
    }
    let channel =
        |part: &str, full: f32| component(part, full, full).map(|value| value.clamp(0.0, 1.0));
    Some((
        channel(parts[0], 255.0)?,
        channel(parts[1], 255.0)?,
        channel(parts[2], 255.0)?,
        match parts.get(3) {
            Some(part) => channel(part, 1.0)?,
            None => 1.0,
        },
    ))
}

/// `oklch(L C H)` or `oklch(L C H / A)`. L is 0..1 (or %), C a number (100% =
/// 0.4), H degrees. Out-of-gamut channels clamp to sRGB.
fn parse_oklch(inner: &str) -> Option<Rgba> {
    let parts: Vec<&str> = inner
        .split([' ', '\t', '/', ','])
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != 3 && parts.len() != 4 {
        return None;
    }
    let lightness = component(parts[0], 1.0, 1.0)?;
    let chroma = component(parts[1], 1.0, 0.4)?;
    let hue = component(parts[2].trim_end_matches("deg"), 1.0, 360.0)?.to_radians();
    let alpha = match parts.get(3) {
        Some(part) => component(part, 1.0, 1.0)?.clamp(0.0, 1.0),
        None => 1.0,
    };
    let (a, b) = (chroma * hue.cos(), chroma * hue.sin());
    let cube = |value: f32| value * value * value;
    let l = cube(lightness + 0.396_337_78 * a + 0.215_803_76 * b);
    let m = cube(lightness - 0.105_561_346 * a - 0.063_854_17 * b);
    let s = cube(lightness - 0.089_484_18 * a - 1.291_485_5 * b);
    let encode = |linear: f32| {
        let linear = linear.clamp(0.0, 1.0);
        if linear <= 0.003_130_8 {
            12.92 * linear
        } else {
            1.055 * linear.powf(1.0 / 2.4) - 0.055
        }
    };
    Some((
        encode(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s),
        encode(-1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s),
        encode(-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s),
        alpha,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklch_palette_swatches_are_not_black() {
        // The stock pen palette's red and blue, against their CSS sRGB values.
        for (text, expected) in [
            ("oklch(0.78 0.14 25)", (255.0, 145.0, 137.0)),
            ("oklch(0.78 0.14 240)", (85.0, 194.0, 255.0)),
            ("oklch(1 0 0)", (255.0, 255.0, 255.0)),
            ("oklch(0% 0 0 / 50%)", (0.0, 0.0, 0.0)),
        ] {
            let (r, g, b, _) = parse(text).expect(text);
            for (got, want) in [(r, expected.0), (g, expected.1), (b, expected.2)] {
                assert!((got * 255.0 - want).abs() <= 3.0, "{text}: {r} {g} {b}");
            }
        }
        assert_eq!(parse("oklch(0.5 0.1 90 / 0.25)").unwrap().3, 0.25);
    }
}
