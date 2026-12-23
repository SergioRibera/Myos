//! Text that must read whole in a box that cannot grow: the value of a
//! stepper, the figure inside a ring, the options of a segmented control.
//!
//! Widths are estimated from the characters, a little on the wide side, so
//! the size is known while rendering and never depends on a second layout.

use freya::prelude::*;

use crate::environment::use_environment;

/// Screen gutters and card padding around a full row of a phone.
const ROW_INSET: f32 = 72.;

/// Text scale from which side-by-side texts are stacked instead.
pub(super) const STACKED_FROM: f32 = 1.5;

/// Estimated width of `text` in the kit's bold weights, in ems.
pub(super) fn ems(text: &str) -> f32 {
    text.chars().map(em).sum()
}

const fn em(character: char) -> f32 {
    match character {
        ' ' | '.' | ',' | ':' | ';' | '\'' | '|' | '!' | '·' | 'i' | 'j' | 'l' | 'I' | 'í' => {
            0.32
        }
        '(' | ')' | '/' | '-' | '’' | '"' | 'f' | 'r' | 't' => 0.42,
        'm' | 'w' | 'M' | 'W' | '%' | '\u{2014}' | '@' => 0.95,
        _ if character.is_uppercase() => 0.74,
        _ => 0.63,
    }
}

/// Estimated width of the longest word of `text`, in ems.
pub(super) fn longest_word(text: &str) -> f32 {
    text.split_whitespace().map(ems).fold(0., f32::max)
}

/// Lines a text may take before it ends in an ellipsis: `lines` at the
/// default text size, and room for any label above it. Call it while
/// rendering.
pub(super) fn use_lines(lines: usize) -> usize {
    // An ellipsis needs a limit: without one Skia keeps a single line.
    const LARGE_TEXT: usize = 4;
    if use_environment().clamped_text_scale() > 1. {
        lines * LARGE_TEXT
    } else {
        lines
    }
}

/// Width of a whole row of the window. Call it while rendering.
pub(super) fn use_row() -> f32 {
    Platform::get().current_window().root_size.read().width - ROW_INSET
}

/// Whether `text` at `size` px, with `inset` px around it, is wider than a
/// whole row of the window: it then needs a second line. Call it while
/// rendering.
pub(super) fn use_overflows_row(text: &str, size: f32, inset: f32) -> bool {
    ems(text).mul_add(size, inset) > use_row()
}

/// `size`, or the largest smaller size at which `text` fits in `room` px.
pub(super) fn font_size(text: &str, size: f32, room: f32) -> f32 {
    let ems = ems(text);
    if ems <= 0. || room <= 0. {
        return size;
    }
    size.min(room / ems)
}

/// Columns for options of `widths` px in a row `room` px wide: the fewest
/// rows of equal columns in which every option fits.
pub(super) fn columns(widths: &[f32], room: f32) -> usize {
    let count = widths.len().max(1);
    let widest = widths.iter().copied().fold(0f32, f32::max);
    (1..=count)
        .map(|rows| count.div_ceil(rows))
        .find(|columns| {
            #[expect(clippy::cast_precision_loss, reason = "a handful of options")]
            let needed = widest * *columns as f32;
            needed <= room
        })
        .unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_with_room_keeps_its_size() {
        assert!((font_size("24 kg", 20., 112.) - 20.).abs() < f32::EPSILON);
        assert!((font_size("", 20., 10.) - 20.).abs() < f32::EPSILON);
    }

    #[test]
    fn text_without_room_shrinks_to_it() {
        let size = font_size("12:34", 40., 48.);
        assert!(size < 40.);
        assert!(ems("12:34").mul_add(size, -48.).abs() < 0.01);
    }

    #[test]
    fn options_take_the_fewest_rows_they_fit_in() {
        assert_eq!(columns(&[60., 80., 70.], 300.), 3);
        assert_eq!(columns(&[60., 110., 70., 60., 60., 60.], 340.), 3);
        assert_eq!(columns(&[60., 160., 70.], 340.), 2);
        assert_eq!(columns(&[400., 60.], 340.), 1);
    }
}
