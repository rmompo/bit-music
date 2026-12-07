//! Colors used to tell samples (and therefore the patterns that use them)
//! apart everywhere in the UI.

use eframe::egui::Color32;

/// The app's own small, fixed set of colors — used both to auto-assign a
/// sample's color by position ([`sample_color`]) and as the *basic* color
/// picker's choices (`panels::editable_color_row`): a deliberately small,
/// curated list rather than a full HSV/hex picker.
pub const SAMPLE_COLORS: [Color32; 8] = [
    Color32::from_rgb(86, 156, 214),  // blue
    Color32::from_rgb(220, 140, 70),  // orange
    Color32::from_rgb(110, 190, 120), // green
    Color32::from_rgb(200, 100, 160), // pink
    Color32::from_rgb(170, 140, 220), // purple
    Color32::from_rgb(210, 190, 80),  // yellow
    Color32::from_rgb(80, 190, 190),  // teal
    Color32::from_rgb(200, 100, 100), // red
];

/// The color of the `index`-th sample (cycles if there are more than 8).
pub fn sample_color(index: usize) -> Color32 {
    SAMPLE_COLORS[index % SAMPLE_COLORS.len()]
}

/// Normalized HSV (each `0.0..=1.0`) to an opaque `Color32` — used by the
/// color picker's manual hue strip (`panels::hue_strip`). Self-contained
/// (the textbook HSV->RGB conversion) so the UI doesn't need a direct
/// `ecolor` dependency just for this one spot.
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> Color32 {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor() as i32;
    let f = h - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    let to_u8 = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(to_u8(r), to_u8(g), to_u8(b))
}

/// `"#RRGGBB"` for `color` — the format `Sample.color` is stored as (see
/// `bm_format::model::Sample`). Alpha is not represented: every sample
/// color in this app is fully opaque.
pub fn to_hex(color: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())
}

/// The inverse of [`to_hex`]. `None` if `hex` isn't exactly `"#RRGGBB"`
/// (the same shape `bm_format::validate` requires, so anything that got
/// past loading a file always parses here).
pub fn from_hex(hex: &str) -> Option<Color32> {
    let hex = hex.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_distinct_and_cycle() {
        assert_ne!(sample_color(0), sample_color(1));
        assert_eq!(sample_color(0), sample_color(8));
    }

    #[test]
    fn to_hex_then_from_hex_round_trips() {
        for color in SAMPLE_COLORS {
            assert_eq!(from_hex(&to_hex(color)), Some(color));
        }
    }

    #[test]
    fn from_hex_rejects_malformed_strings() {
        for bad in ["1A2B3C", "#1A2B3", "#GGGGGG", "", "#1a2b3c4"] {
            assert_eq!(from_hex(bad), None, "{bad:?} should not parse");
        }
    }

    #[test]
    fn from_hex_accepts_lowercase_digits() {
        assert_eq!(from_hex("#1a2b3c"), Some(Color32::from_rgb(0x1a, 0x2b, 0x3c)));
    }

    #[test]
    fn hsv_to_rgb_matches_the_primary_hues_at_full_saturation_and_value() {
        assert_eq!(hsv_to_rgb(0.0, 1.0, 1.0), Color32::from_rgb(255, 0, 0));
        assert_eq!(hsv_to_rgb(1.0 / 3.0, 1.0, 1.0), Color32::from_rgb(0, 255, 0));
        assert_eq!(hsv_to_rgb(2.0 / 3.0, 1.0, 1.0), Color32::from_rgb(0, 0, 255));
        // Hue wraps around: 1.0 is the same red as 0.0.
        assert_eq!(hsv_to_rgb(1.0, 1.0, 1.0), hsv_to_rgb(0.0, 1.0, 1.0));
    }

    #[test]
    fn zero_saturation_is_gray_regardless_of_hue() {
        for h in [0.0, 0.25, 0.5, 0.75] {
            assert_eq!(hsv_to_rgb(h, 0.0, 0.6), Color32::from_rgb(153, 153, 153));
        }
    }
}
