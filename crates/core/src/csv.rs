//! CSV cells for files the user opens in a spreadsheet.
//!
//! Spreadsheets run a cell that starts with `=`, `+`, `-`, `@`, a tab or
//! a carriage return as a formula, so text that came from a person (a
//! note, a professional's comment, an exercise name) is prefixed with
//! `'` before it is written. Numbers the app formats itself are written
//! as they are.

use std::fmt::Write as _;

/// Characters a spreadsheet reads as the start of a formula.
const FORMULA_START: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];

/// `text` as one CSV text cell: neutralised against formulas, and quoted
/// when it holds a separator, a quote or a line break.
#[must_use]
pub fn text_cell(text: &str) -> String {
    let mut cell = String::with_capacity(text.len() + 3);
    push_text_cell(&mut cell, text);
    cell
}

/// Appends `text` as one CSV text cell to `out` (see [`text_cell`]).
pub fn push_text_cell(out: &mut String, text: &str) {
    let neutral = text.starts_with(FORMULA_START);
    let quoted = text.contains([',', '"', '\n', '\r']);
    if quoted {
        out.push('"');
    }
    if neutral {
        out.push('\'');
    }
    if quoted {
        out.push_str(&text.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(text);
    }
}

/// Appends a number the app formatted itself (never neutralised).
pub fn push_number_cell(out: &mut String, value: impl std::fmt::Display) {
    let _infallible = write!(out, "{value}");
}

/// Appends a value the app formatted itself from numbers (`+6 %`,
/// `82,5 kg`): quoted when needed, never neutralised, so a signed change
/// keeps its sign.
pub fn push_value_cell(out: &mut String, text: &str) {
    if text.contains([',', '"', '\n', '\r']) {
        out.push('"');
        out.push_str(&text.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formula_starts_are_neutralised() {
        for text in ["=HYPERLINK(\"x\")", "+1", "-2", "@SUM(A1)", "\tx", "\rx"] {
            let cell = text_cell(text);
            let inner = cell.trim_start_matches('"');
            assert!(inner.starts_with('\''), "{text:?} -> {cell:?}");
        }
    }

    #[test]
    fn plain_text_is_kept_and_separators_are_quoted() {
        assert_eq!(text_cell("Press banca"), "Press banca");
        assert_eq!(text_cell("a,b"), "\"a,b\"");
        assert_eq!(text_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(text_cell("=1,2"), "\"'=1,2\"");
    }

    #[test]
    fn numbers_are_written_as_they_are() {
        let mut out = String::new();
        push_number_cell(&mut out, -12.5);
        assert_eq!(out, "-12.5");
        out.clear();
        push_value_cell(&mut out, "+6,5 %");
        assert_eq!(out, "\"+6,5 %\"");
    }
}
