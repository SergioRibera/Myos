//! App-level navigation that adapts to the width class: the floating tab
//! bar on phones, a rail on medium widths, the sidebar on desktop; plus
//! underline tabs and list / detail split views.

use std::borrow::Cow;

use freya::prelude::*;

use super::Action;
use super::badge::Badge;
use super::nav::{CenterAction, TabBar, TabItem};
use super::press::use_press;
use crate::environment::{Insets, use_consume_insets, use_environment, use_row_density};
use crate::icon::{Icon, IconName};
use crate::motion::use_press_fill;
use crate::responsive::{WidthClass, use_width_class};
use crate::theme::{Appearance, use_theme};
use crate::tokens::{Dimen, Radius, Space, Stroke, TextRole, TextRoleExt};

/// The Myos lockup (symbol and wordmark) in the colors of the current
/// appearance: carbón with the deep lime head on light, chalk with the
/// lime head on dark.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Logo {
    height: f32,
    symbol_only: bool,
    on: Option<Appearance>,
}

impl Logo {
    /// Lockup `height` px tall (the sidebar uses 38).
    #[must_use]
    pub const fn new(height: f32) -> Self {
        Self {
            height,
            symbol_only: false,
            on: None,
        }
    }

    /// Draw for a ground of `appearance` whatever the theme (the logo on
    /// the carbón badge of a QR code).
    #[must_use]
    pub const fn on(mut self, appearance: Appearance) -> Self {
        self.on = Some(appearance);
        self
    }

    /// The symbol alone (rail, collapsed headers).
    #[must_use]
    pub const fn symbol(mut self) -> Self {
        self.symbol_only = true;
        self
    }
}

impl Component for Logo {
    fn render(&self) -> impl IntoElement {
        let theme = use_theme().appearance;
        let appearance = self.on.unwrap_or(theme);
        macro_rules! brand {
            ($file:literal) => {
                include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/brand/", $file))
                    as &'static [u8]
            };
        }
        let (svg, ratio): (&'static [u8], f32) = match (appearance, self.symbol_only) {
            (Appearance::Light, false) => (brand!("myos-horizontal-color.svg"), 666. / 211.),
            (Appearance::Dark, false) => (brand!("myos-horizontal-reversed.svg"), 666. / 211.),
            (Appearance::Light, true) => (brand!("myos-symbol-color.svg"), 1.),
            (Appearance::Dark, true) => (brand!("myos-symbol-reversed.svg"), 1.),
        };
        SvgViewer::new(svg)
            .width(Size::px(self.height * ratio))
            .height(Size::px(self.height))
    }
}

/// One place the app can go. The same list feeds the tab bar, the rail and
/// the sidebar; [`Self::in_tab_bar`] marks the few that fit on a phone.
#[derive(Clone, PartialEq)]
pub struct Destination {
    icon: IconName,
    label: Cow<'static, str>,
    active: bool,
    badge: Option<u32>,
    in_tab_bar: bool,
    tone_excess: bool,
    on_press: Option<Action>,
}

impl Destination {
    /// Destination shown everywhere but the tab bar.
    #[must_use]
    pub fn new(icon: IconName, label: impl Into<Cow<'static, str>>) -> Self {
        Self {
            icon,
            label: label.into(),
            active: false,
            badge: None,
            in_tab_bar: false,
            tone_excess: false,
            on_press: None,
        }
    }

    /// The current destination.
    #[must_use]
    pub const fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Count that needs attention ("Alertas 5").
    #[must_use]
    pub const fn badge(mut self, count: u32) -> Self {
        self.badge = Some(count);
        self
    }

    /// Also a tab of the phone's tab bar.
    #[must_use]
    pub const fn in_tab_bar(mut self) -> Self {
        self.in_tab_bar = true;
        self
    }

    /// Destructive item ("Borrar cuenta" in the settings index).
    #[must_use]
    pub const fn destructive(mut self) -> Self {
        self.tone_excess = true;
        self
    }

    /// Navigate here.
    #[must_use]
    pub fn on_press(mut self, on_press: impl Into<Action>) -> Self {
        self.on_press = Some(on_press.into());
        self
    }

    fn tab(&self) -> TabItem {
        let tab = TabItem::new(self.icon, self.label.clone()).active(self.active);
        match &self.on_press {
            Some(on_press) => tab.on_press(on_press.clone()),
            None => tab,
        }
    }
}

/// Row of the [`Sidebar`]: icon, label, optional badge.
#[derive(Clone, PartialEq)]
struct SidebarItem(Destination);

impl Component for SidebarItem {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let item = &self.0;
        let (fill, ink, icon, weight) = if item.active {
            (palette.nav_selected, palette.ink, palette.accent, 700)
        } else if press.active() {
            (
                palette.nav_selected,
                palette.ink_muted,
                palette.ink_muted,
                600,
            )
        } else {
            (
                palette.nav_selected.with_a(0),
                palette.ink_muted,
                palette.ink_muted,
                600,
            )
        };
        let (ink, icon) = if item.tone_excess {
            (palette.excess, palette.excess)
        } else {
            (ink, icon)
        };
        let body = rect()
            .width(Size::fill())
            .height(Size::px(
                TextRole::BodyStrong.control_height(use_row_density().pick(Dimen::NAV_ITEM, 34.)),
            ))
            .padding((0., Space::MD))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .spacing(Space::MD)
            .corner_radius(Radius::NAV_ITEM)
            .background(use_press_fill(fill))
            .border(press.focus_border(palette.accent, true))
            .child(Icon::new(item.icon).size(22.).color(icon))
            .child(
                label()
                    .width(Size::flex(1.))
                    .text(item.label.clone())
                    .text_role(TextRole::Body)
                    .font_weight(weight)
                    .color(ink)
                    .max_lines(1)
                    .text_overflow(TextOverflow::Ellipsis),
            )
            .maybe_child(item.badge.map(Badge::new))
            .a11y_builder({
                let active = item.active;
                move |node| node.set_selected(active)
            });
        press.wire(body, AccessibilityRole::Link, true, item.on_press.as_ref())
    }
}

/// Desktop navigation (248 px): logo, an optional context line
/// (plan and organization), the destinations, and a footer (sync status or
/// the signed-in professional).
#[derive(Clone, PartialEq)]
pub struct Sidebar {
    destinations: Vec<Destination>,
    context: Option<Cow<'static, str>>,
    footer: Option<Element>,
}

impl Sidebar {
    /// Sidebar listing `destinations` in order.
    #[must_use]
    pub const fn new(destinations: Vec<Destination>) -> Self {
        Self {
            destinations,
            context: None,
            footer: None,
        }
    }

    /// Line under the logo: plan and organization.
    #[must_use]
    pub fn context(mut self, context: impl Into<Cow<'static, str>>) -> Self {
        self.context = Some(context.into());
        self
    }

    /// Element pinned to the bottom.
    #[must_use]
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_element());
        self
    }
}

impl Component for Sidebar {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let header = rect()
            .padding((32., Space::MD, 0., Space::MD))
            .spacing(Space::SM)
            .child(Logo::new(38.))
            .maybe_child(self.context.as_ref().map(|context| {
                label()
                    .text(context.to_uppercase())
                    .text_role(TextRole::Label)
                    .color(palette.ink_subtle)
                    .max_lines(1)
            }));
        rect()
            .width(Size::px(Dimen::SIDEBAR))
            .height(Size::fill())
            .padding((0., Space::LG, Space::LG, Space::LG))
            .content(Content::flex())
            .background(palette.sidebar)
            .border(
                Border::new()
                    .fill(palette.line)
                    .width((0., Stroke::HAIRLINE, 0., 0.))
                    .alignment(BorderAlignment::Inner),
            )
            .child(header)
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::flex(1.))
                    .padding((Space::XXL, 0., 0., 0.))
                    .spacing(Space::XS)
                    .a11y_role(AccessibilityRole::Navigation)
                    .children(
                        self.destinations
                            .iter()
                            .cloned()
                            .map(|item| SidebarItem(item).into_element()),
                    ),
            )
            .maybe_child(self.footer.clone())
    }
}

/// Item of the [`NavRail`]: icon in a pill when active, label below.
#[derive(Clone, PartialEq)]
struct RailItem(Destination);

impl Component for RailItem {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let item = &self.0;
        let (pill, icon, ink, weight) = if item.active {
            (palette.nav_selected, palette.accent, palette.ink, 700)
        } else if press.active() {
            (
                palette.nav_selected,
                palette.ink_muted,
                palette.ink_muted,
                600,
            )
        } else {
            (
                palette.nav_selected.with_a(0),
                palette.ink_subtle,
                palette.ink_subtle,
                600,
            )
        };
        let badge_dot = item.badge.filter(|count| *count > 0).map(|_| {
            rect()
                .position(Position::new_absolute().top(2.).right(14.))
                .width(Size::px(8.))
                .height(Size::px(8.))
                .corner_radius(4.)
                .background(palette.excess)
        });
        let body = rect()
            .width(Size::px(Dimen::RAIL))
            .padding((Space::XS, 0.))
            .cross_align(Alignment::Center)
            .spacing(Space::XS)
            .border(press.focus_border(palette.accent, true))
            .child(
                rect()
                    .width(Size::px(56.))
                    .height(Size::px(32.))
                    .center()
                    .corner_radius(16.)
                    .background(use_press_fill(pill))
                    .child(Icon::new(item.icon).color(icon))
                    .maybe_child(badge_dot),
            )
            .child(
                label()
                    .width(Size::fill())
                    .text(item.label.clone())
                    .text_role(TextRole::Label)
                    .letter_spacing(0.)
                    .font_weight(weight)
                    .text_align(TextAlign::Center)
                    .color(ink)
                    .max_lines(1)
                    .text_overflow(TextOverflow::Ellipsis),
            )
            .a11y_builder({
                let active = item.active;
                move |node| node.set_selected(active)
            });
        press.wire(body, AccessibilityRole::Link, true, item.on_press.as_ref())
    }
}

/// Medium-width navigation: a column of icons with short labels, the
/// register action on top.
#[derive(Clone, PartialEq)]
pub struct NavRail {
    destinations: Vec<Destination>,
    center: Option<(Cow<'static, str>, Action)>,
}

impl NavRail {
    /// Rail listing `destinations` in order.
    #[must_use]
    pub const fn new(destinations: Vec<Destination>) -> Self {
        Self {
            destinations,
            center: None,
        }
    }

    /// The register action; `label` is its accessible name.
    #[must_use]
    pub fn center_action(
        mut self,
        label: impl Into<Cow<'static, str>>,
        on_press: impl Into<Action>,
    ) -> Self {
        self.center = Some((label.into(), on_press.into()));
        self
    }
}

impl Component for NavRail {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        rect()
            .width(Size::px(Dimen::RAIL))
            .height(Size::fill())
            .padding((Space::XXL, 0.))
            .cross_align(Alignment::Center)
            .spacing(Space::MD)
            .background(palette.sidebar)
            .border(
                Border::new()
                    .fill(palette.line)
                    .width((0., Stroke::HAIRLINE, 0., 0.))
                    .alignment(BorderAlignment::Inner),
            )
            .a11y_role(AccessibilityRole::Navigation)
            .content(Content::flex())
            .child(Logo::new(32.).symbol())
            .maybe_child(
                self.center
                    .clone()
                    .map(|(name, on_press)| CenterAction { name, on_press }),
            )
            .child(
                ScrollView::new()
                    .width(Size::fill())
                    .height(Size::flex(1.))
                    .child(
                        rect().width(Size::fill()).spacing(Space::XS).children(
                            self.destinations
                                .iter()
                                .cloned()
                                .map(|item| RailItem(item).into_element()),
                        ),
                    ),
            )
    }
}

/// One tab of [`UnderlineTabs`].
#[derive(Clone, PartialEq)]
pub struct UnderlineTab {
    label: Cow<'static, str>,
    active: bool,
    locked: bool,
    on_press: Option<Action>,
}

impl UnderlineTab {
    /// Tab reading `label`.
    #[must_use]
    pub fn new(label: impl Into<Cow<'static, str>>) -> Self {
        Self {
            label: label.into(),
            active: false,
            locked: false,
            on_press: None,
        }
    }

    /// The tab on screen.
    #[must_use]
    pub const fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Content the user cannot see (data not shared): a lock before the
    /// label, still pressable to explain why.
    #[must_use]
    pub const fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }

    /// Show this tab.
    #[must_use]
    pub fn on_press(mut self, on_press: impl Into<Action>) -> Self {
        self.on_press = Some(on_press.into());
        self
    }
}

impl Component for UnderlineTab {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let ink = if self.active || press.active() {
            palette.ink
        } else {
            palette.ink_subtle
        };
        let underline = if self.active {
            palette.ink
        } else {
            palette.ink.with_a(0)
        };
        let body = rect()
            .height(Size::px(Dimen::ICON_BUTTON))
            .padding((0., 2.))
            .child(
                rect()
                    .height(Size::fill())
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(6.)
                    .border(
                        Border::new()
                            .fill(use_press_fill(underline))
                            .width((0., 0., 3., 0.))
                            .alignment(BorderAlignment::Inner),
                    )
                    .maybe_child(
                        self.locked
                            .then(|| Icon::new(IconName::Lock).size(14.).color(ink)),
                    )
                    .child(
                        label()
                            .text(self.label.clone())
                            .text_role(TextRole::Body)
                            .font_weight(if self.active { 700 } else { 600 })
                            .color(ink)
                            .max_lines(1),
                    ),
            )
            .border(press.focus_border(palette.accent, true))
            .a11y_builder({
                let active = self.active;
                move |node| node.set_selected(active)
            });
        press.wire(body, AccessibilityRole::Tab, true, self.on_press.as_ref())
    }
}

/// Text tabs over a hairline (client view: Resumen · Entrenamiento ·
/// Cuerpo · Dieta · Notas).
#[derive(Clone, PartialEq, Default)]
pub struct UnderlineTabs {
    tabs: Vec<UnderlineTab>,
}

impl UnderlineTabs {
    /// Empty row.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a tab.
    #[must_use]
    pub fn tab(mut self, tab: UnderlineTab) -> Self {
        self.tabs.push(tab);
        self
    }
}

impl Component for UnderlineTabs {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        rect()
            .width(Size::fill())
            .height(Size::px(Dimen::ICON_BUTTON))
            .border(
                Border::new()
                    .fill(palette.line)
                    .width((0., 0., Stroke::HAIRLINE, 0.))
                    .alignment(BorderAlignment::Inner),
            )
            .a11y_role(AccessibilityRole::TabList)
            // Tabs past the edge scroll into reach.
            .child(
                ScrollView::new()
                    .direction(Direction::Horizontal)
                    .show_scrollbar(false)
                    .width(Size::fill())
                    .height(Size::fill())
                    .spacing(Space::XXXL)
                    .children(self.tabs.iter().cloned().map(IntoElement::into_element)),
            )
    }
}

/// Which pane a [`SplitView`] shows when only one fits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PaneFocus {
    /// The list (nothing chosen yet).
    #[default]
    List,
    /// The chosen item.
    Detail,
}

/// List / detail (and an optional third pane) that collapses with the
/// width class: one pane on phones (the focused one), list and detail on
/// medium widths, all three on desktop.
#[derive(Clone, PartialEq)]
pub struct SplitView {
    list: Element,
    detail: Element,
    aside: Option<Element>,
    focus: PaneFocus,
    list_width: f32,
    aside_width: Option<f32>,
}

impl SplitView {
    /// Split of `list` and `detail`.
    #[must_use]
    pub fn new(list: impl IntoElement, detail: impl IntoElement) -> Self {
        Self {
            list: list.into_element(),
            detail: detail.into_element(),
            aside: None,
            focus: PaneFocus::List,
            list_width: 260.,
            aside_width: None,
        }
    }

    /// Width of the third pane (default: it shares the room with the
    /// detail).
    #[must_use]
    pub const fn aside_width(mut self, width: f32) -> Self {
        self.aside_width = Some(width);
        self
    }

    /// Third pane, shown only at [`WidthClass::Expanded`] (the client's
    /// map next to the alert, settings detail next to the index).
    #[must_use]
    pub fn aside(mut self, aside: impl IntoElement) -> Self {
        self.aside = Some(aside.into_element());
        self
    }

    /// Pane shown when only one fits.
    #[must_use]
    pub const fn focus(mut self, focus: PaneFocus) -> Self {
        self.focus = focus;
        self
    }

    /// Width of the list pane when side by side (default 260, the
    /// settings index; alert lists use 520).
    #[must_use]
    pub const fn list_width(mut self, width: f32) -> Self {
        self.list_width = width;
        self
    }
}

impl Component for SplitView {
    fn render(&self) -> impl IntoElement {
        let class = use_width_class();
        let pane = |element: &Element| {
            rect()
                .width(Size::flex(1.))
                .height(Size::fill())
                .child(element.clone())
        };
        let list = rect()
            .width(Size::px(self.list_width))
            .height(Size::fill())
            .child(self.list.clone());
        let row = rect()
            .expanded()
            .horizontal()
            .content(Content::flex())
            .spacing(Space::LG);
        match class {
            WidthClass::Compact => rect().expanded().child(match self.focus {
                PaneFocus::List => self.list.clone(),
                PaneFocus::Detail => self.detail.clone(),
            }),
            WidthClass::Medium => row.child(list).child(pane(&self.detail)),
            WidthClass::Expanded => {
                row.child(list)
                    .child(pane(&self.detail))
                    .maybe_child(self.aside.as_ref().map(|aside| {
                        self.aside_width.map_or_else(
                            || pane(aside),
                            |width| {
                                rect()
                                    .width(Size::px(width))
                                    .height(Size::fill())
                                    .child(aside.clone())
                            },
                        )
                    }))
            }
        }
    }
}

/// Root layout of the app: content plus the navigation its width class
/// calls for (floating tab bar, rail or sidebar).
///
/// While the on-screen keyboard is up the content ends at its top edge and the tab bar steps
/// aside; screens inside pad only the insets the shell leaves to them
/// ([`crate::SafeArea`] with [`crate::Edges::ALL`] is safe to use).
#[derive(Clone, PartialEq)]
pub struct AppShell {
    destinations: Vec<Destination>,
    center: Option<(Cow<'static, str>, Action)>,
    context: Option<Cow<'static, str>>,
    footer: Option<Element>,
    content: Element,
}

impl AppShell {
    /// Shell around `content`.
    #[must_use]
    pub fn new(destinations: Vec<Destination>, content: impl IntoElement) -> Self {
        Self {
            destinations,
            center: None,
            context: None,
            footer: None,
            content: content.into_element(),
        }
    }

    /// The register action (tab bar center, top of the rail). The sidebar
    /// leaves it to the page header.
    #[must_use]
    pub fn center_action(
        mut self,
        label: impl Into<Cow<'static, str>>,
        on_press: impl Into<Action>,
    ) -> Self {
        self.center = Some((label.into(), on_press.into()));
        self
    }

    /// Sidebar context line.
    #[must_use]
    pub fn context(mut self, context: impl Into<Cow<'static, str>>) -> Self {
        self.context = Some(context.into());
        self
    }

    /// Sidebar footer.
    #[must_use]
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_element());
        self
    }
}

impl Component for AppShell {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let class = use_width_class();
        let environment = use_environment();
        let keyboard_up = environment.keyboard_up();
        // While the keyboard is up a spacer as tall as it stands in for the
        // window resize the platform does not do; the tab bar steps aside.
        let keyboard = keyboard_up.then(|| {
            rect()
                .width(Size::fill())
                .height(Size::px(environment.keyboard_height()))
        });
        // On phones the tab bar (or the keyboard spacer) covers the bottom
        // safe area; wider, only the keyboard spacer does.
        use_consume_insets(Insets {
            bottom: match (class, keyboard_up) {
                (_, true) | (WidthClass::Compact, false) => environment.bottom_clear(),
                (WidthClass::Medium | WidthClass::Expanded, false) => 0.,
            },
            ..Insets::default()
        });
        let content = rect()
            .width(Size::flex(1.))
            .height(Size::fill())
            .content(Content::flex())
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::flex(1.))
                    .child(self.content.clone()),
            )
            .maybe_child(keyboard.clone());
        match class {
            WidthClass::Compact => {
                let tabs = self
                    .destinations
                    .iter()
                    .filter(|item| item.in_tab_bar)
                    .fold(TabBar::new(), |bar, item| bar.tab(item.tab()));
                let tabs = match self.center.clone() {
                    Some((name, on_press)) => tabs.center_action(name, on_press),
                    None => tabs,
                };
                rect()
                    .expanded()
                    .content(Content::flex())
                    .background(palette.ground)
                    .child(
                        rect()
                            .width(Size::fill())
                            .height(Size::flex(1.))
                            .child(self.content.clone()),
                    )
                    .maybe_child((!keyboard_up).then_some(tabs))
                    .maybe_child(keyboard)
            }
            WidthClass::Medium => {
                let rail = NavRail::new(self.destinations.clone());
                let rail = match self.center.clone() {
                    Some((name, on_press)) => rail.center_action(name, on_press),
                    None => rail,
                };
                rect()
                    .expanded()
                    .horizontal()
                    .content(Content::flex())
                    .background(palette.ground)
                    .child(rail)
                    .child(content)
            }
            WidthClass::Expanded => {
                let sidebar = Sidebar::new(self.destinations.clone());
                let sidebar = match &self.context {
                    Some(line) => sidebar.context(line.clone()),
                    None => sidebar,
                };
                let sidebar = match &self.footer {
                    Some(footer) => sidebar.footer(footer.clone()),
                    None => sidebar,
                };
                rect()
                    .expanded()
                    .horizontal()
                    .content(Content::flex())
                    .background(palette.ground)
                    .child(sidebar)
                    .child(content)
            }
        }
    }
}
