use std::borrow::Cow;

use freya::prelude::*;

use super::layout::strut;
use crate::theme::use_theme;
use crate::tokens::{Palette, Space, TextRole, TextRoleExt};

/// Meaning of a badge, tag or dot. Color is never the only carrier: tags
/// keep their text, dots sit next to a label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Signal {
    /// No judgement: "No compartido", a count.
    #[default]
    Neutral,
    /// Good or on target: "Compartido", "en rango".
    Positive,
    /// Missing: deficits, "Piernas en déficit".
    Deficit,
    /// Too much or at risk: excess, "Sin entrenar · 9 días", revoked access.
    Excess,
}

impl Signal {
    /// Text and dot color.
    #[must_use]
    pub const fn ink(self, palette: &Palette) -> Color {
        match self {
            Self::Neutral => palette.ink_subtle,
            Self::Positive => palette.accent,
            Self::Deficit => palette.deficit,
            Self::Excess => palette.excess,
        }
    }

    /// Text color inside a tinted pill: neutral text stays readable,
    /// colored text keeps its color.
    #[must_use]
    pub const fn label(self, palette: &Palette) -> Color {
        match self {
            Self::Neutral => palette.ink_muted,
            Self::Positive | Self::Deficit | Self::Excess => self.ink(palette),
        }
    }

    /// Tinted fill behind the text.
    #[must_use]
    pub const fn surface(self, palette: &Palette) -> Color {
        match self {
            Self::Neutral => palette.surface_raised,
            Self::Positive => palette.accent_surface,
            Self::Deficit => palette.deficit_surface,
            Self::Excess => palette.excess_surface,
        }
    }
}

/// Count on a navigation item or tab ("Alertas 5").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Badge {
    count: u32,
    signal: Signal,
}

impl Badge {
    /// Badge showing `count`; counts over 99 read "99+".
    #[must_use]
    pub const fn new(count: u32) -> Self {
        Self {
            count,
            signal: Signal::Excess,
        }
    }

    /// Meaning (default [`Signal::Excess`]: something needs attention).
    #[must_use]
    pub const fn signal(mut self, signal: Signal) -> Self {
        self.signal = signal;
        self
    }
}

impl Component for Badge {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let text = if self.count > 99 {
            "99+".to_owned()
        } else {
            self.count.to_string()
        };
        let height = TextRole::Label.control_height(20.);
        rect()
            .min_width(Size::px(28.))
            .height(Size::px(height))
            .padding((0., 7.))
            .center()
            .corner_radius(height / 2.)
            .background(self.signal.surface(palette))
            .child(
                label()
                    .text(text)
                    .text_role(TextRole::Caption)
                    .font_weight(800)
                    .font_tabular()
                    .color(self.signal.label(palette)),
            )
    }
}

/// Status pill with a dot ("Sin entrenar · 9 días", "Compartido",
/// "Piernas en déficit").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    label: Cow<'static, str>,
    signal: Signal,
    dot: bool,
}

impl Tag {
    /// Pill reading `label`.
    #[must_use]
    pub fn new(signal: Signal, label: impl Into<Cow<'static, str>>) -> Self {
        Self {
            label: label.into(),
            signal,
            dot: true,
        }
    }

    /// Hide the dot (default shown).
    #[must_use]
    pub const fn dot(mut self, dot: bool) -> Self {
        self.dot = dot;
        self
    }
}

impl Component for Tag {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let height = TextRole::Caption.control_height(28.);
        let content = rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .spacing(6.)
            .maybe_child(self.dot.then(|| {
                rect()
                    .width(Size::px(7.))
                    .height(Size::px(7.))
                    .corner_radius(3.5)
                    .background(self.signal.ink(palette))
            }))
            .child(
                label()
                    .text(self.label.clone())
                    .text_role(TextRole::Caption)
                    .font_weight(700)
                    .color(self.signal.label(palette))
                    .max_lines(3)
                    .text_overflow(TextOverflow::Ellipsis),
            );
        rect()
            .padding((
                Space::XS,
                Space::MD,
                Space::XS,
                if self.dot { 10. } else { Space::MD },
            ))
            .horizontal()
            .cross_align(Alignment::Center)
            .corner_radius(height / 2.)
            .background(self.signal.surface(palette))
            .child(strut(Space::XS.mul_add(-2., height)))
            .child(content)
            .a11y_role(AccessibilityRole::Label)
    }
}

/// Size of an [`Avatar`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AvatarSize {
    /// 32 px: inline mentions, chips.
    Small,
    /// 40 px: rows, sidebar footer.
    #[default]
    Regular,
    /// 56 px: client header.
    Large,
}

impl AvatarSize {
    const fn px(self) -> f32 {
        match self {
            Self::Small => 32.,
            Self::Regular => 40.,
            Self::Large => 56.,
        }
    }
}

/// Initials in a circle for people and organizations. The caller passes
/// the full name; the avatar takes the first letter of the first two
/// words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Avatar {
    name: Cow<'static, str>,
    size: AvatarSize,
    strong: bool,
}

impl Avatar {
    /// Avatar for `name`, announced with it.
    #[must_use]
    pub fn new(name: impl Into<Cow<'static, str>>) -> Self {
        Self {
            name: name.into(),
            size: AvatarSize::Regular,
            strong: false,
        }
    }

    /// Diameter.
    #[must_use]
    pub const fn size(mut self, size: AvatarSize) -> Self {
        self.size = size;
        self
    }

    /// Call-to-action fill, for the signed-in user.
    #[must_use]
    pub const fn strong(mut self, strong: bool) -> Self {
        self.strong = strong;
        self
    }

    /// Up to two uppercase initials of `name`.
    #[must_use]
    pub fn initials(name: &str) -> String {
        name.split_whitespace()
            .filter_map(|word| word.chars().next())
            .take(2)
            .flat_map(char::to_uppercase)
            .collect()
    }
}

impl Component for Avatar {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let size = self.size.px();
        let (fill, ink) = if self.strong {
            (palette.cta, palette.on_cta)
        } else {
            (palette.surface_raised, palette.ink)
        };
        rect()
            .width(Size::px(size))
            .height(Size::px(size))
            .center()
            .corner_radius(size / 2.)
            .background(fill)
            .child(
                label()
                    .text(Self::initials(&self.name))
                    .text_role(TextRole::Tag)
                    .font_size(size * 0.33)
                    .font_weight(800)
                    .color(ink),
            )
            .a11y_role(AccessibilityRole::Image)
            .a11y_alt(self.name.to_string())
    }
}
