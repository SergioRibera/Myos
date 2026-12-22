//! What the device and the user's accessibility settings say, handed to
//! the kit by the app.
//!
//! The kit never asks the operating system: the app reads istmo
//! (`ThemePreference` for appearance, text scale, reduce motion and
//! contrast; `SafeArea` for insets; `DeviceInfo` for the platform) and
//! provides one [`Environment`] at the root with
//! [`use_provide_environment`]. Every component reads it through
//! [`use_environment`], so a change re-renders what depends on it.

use freya::prelude::*;

use crate::theme::Appearance;

/// Insets in logical px that content must stay clear of: status bar,
/// notch, home indicator, rounded corners, the on-screen keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Insets {
    /// From the top edge.
    pub top: f32,
    /// From the right edge.
    pub right: f32,
    /// From the bottom edge.
    pub bottom: f32,
    /// From the left edge.
    pub left: f32,
}

impl Insets {
    /// The same inset on every edge.
    #[must_use]
    pub const fn all(value: f32) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }
}

/// Row height of lists and tables, chosen in Ajustes → Apariencia →
/// Densidad del panel. Only dense desktop views honor it; touch layouts
/// always use [`Density::Comfortable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Density {
    /// The proposal's rows (50 px settings rows, 64 px table rows).
    #[default]
    Comfortable,
    /// Tighter rows (40 / 48 px) for long lists on desktop.
    Compact,
}

/// Input model of the device, which sets the minimum hit target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Pointer {
    /// iOS and iPadOS: 44 pt targets.
    #[default]
    TouchIos,
    /// Android: 48 dp targets.
    TouchAndroid,
    /// Mouse and keyboard: hover feedback, visible focus, 32 px targets
    /// are acceptable, but the kit keeps 44 so layouts match touch.
    Fine,
}

impl Pointer {
    /// Smallest side of anything pressable, in logical px.
    #[must_use]
    pub const fn min_target(self) -> f32 {
        match self {
            Self::TouchAndroid => 48.,
            Self::TouchIos | Self::Fine => 44.,
        }
    }

    /// Whether hover states can show (they never carry meaning alone).
    #[must_use]
    pub const fn hovers(self) -> bool {
        matches!(self, Self::Fine)
    }
}

/// Device and accessibility state the kit renders against.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Environment {
    /// Appearance the system prefers. `None` until the app has read it;
    /// the window's own preference is used meanwhile.
    pub system_appearance: Option<Appearance>,
    /// Text size multiplier, `1.0` = system default. Clamped to
    /// `0.85..=2.0` when read.
    pub text_scale: f32,
    /// Replace movement with short fades.
    pub reduced_motion: bool,
    /// Stronger borders and separators.
    pub high_contrast: bool,
    /// Insets to keep content out of.
    pub safe_area: Insets,
    /// Row density of dense views.
    pub density: Density,
    /// Input model.
    pub pointer: Pointer,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            system_appearance: None,
            text_scale: 1.,
            reduced_motion: false,
            high_contrast: false,
            safe_area: Insets::default(),
            density: Density::Comfortable,
            pointer: Pointer::TouchIos,
        }
    }
}

impl Environment {
    /// Smallest and largest text multipliers the layouts are drawn for.
    pub const TEXT_SCALE_RANGE: (f32, f32) = (0.85, 2.);

    /// [`Self::text_scale`] inside [`Self::TEXT_SCALE_RANGE`]; non-finite
    /// values read as `1.0`.
    #[must_use]
    pub const fn clamped_text_scale(&self) -> f32 {
        if self.text_scale.is_finite() {
            self.text_scale
                .clamp(Self::TEXT_SCALE_RANGE.0, Self::TEXT_SCALE_RANGE.1)
        } else {
            1.
        }
    }
}

/// Provide the [`Environment`] to every component below. Call it once in
/// the root; write to the returned state when istmo reports a change.
#[expect(
    clippy::must_use_candidate,
    reason = "a root that never updates the environment ignores the state"
)]
pub fn use_provide_environment(initial: Environment) -> State<Environment> {
    use_provide_context(|| State::create(initial))
}

/// The current environment; the default one without a provider.
#[must_use]
pub fn use_environment() -> Environment {
    try_consume_context::<State<Environment>>().map_or_else(Environment::default, |env| *env.read())
}

/// Which edges of a [`SafeArea`] keep their inset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one independent flag per edge"
)]
pub struct Edges {
    /// Top edge.
    pub top: bool,
    /// Right edge.
    pub right: bool,
    /// Bottom edge.
    pub bottom: bool,
    /// Left edge.
    pub left: bool,
}

impl Edges {
    /// Every edge.
    pub const ALL: Self = Self {
        top: true,
        right: true,
        bottom: true,
        left: true,
    };
    /// Top only: screens whose bottom is a tab bar that pads itself.
    pub const TOP: Self = Self {
        top: true,
        right: false,
        bottom: false,
        left: false,
    };
    /// Bottom only.
    pub const BOTTOM: Self = Self {
        top: false,
        right: false,
        bottom: true,
        left: false,
    };
    /// Left and right.
    pub const SIDES: Self = Self {
        top: false,
        right: true,
        bottom: false,
        left: true,
    };
}

/// Pads its children by the environment's safe area on the chosen edges.
#[derive(Clone, PartialEq)]
pub struct SafeArea {
    edges: Edges,
    children: Vec<Element>,
    layout: LayoutData,
}

impl SafeArea {
    /// Pads on `edges`.
    #[must_use]
    pub fn new(edges: Edges) -> Self {
        Self {
            edges,
            children: Vec::new(),
            layout: LayoutData::default(),
        }
    }
}

impl Default for SafeArea {
    fn default() -> Self {
        Self::new(Edges::ALL)
    }
}

impl ChildrenExt for SafeArea {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl LayoutExt for SafeArea {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for SafeArea {}
impl ContainerWithContentExt for SafeArea {}

impl Component for SafeArea {
    fn render(&self) -> impl IntoElement {
        let insets = use_environment().safe_area;
        let pick = |on: bool, value: f32| if on { value } else { 0. };
        rect()
            .layout(self.layout.clone())
            .padding((
                pick(self.edges.top, insets.top),
                pick(self.edges.right, insets.right),
                pick(self.edges.bottom, insets.bottom),
                pick(self.edges.left, insets.left),
            ))
            .children(self.children.clone())
    }
}
