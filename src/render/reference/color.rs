//! `RenderItem::color` -> RGBA, for the notations the app actually stores.
//!
//! CSS has dozens of colour notations and a browser accepts all of them, so a
//! host renderer gets `hsl()`, `color(display-p3 …)` and `rebeccapurple` for
//! free. This one accepts four — `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` —
//! because those are what the engine's tool defaults and the host's colour
//! pickers produce. An unrecognized string falls back to opaque black, which is
//! what `item.color || '#000000'` does on the host side for a missing one.
//!
//! **Alpha combines multiplicatively with `RenderItem::opacity`**, and that is
//! not a choice this module makes: on the host the colour becomes a canvas
//! `fillStyle`/`strokeStyle` (or an SVG `stroke`/`fill`) and `opacity` becomes
//! `globalAlpha` (or an `opacity` attribute), and both surfaces multiply the
//! two. See `alpha_of` at the call site in `super`.

/// Straight (unpremultiplied) RGBA, each channel in 0..=1.
pub type Rgba = (f32, f32, f32, f32);

pub const BLACK: Rgba = (0.0, 0.0, 0.0, 1.0);

/// Parse `#rrggbb`, `#rrggbbaa`, `rgb(r, g, b)` or `rgba(r, g, b, a)`.
/// Anything else — including `#rgb`, named colours and `hsl()` — is black.
pub fn parse_color(text: &str) -> Rgba {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        return parse_hex(hex).unwrap_or(BLACK);
    }
    let lowered = text.to_ascii_lowercase();
    for prefix in ["rgba", "rgb"] {
        if let Some(rest) = lowered.strip_prefix(prefix) {
            if let Some(inner) = rest.trim_start().strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
                return parse_rgb_function(inner).unwrap_or(BLACK);
            }
        }
    }
    BLACK
}

fn parse_hex(hex: &str) -> Option<Rgba> {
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

/// The comma- or space-separated body of `rgb()`/`rgba()`. Channels are 0..255
/// (or a percentage), alpha is 0..1 (or a percentage) — the CSS rules, minus the
/// `/` alpha separator, which no producer here emits.
fn parse_rgb_function(inner: &str) -> Option<Rgba> {
    let parts: Vec<&str> = inner
        .split([',', ' ', '\t'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != 3 && parts.len() != 4 {
        return None;
    }
    let channel = |part: &str, full: f32| -> Option<f32> {
        Some(match part.strip_suffix('%') {
            Some(percent) => percent.trim().parse::<f32>().ok()? / 100.0,
            None => part.parse::<f32>().ok()? / full,
        }
        .clamp(0.0, 1.0))
    };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_digit_hex_is_opaque() {
        assert_eq!(parse_color("#1D3F8F"), (29.0 / 255.0, 63.0 / 255.0, 143.0 / 255.0, 1.0));
        assert_eq!(parse_color("#000000"), BLACK);
    }

    #[test]
    fn eight_digit_hex_carries_alpha() {
        let (_, _, _, alpha) = parse_color("#FFF17680");
        assert_eq!(alpha, 128.0 / 255.0);
    }

    #[test]
    fn rgb_and_rgba_functions_parse() {
        assert_eq!(parse_color("rgb(255, 0, 0)"), (1.0, 0.0, 0.0, 1.0));
        assert_eq!(parse_color("rgba(0, 0, 255, 0.5)"), (0.0, 0.0, 1.0, 0.5));
        assert_eq!(parse_color("RGB(100%, 0%, 0%)"), (1.0, 0.0, 0.0, 1.0));
    }

    // Anything outside the four supported notations renders as the host's own
    // fallback for a missing colour rather than as an invisible stroke.
    #[test]
    fn unsupported_notations_fall_back_to_black() {
        for text in ["", "#fff", "hsl(0 100% 50%)", "rebeccapurple", "#gggggg"] {
            assert_eq!(parse_color(text), BLACK, "{text}");
        }
    }
}
