//! What the device and the user's accessibility settings say, handed to
//! the kit by the app.
//!
//! The kit never asks the operating system: the app reads istmo
//! (`ThemePreference` for appearance, text scale, reduce motion and
//! contrast; `SafeArea` for the window insets and the on-screen keyboard,
//! followed live; `DeviceInfo` for the platform) and provides one
//! [`Environment`] at the root with [`use_provide_environment`]. Every
//! component reads it through [`use_environment`], so a change re-renders
//! what depends on it.

use freya::prelude::*;

use crate::theme::Appearance;

/// Insets in logical px that content must stay clear of: status bar,
/// notch, home indicator, rounded corners. The on-screen keyboard is
/// [`Environment::keyboard`].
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
/// Densidad del panel. Only wide windows with a mouse honor it
/// ([`Environment::dense_rows`]); touch layouts always use
/// [`Density::Comfortable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Density {
    /// The proposal's rows (50 px settings rows, 64 px table rows).
    #[default]
    Comfortable,
    /// Tighter rows (40 / 52 px rows, 34 px sidebar items, smaller row
    /// thumbnails) for long lists on desktop.
    Compact,
}

impl Density {
    /// `comfortable` or `compact`, as this density asks.
    #[must_use]
    pub const fn pick(self, comfortable: f32, compact: f32) -> f32 {
        match self {
            Self::Comfortable => comfortable,
            Self::Compact => compact,
        }
    }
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

/// Which keyboard conventions shortcuts follow: Apple keyboards take the
/// Command key (⌘) where others take Control. The app sets it from the
/// operating system istmo's `DeviceInfo` reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ShortcutKeys {
    /// Control (`Ctrl+K`): Windows, Linux, Android, the web.
    #[default]
    Standard,
    /// Command (`⌘K`): macOS, iPadOS and iOS.
    Apple,
}

impl ShortcutKeys {
    /// The keyboard conventions of `os` (`std::env::consts::OS` names, as
    /// istmo's `DeviceInfo::os_name` gives them).
    #[must_use]
    pub fn of_os(os: &str) -> Self {
        match os {
            "macos" | "ios" => Self::Apple,
            _ => Self::Standard,
        }
    }

    /// Whether `modifiers` are exactly this platform's command modifier
    /// (Shift aside): `⌘` on Apple keyboards, `Ctrl` elsewhere.
    #[must_use]
    pub fn command(self, modifiers: Modifiers) -> bool {
        let others = Modifiers::ALT
            | match self {
                Self::Standard => Modifiers::META,
                Self::Apple => Modifiers::CONTROL,
            };
        let command = match self {
            Self::Standard => modifiers.contains(Modifiers::CONTROL),
            Self::Apple => modifiers.contains(Modifiers::META),
        };
        command && !modifiers.intersects(others)
    }

    /// Whether `modifiers` hold no command, control or option key (Shift
    /// aside): a plain key press.
    #[must_use]
    pub const fn plain(modifiers: Modifiers) -> bool {
        !modifiers.intersects(
            Modifiers::CONTROL
                .union(Modifiers::ALT)
                .union(Modifiers::META),
        )
    }

    /// How `key` pressed with the command modifier is written: `⌘K` or
    /// `Ctrl+K`.
    #[must_use]
    pub fn command_label(self, key: &str) -> String {
        match self {
            Self::Apple => format!("\u{2318}{key}"),
            Self::Standard => format!("{}+{key}", istmo_i18n::t!("uikit-key-control")),
        }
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
    /// Insets to keep content out of: istmo's
    /// `SafeAreaInsets::padding()` (system bars and display cutout), in
    /// logical px.
    pub safe_area: Insets,
    /// Height of the on-screen keyboard above the window's bottom edge, in
    /// logical px; `0` while it is hidden. istmo's `SafeAreaInsets::ime`
    /// bottom, published on every frame of the keyboard's animation. It
    /// covers the bottom safe area when shown.
    pub keyboard: f32,
    /// Row density of dense views.
    pub density: Density,
    /// Input model.
    pub pointer: Pointer,
    /// Keyboard conventions of shortcuts.
    pub shortcut_keys: ShortcutKeys,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            system_appearance: None,
            text_scale: 1.,
            reduced_motion: false,
            high_contrast: false,
            safe_area: Insets::default(),
            keyboard: 0.,
            density: Density::Comfortable,
            pointer: Pointer::TouchIos,
            shortcut_keys: ShortcutKeys::Standard,
        }
    }
}

impl Environment {
    /// Smallest and largest text multipliers the layouts are drawn for.
    pub const TEXT_SCALE_RANGE: (f32, f32) = (0.85, 2.);

    /// The density rows are drawn at in a `class` window: the user's
    /// [`Self::density`] with a mouse on a medium or expanded window,
    /// [`Density::Comfortable`] on phones and touch screens.
    #[must_use]
    pub const fn row_density(&self, class: crate::responsive::WidthClass) -> Density {
        match (self.pointer, class) {
            (
                Pointer::Fine,
                crate::responsive::WidthClass::Medium | crate::responsive::WidthClass::Expanded,
            ) => self.density,
            (Pointer::Fine, crate::responsive::WidthClass::Compact)
            | (Pointer::TouchIos | Pointer::TouchAndroid, _) => Density::Comfortable,
        }
    }

    /// Bottom inset content must clear: the keyboard while it is up, the
    /// safe area otherwise.
    #[must_use]
    pub const fn bottom_clear(&self) -> f32 {
        self.safe_area.bottom.max(self.keyboard_height())
    }

    /// Whether the on-screen keyboard covers more than the bottom safe
    /// area (the tab bar steps aside, fields scroll above it).
    #[must_use]
    pub const fn keyboard_up(&self) -> bool {
        self.keyboard_height() > self.safe_area.bottom
    }

    /// [`Self::keyboard`], non-finite and negative values read as `0`.
    #[must_use]
    pub const fn keyboard_height(&self) -> f32 {
        if self.keyboard.is_finite() {
            self.keyboard.max(0.)
        } else {
            0.
        }
    }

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
    crate::keyboard::use_provide_active_field();
    use_provide_context(|| State::create(initial))
}

/// Insets an ancestor already keeps content out of, so a nested
/// [`SafeArea`] pads only the rest. [`crate::AppShell`] provides it for
/// the bottom edge (its tab bar and keyboard spacer).
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ConsumedInsets(pub(crate) State<Insets>);

/// Marks `insets` as handled for the subtree of the calling component.
pub(crate) fn use_consume_insets(insets: Insets) {
    let mut consumed = use_provide_context(|| ConsumedInsets(State::create(insets)));
    if *consumed.0.peek() != insets {
        consumed.0.set(insets);
    }
}

/// What ancestors already keep content out of.
pub(crate) fn use_consumed_insets() -> Insets {
    try_consume_context::<ConsumedInsets>().map_or_else(Insets::default, |insets| *insets.0.read())
}

/// The density rows are drawn at here ([`Environment::row_density`] for
/// the width class in force).
#[must_use]
pub fn use_row_density() -> Density {
    use_environment().row_density(crate::responsive::use_width_class())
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
///
/// The bottom edge also keeps clear of the on-screen keyboard. Insets an
/// ancestor already handles ([`crate::AppShell`]'s tab bar) are not added
/// twice.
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
        let environment = use_environment();
        let consumed = use_consumed_insets();
        let insets = Insets {
            top: environment.safe_area.top - consumed.top,
            right: environment.safe_area.right - consumed.right,
            // Content keeps clear of the keyboard as if the window resized.
            bottom: environment.bottom_clear() - consumed.bottom,
            left: environment.safe_area.left - consumed.left,
        };
        let pick = |on: bool, value: f32| if on { value.max(0.) } else { 0. };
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
