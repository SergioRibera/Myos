use freya::prelude::*;

use crate::theme::{ThemeMode, use_provide_theme_mode, use_theme};
use crate::tokens::{FONT_FAMILY, Radius, Space, Stroke};

/// Root of a screen: fills the window with the ground color and sets the
/// default font and text color for everything inside.
#[derive(Clone, PartialEq)]
pub struct Screen {
    children: Vec<Element>,
    layout: LayoutData,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            children: Vec::new(),
            layout: LayoutData::default(),
        }
        .expanded()
    }
}

impl Screen {
    /// An empty, expanded screen.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl ChildrenExt for Screen {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl LayoutExt for Screen {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for Screen {}
impl ContainerWithContentExt for Screen {}

impl Component for Screen {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        rect()
            .layout(self.layout.clone())
            .background(palette.ground)
            .color(palette.ink)
            .font_family(FONT_FAMILY)
            .children(self.children.clone())
    }
}

/// Grouped content on a surface: 24 px corners, 16 px padding, 12 px between
/// children. Layout setters override those defaults.
#[derive(Clone, PartialEq)]
pub struct Card {
    children: Vec<Element>,
    layout: LayoutData,
    outlined: bool,
    on_press: Option<super::Action>,
}

impl Default for Card {
    fn default() -> Self {
        Self {
            children: Vec::new(),
            layout: LayoutData::default(),
            outlined: false,
            on_press: None,
        }
        .padding(Space::LG)
        .spacing(Space::MD)
    }
}

impl Card {
    /// A filled card.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Hairline border and no fill, for cards on a surface.
    #[must_use]
    pub const fn outlined(mut self) -> Self {
        self.outlined = true;
        self
    }

    /// Makes the whole card a button (pressed fill, focus ring, a11y
    /// button role): a card that opens what it summarizes.
    #[must_use]
    pub fn on_press(mut self, on_press: impl Into<super::Action>) -> Self {
        self.on_press = Some(on_press.into());
        self
    }
}

impl ChildrenExt for Card {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl LayoutExt for Card {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for Card {}
impl ContainerWithContentExt for Card {}

impl Component for Card {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        // Inside a card's [`OnSurface`] a card is a darker well, not the
        // same surface again.
        let fill = if use_try_consume::<Nested>().is_some() {
            palette.ground
        } else {
            palette.surface
        };
        if let Some(on_press) = &self.on_press {
            // Its own component: the press hooks exist only on pressable
            // cards.
            return PressCard {
                children: self.children.clone(),
                layout: self.layout.clone(),
                outlined: self.outlined,
                on_press: on_press.clone(),
            }
            .into_element();
        }
        rect()
            .layout(self.layout.clone())
            .corner_radius(Radius::CARD)
            .map((!self.outlined).then_some(fill), BackgroundExt::background)
            .maybe(self.outlined, |el| {
                el.border(
                    Border::new()
                        .fill(palette.line)
                        .width(Stroke::REGULAR)
                        .alignment(BorderAlignment::Inner),
                )
            })
            .children(self.children.clone())
            .into_element()
    }
}

/// A [`Card`] with [`Card::on_press`].
#[derive(Clone, PartialEq)]
struct PressCard {
    children: Vec<Element>,
    layout: LayoutData,
    outlined: bool,
    on_press: super::Action,
}

impl Component for PressCard {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = super::press::use_press();
        let nested = use_try_consume::<Nested>().is_some();
        let fill = if press.active() {
            palette.surface_raised
        } else if nested {
            palette.ground
        } else {
            palette.surface
        };
        let outline = self.outlined.then(|| {
            Border::new()
                .fill(palette.line)
                .width(Stroke::REGULAR)
                .alignment(BorderAlignment::Inner)
        });
        let card = rect()
            .layout(self.layout.clone())
            .corner_radius(Radius::CARD)
            .map(
                (!self.outlined || press.active()).then_some(fill),
                BackgroundExt::background,
            )
            .map(
                press.focus_border(palette.accent, true).or(outline),
                Rect::border,
            )
            .children(self.children.clone());
        press.wire(card, AccessibilityRole::Button, true, Some(&self.on_press))
    }
}

/// Forces a [`ThemeMode`] on its subtree, whatever the app-wide mode:
/// previews, the theme picker, side-by-side galleries.
#[derive(Clone, PartialEq)]
pub struct ThemeScope {
    mode: ThemeMode,
    children: Vec<Element>,
    layout: LayoutData,
}

impl ThemeScope {
    /// Subtree rendered in `mode`.
    #[must_use]
    pub fn new(mode: ThemeMode) -> Self {
        Self {
            mode,
            children: Vec::new(),
            layout: LayoutData::default(),
        }
    }
}

impl ChildrenExt for ThemeScope {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl LayoutExt for ThemeScope {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for ThemeScope {}
impl ContainerWithContentExt for ThemeScope {}

impl Component for ThemeScope {
    fn render(&self) -> impl IntoElement {
        let mut mode = use_provide_theme_mode(self.mode);
        if *mode.peek() != self.mode {
            mode.set(self.mode);
        }
        let palette = use_theme().palette;
        rect()
            .layout(self.layout.clone())
            .background(palette.ground)
            .color(palette.ink)
            .font_family(FONT_FAMILY)
            .children(self.children.clone())
    }
}

/// Zero-width spacer `height` px tall, the first child of a row that must
/// be at least that tall with its content centered.
///
/// Freya's layout centers the children of an auto-height row against its
/// tallest child and applies `min_height` afterwards, so content of a row
/// taller than its content sits at the top. A strut makes the tallest child
/// at least the minimum, so the cross-axis centering holds; text taller
/// than the strut (large text sizes) grows the row as usual. The row that
/// holds it must have no `spacing` (the strut would add a gap): nest the
/// spaced content in a second row next to it.
pub(super) fn strut(height: f32) -> Rect {
    rect().width(Size::px(0.)).height(Size::px(height.max(0.)))
}

/// Marks cards drawn on a card's surface ([`OnSurface`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Nested;

/// The fill of a control laid on the page: the surface, or the ground
/// inside an [`OnSurface`] (a field or a list on a card stays apart from
/// it).
pub(super) fn use_fill() -> Color {
    let palette = use_theme().palette;
    if use_try_consume::<Nested>().is_some() {
        palette.ground
    } else {
        palette.surface
    }
}

/// Content laid on a card: the cards inside it take the ground color, so a
/// card of cards (DB4's day) keeps them apart.
#[derive(Clone, PartialEq)]
pub struct OnSurface {
    children: Vec<Element>,
    layout: LayoutData,
}

impl OnSurface {
    /// Empty content.
    #[must_use]
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
            layout: LayoutData::default(),
        }
    }
}

impl Default for OnSurface {
    fn default() -> Self {
        Self::new()
    }
}

impl ChildrenExt for OnSurface {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl LayoutExt for OnSurface {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for OnSurface {}
impl ContainerWithContentExt for OnSurface {}

impl Component for OnSurface {
    fn render(&self) -> impl IntoElement {
        use_provide_context(|| Nested);
        rect()
            .layout(self.layout.clone())
            .children(self.children.clone())
    }
}
