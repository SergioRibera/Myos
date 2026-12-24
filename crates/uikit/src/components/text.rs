use std::borrow::Cow;

use freya::prelude::*;

use super::fit;
use crate::environment::use_environment;
use crate::theme::use_theme;
use crate::tokens::{Palette, TextRole, TextRoleExt};

/// Text color by meaning, resolved against the current palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Tone {
    /// Primary text.
    #[default]
    Primary,
    /// Secondary text.
    Muted,
    /// Tertiary text: hints, placeholders, disabled labels.
    Subtle,
    /// Brand accent. Use for short highlights only: in light mode the
    /// accent is olive and stays readable, in dark mode it is lime.
    Accent,
    /// Text on a call-to-action fill.
    OnCta,
    /// Deficit state.
    Deficit,
    /// Excess or destructive state.
    Excess,
}

impl Tone {
    /// Color of this tone in `palette`.
    #[must_use]
    pub const fn color(self, palette: &Palette) -> Color {
        match self {
            Self::Primary => palette.ink,
            Self::Muted => palette.ink_muted,
            Self::Subtle => palette.ink_subtle,
            Self::Accent => palette.accent,
            Self::OnCta => palette.on_cta,
            Self::Deficit => palette.deficit,
            Self::Excess => palette.excess,
        }
    }
}

/// A run of text in one [`TextRole`] and [`Tone`].
///
/// ```rust,no_run
/// # use freya::prelude::*;
/// # use myos_uikit::{Text, TextRole, Tone};
/// fn app() -> impl IntoElement {
///     Text::new("Isquios en déficit").role(TextRole::BodyStrong).tone(Tone::Muted)
/// }
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    content: Cow<'static, str>,
    role: TextRole,
    tone: Tone,
    max_lines: Option<usize>,
    align: TextAlign,
    layout: LayoutData,
}

impl Text {
    /// Body text in the primary tone.
    #[must_use]
    pub fn new(text: impl Into<Cow<'static, str>>) -> Self {
        Self {
            content: text.into(),
            role: TextRole::default(),
            tone: Tone::default(),
            max_lines: None,
            align: TextAlign::default(),
            layout: LayoutData::default(),
        }
    }

    /// Type scale role.
    #[must_use]
    pub const fn role(mut self, role: TextRole) -> Self {
        self.role = role;
        self
    }

    /// Color by meaning.
    #[must_use]
    pub const fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    /// Cut after `lines` lines with an ellipsis.
    #[must_use]
    pub const fn max_lines(mut self, lines: usize) -> Self {
        self.max_lines = Some(lines);
        self
    }

    /// Horizontal alignment.
    ///
    /// Any alignment but [`TextAlign::Left`] lines the text up inside the
    /// label's width, so a label without an explicit width fills the
    /// available width: an auto width (the longest line) would place the
    /// lines against a wider box than the one laid out. In a row, give the
    /// label a flex or fixed width.
    #[must_use]
    pub const fn align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }
}

impl LayoutExt for Text {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for Text {}

impl Component for Text {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme();
        let mut layout = self.layout.clone();
        if aligns_in_width(self.align) && layout.layout.width == Size::Inner {
            layout.layout.width = Size::fill();
        }
        // Large text: a word longer than a whole row gets smaller instead of
        // breaking in two.
        let scale = use_environment().clamped_text_scale();
        let size = self.role.style().size * scale;
        let word = fit::longest_word(&self.content);
        let shrunk = (scale > 1. && word * size > fit::use_row())
            .then(|| (fit::use_row() / word).max(self.role.style().size));
        label()
            .layout(layout)
            .text(self.content.clone())
            .text_role(self.role)
            .maybe(shrunk.is_some(), |l| l.font_size(shrunk.unwrap_or(size)))
            .line_height(self.role.style().line_height)
            .color(self.tone.color(theme.palette))
            .text_align(self.align)
            .max_lines(self.max_lines)
            .maybe(self.max_lines.is_some(), |l| {
                l.text_overflow(TextOverflow::Ellipsis)
            })
    }
}

/// Whether `align` places lines relative to the label's width.
///
/// Freya lays a label's paragraph out at the available width but sizes an
/// auto-width label to its longest line, and paints the paragraph at the
/// label's origin: a centered, end-aligned or justified line is then
/// offset by the difference, which pushes it right (or past the box) once
/// the label is itself centered. Such labels need a definite width.
#[must_use]
const fn aligns_in_width(align: TextAlign) -> bool {
    match align {
        TextAlign::Left => false,
        TextAlign::Right
        | TextAlign::Center
        | TextAlign::Justify
        | TextAlign::Start
        | TextAlign::End => true,
    }
}
