//! `RenderItem::color` -> RGBA, for the notations the app actually stores.
//!
//! CSS has dozens of colour notations and a browser accepts all of them, so a
//! host renderer gets `hsl()`, `color(display-p3 …)` and `rebeccapurple` for
//! free. This one accepts what `render::color` parses (shared with the PDF
//! writer). An unrecognized string falls back to opaque black, which is
//! what `item.color || '#000000'` does on the host side for a missing one.
//!
//! **Alpha combines multiplicatively with `RenderItem::opacity`**, and that is
//! not a choice this module makes: on the host the colour becomes a canvas
//! `fillStyle`/`strokeStyle` (or an SVG `stroke`/`fill`) and `opacity` becomes
//! `globalAlpha` (or an `opacity` attribute), and both surfaces multiply the
//! two. See `alpha_of` at the call site in `super`.

pub use crate::render::color::Rgba;

pub const BLACK: Rgba = (0.0, 0.0, 0.0, 1.0);

/// Parse `#rrggbb`, `#rrggbbaa`, `rgb(r, g, b)`, `rgba(r, g, b, a)` or
/// `oklch()`. Anything else — including `#rgb`, named colours and `hsl()` — is
/// black.
pub fn parse_color(text: &str) -> Rgba {
    crate::render::color::parse(text).unwrap_or(BLACK)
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
