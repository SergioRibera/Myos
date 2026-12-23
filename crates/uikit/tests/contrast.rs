//! Text colors of both appearances keep WCAG 2.2 AA contrast (4.5:1) on
//! every background text sits on, their own tinted surface included.

use freya::prelude::Color;
use myos_uikit::Palette;

fn channel(value: u8) -> f64 {
    let c = f64::from(value) / 255.;
    if c <= 0.039_28 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(color: Color) -> f64 {
    0.0722f64.mul_add(
        channel(color.b()),
        0.2126f64.mul_add(channel(color.r()), 0.7152 * channel(color.g())),
    )
}

fn contrast(a: Color, b: Color) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[test]
fn text_colors_reach_aa_on_their_backgrounds() {
    for (name, palette) in [("dark", Palette::DARK), ("light", Palette::LIGHT)] {
        let grounds = [
            ("ground", palette.ground),
            ("surface", palette.surface),
            ("surface_raised", palette.surface_raised),
        ];
        let texts = [
            ("ink", palette.ink, None),
            ("ink_muted", palette.ink_muted, None),
            ("ink_subtle", palette.ink_subtle, None),
            ("excess", palette.excess, Some(palette.excess_surface)),
            ("deficit", palette.deficit, Some(palette.deficit_surface)),
            ("partial", palette.partial, Some(palette.partial_surface)),
        ];
        for (text, color, own) in texts {
            for (ground, background) in grounds.into_iter().chain(own.map(|own| ("own", own))) {
                let ratio = contrast(color, background);
                assert!(
                    ratio >= 4.5,
                    "{name}: {text} on {ground} is {ratio:.2}:1"
                );
            }
        }
    }
}
