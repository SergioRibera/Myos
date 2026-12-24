//! No Spanish text is cut on narrow phones or at large text. The language is
//! process-wide, so each one is checked in a test binary of its own.

mod support;

use support::routes::{PHONES, no_text_is_cut};

#[test]
fn on_the_smallest_phone() {
    no_text_is_cut("es", PHONES[0], 1.);
}

#[test]
fn on_a_common_phone() {
    no_text_is_cut("es", PHONES[1], 1.);
}

#[test]
fn at_large_text() {
    no_text_is_cut("es", PHONES[1], 2.);
}
