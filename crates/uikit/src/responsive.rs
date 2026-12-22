//! Width classes: the one input every responsive layout of the kit reads.
//!
//! | Class | Window width | Navigation | Panes |
//! | --- | --- | --- | --- |
//! | [`WidthClass::Compact`] | < 600 | floating tab bar | one |
//! | [`WidthClass::Medium`] | 600 – 1023 | rail | two (list + detail) |
//! | [`WidthClass::Expanded`] | ≥ 1024 | sidebar | two or three |
//!
//! The class comes from the window width, or from the nearest
//! [`WidthScope`] (galleries, previews and tests that show several classes
//! in one window).

use freya::prelude::*;

/// Layout class of the available width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum WidthClass {
    /// Phones in portrait.
    #[default]
    Compact,
    /// Phones in landscape, small tablets, narrow windows.
    Medium,
    /// Tablets in landscape and desktop windows.
    Expanded,
}

impl WidthClass {
    /// Smallest width of [`Self::Medium`].
    pub const MEDIUM_MIN: f32 = 600.;
    /// Smallest width of [`Self::Expanded`]: room for the 248 px sidebar
    /// and a 720 px content column with its gutters.
    pub const EXPANDED_MIN: f32 = 1024.;

    /// Class of a `width` in logical px.
    #[must_use]
    pub fn from_width(width: f32) -> Self {
        if width >= Self::EXPANDED_MIN {
            Self::Expanded
        } else if width >= Self::MEDIUM_MIN {
            Self::Medium
        } else {
            Self::Compact
        }
    }

    /// Side gutter of screen content.
    #[must_use]
    pub const fn gutter(self) -> f32 {
        match self {
            Self::Compact => 20.,
            Self::Medium => 24.,
            Self::Expanded => 32.,
        }
    }

    /// Panes a list / detail view shows side by side.
    #[must_use]
    pub const fn panes(self) -> u8 {
        match self {
            Self::Compact => 1,
            Self::Medium => 2,
            Self::Expanded => 3,
        }
    }

    /// Card corner radius: 24 on phones, 20 in the denser desktop grid.
    #[must_use]
    pub const fn card_radius(self) -> f32 {
        match self {
            Self::Compact => 24.,
            Self::Medium | Self::Expanded => 20.,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ForcedWidthClass(WidthClass);

/// The width class of the caller: the nearest [`WidthScope`], else the
/// window width. Re-renders the caller when the window crosses a
/// breakpoint.
#[must_use]
pub fn use_width_class() -> WidthClass {
    if let Some(forced) = try_consume_context::<State<ForcedWidthClass>>() {
        return forced.read().0;
    }
    let width = Platform::get().current_window().root_size.read().width;
    WidthClass::from_width(width)
}

/// Forces a [`WidthClass`] on its subtree.
#[derive(Clone, PartialEq)]
pub struct WidthScope {
    class: WidthClass,
    children: Vec<Element>,
    layout: LayoutData,
}

impl WidthScope {
    /// Subtree laid out as `class`.
    #[must_use]
    pub fn new(class: WidthClass) -> Self {
        Self {
            class,
            children: Vec::new(),
            layout: LayoutData::default(),
        }
    }
}

impl ChildrenExt for WidthScope {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl LayoutExt for WidthScope {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for WidthScope {}
impl ContainerWithContentExt for WidthScope {}

impl Component for WidthScope {
    fn render(&self) -> impl IntoElement {
        let class = self.class;
        let mut provided = use_provide_context(|| State::create(ForcedWidthClass(class)));
        if provided.peek().0 != class {
            provided.set(ForcedWidthClass(class));
        }
        rect()
            .layout(self.layout.clone())
            .children(self.children.clone())
    }
}
