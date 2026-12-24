//! Surfaces above the screen: bottom sheets, dialogs, toasts, and the
//! "¿por qué?" explanation sheet. No shadows: a 62 % scrim and a lighter
//! surface carry the elevation.
//!
//! Every overlay keeps clear of the safe area and of the on-screen
//! keyboard, centers itself from measured sizes (not layout alignment) and
//! never grows past the room it has: bodies scroll, actions stay in view.

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use freya::prelude::*;

use super::Action;
use super::button::{Button, ButtonKind, ButtonSize};
use super::chip::Chip;
use super::icon_button::{IconButton, IconButtonKind};
use super::layout::strut;
use crate::environment::{Environment, use_environment};
use crate::icon::{Icon, IconName};
use crate::keyboard::ScrollArea;
use crate::motion::{tween, use_fade_on_change};
use crate::responsive::{WidthClass, use_width_class};
use crate::theme::use_theme;
use crate::tokens::{Motion, Radius, Space, TextRole, TextRoleExt};

/// Where an overlay draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Presentation {
    /// Over the whole window, on the overlay layer.
    #[default]
    Overlay,
    /// Filling its parent: previews, galleries and tests. Sheets start
    /// settled instead of rising.
    Inline,
}

/// Open overlays by registration id, with how each is dismissed.
type OverlayEntries = Rc<RefCell<Vec<(u64, Option<Action>)>>>;

/// The dialogs and sheets open over the window, innermost last.
///
/// The app's back handling asks it first: the system back closes the
/// innermost overlay, and Escape (which only the innermost overlay
/// answers, itself) must not also navigate. Provided once at the root with
/// [`use_provide_overlays`]; without it overlays work the same and nothing
/// is tracked.
#[derive(Clone)]
pub struct Overlays {
    entries: OverlayEntries,
    next: Rc<std::cell::Cell<u64>>,
    open: State<usize>,
}

impl PartialEq for Overlays {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.entries, &other.entries)
    }
}

impl Overlays {
    /// How many overlays are open (reactive: read it in a render or an
    /// effect to follow it).
    #[must_use]
    pub fn open(&self) -> usize {
        *self.open.read()
    }

    /// Whether an overlay is open now (not reactive).
    #[must_use]
    pub fn is_open(&self) -> bool {
        !self.entries.borrow().is_empty()
    }

    /// Dismiss the innermost overlay, when it can be dismissed.
    pub fn dismiss_top(&self) {
        let top = self
            .entries
            .borrow()
            .last()
            .and_then(|(_, dismiss)| dismiss.clone());
        if let Some(dismiss) = top {
            dismiss.call();
        }
    }
}

/// Track the overlays opened under this component (call once at the
/// root).
#[must_use]
pub fn use_provide_overlays() -> Overlays {
    use_provide_context(|| Overlays {
        entries: Rc::default(),
        next: Rc::default(),
        open: State::create(0),
    })
}

/// The overlays tracked at the root, if it tracks them.
#[must_use]
pub fn use_overlays() -> Option<Overlays> {
    try_consume_context::<Overlays>()
}

/// An overlay's place among the open ones.
#[derive(Clone)]
struct OverlayEntry {
    tracked: Option<(Overlays, u64)>,
}

impl OverlayEntry {
    /// Whether this overlay is the innermost open one: only that one
    /// answers Escape, so a dialog over a sheet closes alone. Untracked
    /// overlays (no root tracker, inline previews) answer it themselves.
    fn is_top(&self) -> bool {
        self.tracked.as_ref().is_none_or(|(overlays, id)| {
            overlays
                .entries
                .borrow()
                .last()
                .is_some_and(|(top, _)| top == id)
        })
    }
}

/// Where a component draws among the open overlays: in one of them, or in
/// the page under them all.
#[derive(Clone)]
pub(super) struct OverlayPlace {
    entry: Option<OverlayEntry>,
    overlays: Option<Overlays>,
}

/// The place of the component that calls this hook.
pub(super) fn use_overlay_place() -> OverlayPlace {
    use_hook(|| OverlayPlace {
        entry: try_consume_context::<OverlayEntry>(),
        overlays: try_consume_context::<Overlays>(),
    })
}

impl OverlayPlace {
    /// Whether an overlay opened over it now: a press at its position is
    /// for that overlay.
    pub(super) fn is_covered(&self) -> bool {
        self.entry.as_ref().map_or_else(
            || self.overlays.as_ref().is_some_and(Overlays::is_open),
            |entry| !entry.is_top(),
        )
    }
}

/// Register the overlay rendering this hook while it is mounted (window
/// overlays only: inline previews are not open over anything).
fn use_overlay_entry(presentation: Presentation, on_dismiss: Option<&Action>) -> OverlayEntry {
    let overlays = use_overlays().filter(|_| presentation == Presentation::Overlay);
    let id = use_hook({
        let overlays = overlays.clone();
        move || {
            overlays.map(|mut overlays| {
                let id = overlays.next.get();
                overlays.next.set(id + 1);
                overlays.entries.borrow_mut().push((id, None));
                let count = overlays.entries.borrow().len();
                overlays.open.set(count);
                id
            })
        }
    });
    if let (Some(overlays), Some(id)) = (&overlays, id)
        && let Some(entry) = overlays
            .entries
            .borrow_mut()
            .iter_mut()
            .find(|(entry, _)| *entry == id)
    {
        entry.1 = on_dismiss.cloned();
    }
    let entry = use_provide_context(|| OverlayEntry {
        tracked: overlays.clone().zip(id),
    });
    use_drop(move || {
        if let (Some(mut overlays), Some(id)) = (overlays, id) {
            overlays
                .entries
                .borrow_mut()
                .retain(|(entry, _)| *entry != id);
            let count = overlays.entries.borrow().len();
            overlays.open.set(count);
        }
    });
    entry
}

/// Full-size layer under an overlay: a dimming layer at `dim` opacity under
/// the overlay's children, closing on press, reporting its area.
fn scrim(
    presentation: Presentation,
    on_dismiss: Option<Action>,
    mut frame: State<Area>,
    dim: f32,
) -> Rect {
    let palette = use_theme().palette;
    let layer = match presentation {
        Presentation::Overlay => rect()
            .layer(Layer::Overlay)
            .position(Position::new_global().top(0.).left(0.))
            .width(Size::window_percent(100.))
            .height(Size::window_percent(100.)),
        Presentation::Inline => rect()
            .position(Position::new_absolute().top(0.).left(0.))
            .width(Size::percent(100.))
            .height(Size::percent(100.)),
    };
    layer
        .on_sized(move |e: Event<SizedEventData>| frame.set_if_modified(e.area))
        .maybe(on_dismiss.is_some(), |el| {
            el.on_press(move |e: Event<PressEventData>| {
                e.stop_propagation();
                if let Some(on_dismiss) = &on_dismiss {
                    on_dismiss.call();
                }
            })
        })
        .child(
            rect()
                .position(Position::new_absolute().top(0.).left(0.))
                .width(Size::percent(100.))
                .height(Size::percent(100.))
                .background(palette.scrim)
                .opacity(dim),
        )
}

/// Layer offset of an overlay's panel: Freya paints by depth, and the panel
/// must cover the dimming layer next to it.
const PANEL_LAYER: i16 = 1;

/// Edges a floating panel keeps away from: the safe area and the keyboard
/// plus a margin (20 px on phones, 24 wider).
struct Room {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

impl Room {
    fn new(frame: Area, environment: &Environment, margin: f32) -> Self {
        let insets = environment.safe_area;
        let left = insets.left.max(0.) + margin;
        let right = insets.right.max(0.) + margin;
        let top = insets.top.max(0.) + margin;
        let bottom = environment.bottom_clear() + margin;
        Self {
            left,
            top,
            width: (frame.width() - left - right).max(0.),
            height: (frame.height() - top - bottom).max(0.),
        }
    }
}

/// A panel centered in its [`Room`]: optional pinned header, a body that
/// scrolls once the panel would outgrow the room, and a pinned footer (the
/// actions). Used by [`Dialog`] and by [`Sheet`] wider than a phone.
#[derive(Clone, PartialEq)]
struct FloatingPanel {
    header: Option<Element>,
    body: Vec<Element>,
    footer: Option<Element>,
    max_width: f32,
    role: AccessibilityRole,
    presentation: Presentation,
    on_dismiss: Option<Action>,
}

/// Inner padding and gap of a [`FloatingPanel`].
const PANEL_PADDING: f32 = Space::XXL;

impl Component for FloatingPanel {
    fn render(&self) -> impl IntoElement {
        let entry = use_overlay_entry(self.presentation, self.on_dismiss.as_ref());
        let palette = use_theme().palette;
        let environment = use_environment();
        let compact = use_width_class() == WidthClass::Compact;
        let frame = use_state(Area::default);
        let mut header_height = use_state(|| 0f32);
        let mut body_height = use_state(|| 0f32);
        let mut footer_height = use_state(|| 0f32);
        let opacity = use_fade_on_change(&(), 0.);
        let room = Room::new(
            *frame.read(),
            &environment,
            if compact { Space::XL } else { Space::XXL },
        );
        let width = self.max_width.min(room.width);
        let sections = 1 + usize::from(self.header.is_some()) + usize::from(self.footer.is_some());
        #[expect(clippy::cast_precision_loss, reason = "at most three sections")]
        let gaps = Space::LG * (sections - 1) as f32;
        let fixed = PANEL_PADDING.mul_add(2., *header_height.read() + *footer_height.read() + gaps);
        let body_room = (room.height - fixed).max(0.);
        let measured = frame.read().width() > 0. && *body_height.read() > 0.;
        let body_view = if measured {
            body_height.read().min(body_room)
        } else {
            body_room
        };
        let panel_height = fixed + body_view;
        // Whole pixels: the measured body and the room differ by rounding
        // when everything fits.
        let overflows = measured && *body_height.read() > body_room + 1.;
        let left = room.left + (room.width - width).max(0.) / 2.;
        let top = room.top + (room.height - panel_height).max(0.) / 2.;
        let on_escape = self.on_dismiss.clone();
        let panel = rect()
            .position(Position::new_absolute().top(top).left(left))
            .layer(PANEL_LAYER)
            .width(Size::px(width))
            .padding(PANEL_PADDING)
            .spacing(Space::LG)
            .corner_radius(Radius::CARD)
            .background(palette.surface)
            .color(palette.ink)
            .opacity(if measured { opacity } else { 0. })
            .a11y_role(self.role)
            .on_press(|e: Event<PressEventData>| e.stop_propagation())
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                if e.key == Key::Named(NamedKey::Escape)
                    && entry.is_top()
                    && let Some(on_escape) = &on_escape
                {
                    on_escape.call();
                }
            })
            .maybe_child(self.header.clone().map(|header| {
                rect()
                    .width(Size::fill())
                    .on_sized(move |e: Event<SizedEventData>| {
                        header_height.set_if_modified(e.area.height());
                    })
                    .child(header)
            }))
            .child(
                ScrollArea::new()
                    .width(Size::fill())
                    .height(Size::px(body_view))
                    .scrollbar(overflows)
                    .child(
                        rect()
                            .width(Size::fill())
                            .spacing(Space::LG)
                            .on_sized(move |e: Event<SizedEventData>| {
                                body_height.set_if_modified(e.area.height());
                            })
                            .children(self.body.clone()),
                    ),
            )
            .maybe_child(self.footer.clone().map(|footer| {
                rect()
                    .width(Size::fill())
                    .on_sized(move |e: Event<SizedEventData>| {
                        footer_height.set_if_modified(e.area.height());
                    })
                    .child(footer)
            }));
        scrim(self.presentation, self.on_dismiss.clone(), frame, opacity).child(panel)
    }
}

/// A resting height of a phone [`Sheet`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Detent {
    /// As tall as its content, up to [`Detent::Expanded`] (the default).
    Fit,
    /// A peek of this many px: the handle, the title and a first glance.
    Collapsed(f32),
    /// Half the screen.
    Half,
    /// Up to the status bar.
    Expanded,
}

/// Panel that rises from the bottom on phones (top radius 32, drag
/// handle) and floats centered, 560 px wide, on wider screens. Escape and
/// a press on the scrim dismiss it.
///
/// On phones it follows the finger and the mouse: the handle, the header
/// and the body move it between its [`Detent`]s; a fling expands it or
/// sends it to the next lower detent, dragging below the lowest one
/// dismisses it, and pulling past the ends stretches with resistance. The
/// body scrolls once the sheet is at its highest detent; dragging down
/// from the top of the body moves the sheet again. Reduced motion settles
/// without sliding.
#[derive(Clone, PartialEq)]
pub struct Sheet {
    title: Option<Cow<'static, str>>,
    subtitle: Option<Cow<'static, str>>,
    pinned: Option<Element>,
    children: Vec<Element>,
    footer: Option<Element>,
    presentation: Presentation,
    detents: Vec<Detent>,
    initial: usize,
    close_label: Cow<'static, str>,
    on_dismiss: Option<Action>,
}

impl Default for Sheet {
    fn default() -> Self {
        Self {
            title: None,
            subtitle: None,
            pinned: None,
            children: Vec::new(),
            footer: None,
            presentation: Presentation::Overlay,
            detents: vec![Detent::Fit],
            initial: 0,
            close_label: Cow::Owned(istmo_i18n::t!("uikit-close")),
            on_dismiss: None,
        }
    }
}

impl Sheet {
    /// Empty sheet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Heading (24/800).
    #[must_use]
    pub fn title(mut self, title: impl Into<Cow<'static, str>>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Line under the heading.
    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<Cow<'static, str>>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Content under the title that stays while the body scrolls: a search
    /// field over its results.
    #[must_use]
    pub fn pinned(mut self, pinned: impl IntoElement) -> Self {
        self.pinned = Some(pinned.into_element());
        self
    }

    /// Pinned bottom content: the sheet's main action.
    #[must_use]
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_element());
        self
    }

    /// Where it draws.
    #[must_use]
    pub const fn presentation(mut self, presentation: Presentation) -> Self {
        self.presentation = presentation;
        self
    }

    /// Resting heights on phones, in any order; it opens at the
    /// `initial`-th of them (clamped). Empty keeps [`Detent::Fit`].
    #[must_use]
    pub fn detents(mut self, detents: impl Into<Vec<Detent>>, initial: usize) -> Self {
        let detents = detents.into();
        if !detents.is_empty() {
            self.initial = initial.min(detents.len() - 1);
            self.detents = detents;
        }
        self
    }

    /// Called by Escape, the scrim, the close button and a drag past the
    /// lowest detent, once the sheet has left the screen. Without it the
    /// sheet cannot be dismissed.
    #[must_use]
    pub fn on_dismiss(mut self, on_dismiss: impl Into<Action>) -> Self {
        self.on_dismiss = Some(on_dismiss.into());
        self
    }
}

impl ChildrenExt for Sheet {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl Sheet {
    /// Title, subtitle and, off phones, the close button.
    fn header(&self, compact: bool) -> Option<Rect> {
        let palette = use_theme().palette;
        let close = (!compact)
            .then(|| self.on_dismiss.clone())
            .flatten()
            .map(|on_press| {
                IconButton::new(IconName::Close, self.close_label.clone())
                    .kind(IconButtonKind::Raised)
                    .size(36.)
                    .on_press(on_press)
            });
        if self.title.is_none() && self.subtitle.is_none() && close.is_none() {
            return None;
        }
        Some(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Start)
                .spacing(Space::MD)
                .child(
                    rect()
                        .width(Size::flex(1.))
                        .spacing(Space::XS)
                        .maybe_child(self.title.clone().map(|title| {
                            label()
                                .width(Size::fill())
                                .text(title)
                                .text_role(TextRole::Headline)
                                .line_height(TextRole::Headline.style().line_height)
                                .color(palette.ink)
                                .a11y_role(AccessibilityRole::Heading)
                        }))
                        .maybe_child(self.subtitle.clone().map(|subtitle| {
                            label()
                                .width(Size::fill())
                                .text(subtitle)
                                .text_role(TextRole::Detail)
                                .line_height(TextRole::Detail.style().line_height)
                                .color(palette.ink_subtle)
                        })),
                )
                .maybe_child(close),
        )
    }
}

impl Component for Sheet {
    fn render(&self) -> impl IntoElement {
        let compact = use_width_class() == WidthClass::Compact;
        let title = self.header(compact).map(IntoElement::into_element);
        let header = match (title, self.pinned.clone()) {
            (title, Some(pinned)) => Some(
                rect()
                    .width(Size::fill())
                    .spacing(Space::LG)
                    .maybe_child(title)
                    .child(pinned)
                    .into_element(),
            ),
            (title, None) => title,
        };
        if compact {
            BottomSheet {
                header,
                body: self.children.clone(),
                footer: self.footer.clone(),
                detents: self.detents.clone(),
                initial: self.initial,
                presentation: self.presentation,
                on_dismiss: self.on_dismiss.clone(),
            }
            .into_element()
        } else {
            FloatingPanel {
                header,
                body: self.children.clone(),
                footer: self.footer.clone(),
                max_width: 560.,
                role: AccessibilityRole::Dialog,
                presentation: self.presentation,
                on_dismiss: self.on_dismiss.clone(),
            }
            .into_element()
        }
    }
}

/// Finger travel before a drag starts, so taps still reach the content.
const DRAG_SLOP: f64 = 6.;
/// Release speed, in px/s, that counts as a fling.
const FLING_SPEED: f64 = 700.;
/// How far past an end a pull can stretch the sheet at most.
const RUBBER_LIMIT: f32 = 120.;

/// A sheet height past its range, eased: the further the pull, the less it
/// moves, never more than [`RUBBER_LIMIT`].
fn rubber_band(excess: f32) -> f32 {
    let excess = excess.max(0.);
    excess * RUBBER_LIMIT / (excess + RUBBER_LIMIT)
}

/// One pointer gesture on a [`BottomSheet`].
#[derive(Debug, Clone)]
struct Drag {
    /// Pointer position and sheet height when it went down.
    start_x: f64,
    start_y: f64,
    start_height: f32,
    /// Went down on the handle or the header, which always move the sheet.
    on_chrome: bool,
    /// The sheet took the gesture (else the content may scroll).
    owned: bool,
    /// Recent pointer positions, for the release speed.
    samples: Vec<(f64, Instant)>,
}

impl Drag {
    /// Pointer speed over the last 100 ms, px/s, positive downwards.
    fn velocity(&self) -> f64 {
        let Some(&(last_y, last_at)) = self.samples.last() else {
            return 0.;
        };
        let window = Duration::from_millis(100);
        let first = self
            .samples
            .iter()
            .find(|(_, at)| last_at.saturating_duration_since(*at) <= window)
            .copied()
            .unwrap_or((last_y, last_at));
        let elapsed = last_at.saturating_duration_since(first.1).as_secs_f64();
        if elapsed <= f64::EPSILON {
            0.
        } else {
            (last_y - first.0) / elapsed
        }
    }
}

/// Where a released sheet goes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Settle {
    /// To this height.
    Rest(f32),
    /// Off the screen, then dismissed.
    Dismiss,
}

/// The resting place after a release at `height` with `velocity` px/s
/// (positive down), among ascending `stops`.
fn settle(height: f32, velocity: f64, stops: &[f32], dismissible: bool) -> Settle {
    let (Some(&lowest), Some(&highest)) = (stops.first(), stops.last()) else {
        return Settle::Dismiss;
    };
    if velocity > FLING_SPEED {
        return stops.iter().rev().find(|stop| **stop < height - 1.).map_or(
            if dismissible {
                Settle::Dismiss
            } else {
                Settle::Rest(lowest)
            },
            |stop| Settle::Rest(*stop),
        );
    }
    if velocity < -FLING_SPEED {
        return Settle::Rest(
            stops
                .iter()
                .find(|stop| **stop > height + 1.)
                .copied()
                .unwrap_or(highest),
        );
    }
    if dismissible && height < lowest / 2. {
        return Settle::Dismiss;
    }
    Settle::Rest(
        stops
            .iter()
            .copied()
            .min_by(|a, b| (a - height).abs().total_cmp(&(b - height).abs()))
            .unwrap_or(lowest),
    )
}

/// The phone form of a [`Sheet`].
#[derive(Clone, PartialEq)]
struct BottomSheet {
    header: Option<Element>,
    body: Vec<Element>,
    footer: Option<Element>,
    detents: Vec<Detent>,
    initial: usize,
    presentation: Presentation,
    on_dismiss: Option<Action>,
}

/// Height of the drag handle row.
const HANDLE: f32 = 23.;

impl Component for BottomSheet {
    #[expect(
        clippy::too_many_lines,
        reason = "one gesture state machine reads best in one place"
    )]
    fn render(&self) -> impl IntoElement {
        let entry = use_overlay_entry(self.presentation, self.on_dismiss.as_ref());
        let palette = use_theme().palette;
        let environment = use_environment();
        let scope = use_hook(current_scope_id);
        let frame = use_state(Area::default);
        let mut chrome_height = use_state(|| 0f32);
        let mut content_height = use_state(|| 0f32);
        let mut footer_height = use_state(|| 0f32);
        let mut height = use_state(|| -1f32);
        let task = use_state(|| None::<TaskHandle>);
        let mut drag = use_state(|| None::<Drag>);
        let controller = use_scroll_controller(ScrollConfig::default);
        let reduced = environment.reduced_motion;
        let duration = move |motion: Duration| if reduced { Duration::ZERO } else { motion };

        let area = *frame.read();
        let keyboard = environment.keyboard_height();
        let bottom_padding = if environment.keyboard_up() {
            Space::LG
        } else {
            environment.safe_area.bottom.max(Space::XL)
        };
        let room = (area.height() - keyboard - environment.safe_area.top - Space::SM).max(0.);
        let footer_gap = if self.footer.is_some() { Space::LG } else { 0. };
        let fixed = *chrome_height.read() + *footer_height.read() + footer_gap + bottom_padding;
        let fit = (fixed + *content_height.read()).min(room);
        let mut stops: Vec<f32> = self
            .detents
            .iter()
            .map(|detent| match detent {
                Detent::Fit => fit,
                Detent::Collapsed(peek) => peek.min(room),
                Detent::Half => (area.height() / 2.).min(room),
                Detent::Expanded => room,
            })
            .collect();
        let initial_stop = stops.get(self.initial).copied().unwrap_or(fit);
        stops.sort_by(f32::total_cmp);
        stops.dedup_by(|a, b| (*a - *b).abs() < 1.);
        let lowest = stops.first().copied().unwrap_or(fit);
        let highest = stops.last().copied().unwrap_or(fit);
        let measured = area.height() > 0. && *content_height.read() > 0.;
        let dismissible = self.on_dismiss.is_some();

        // Open once the content is measured: settled in previews, rising
        // otherwise.
        // The effect keeps its first closure: it reads the stop through a
        // state.
        let presentation = self.presentation;
        let mut open_at = use_state(|| (0f32, false));
        open_at.set_if_modified((initial_stop, reduced));
        let opened = measured && *height.peek() < 0.;
        use_side_effect_with_deps(&opened, move |opened| {
            if !*opened {
                return;
            }
            let (target, reduced) = *open_at.peek();
            if presentation == Presentation::Inline || reduced {
                height.set(target);
            } else {
                height.set(0.);
                tween(scope, height, task, target, Motion::SLOW, None);
            }
        });
        // Until it opens the sheet is laid out, invisible, as tall as it may
        // grow, so its content can be measured.
        let placed = *height.read() >= 0.;
        let current = if placed { *height.read() } else { room };

        let on_dismiss = self.on_dismiss.clone();
        let dismiss = Action::new(move || {
            let after = on_dismiss.clone();
            tween(scope, height, task, 0., duration(Motion::BASE), after);
        });
        let snap_dismiss = dismiss.clone();
        let snap_to = move |target: Settle| match target {
            Settle::Rest(stop) => tween(scope, height, task, stop, duration(Motion::BASE), None),
            Settle::Dismiss => snap_dismiss.call(),
        };
        let escape_dismiss = dismiss.clone();

        let panel_top = area.min_y() + area.height() - keyboard - current;
        let chrome = rect()
            .width(Size::fill())
            .on_sized(move |e: Event<SizedEventData>| {
                chrome_height.set_if_modified(e.area.height());
            })
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::px(HANDLE))
                    .center()
                    .child(
                        rect()
                            .width(Size::px(40.))
                            .height(Size::px(5.))
                            .corner_radius(2.5)
                            .background(palette.surface_sunken),
                    ),
            )
            .maybe_child(self.header.clone().map(|header| {
                rect()
                    .width(Size::fill())
                    .padding((0., Space::XL, Space::LG, Space::XL))
                    .child(header)
            }));
        let body_view = (current - fixed).max(0.);
        let body = ScrollArea::new()
            .scroll_controller(controller)
            .scrollbar(*content_height.read() > body_view + 1.)
            .width(Size::fill())
            .height(Size::px(body_view))
            .child(
                rect()
                    .width(Size::fill())
                    .padding((0., Space::XL))
                    .spacing(Space::LG)
                    .on_sized(move |e: Event<SizedEventData>| {
                        content_height.set_if_modified(e.area.height());
                    })
                    .children(self.body.clone()),
            );
        let footer = self.footer.clone().map(|footer| {
            rect()
                .width(Size::fill())
                .padding((footer_gap, Space::XL, 0., Space::XL))
                .on_sized(move |e: Event<SizedEventData>| {
                    footer_height.set_if_modified(e.area.height());
                })
                .child(footer)
        });

        let stops_up = stops;
        let panel = rect()
            .position(
                Position::new_absolute()
                    .top(area.height() - keyboard - current)
                    .left(0.),
            )
            .layer(PANEL_LAYER)
            .width(Size::fill())
            .height(Size::px(current))
            .padding((0., 0., bottom_padding, 0.))
            .overflow(Overflow::Clip)
            .corner_radius(CornerRadius::new_symmetric(Radius::SHEET, 0.))
            .background(palette.surface)
            .color(palette.ink)
            .opacity(if placed { 1. } else { 0. })
            .a11y_role(AccessibilityRole::Dialog)
            .on_press(|e: Event<PressEventData>| e.stop_propagation())
            .on_pointer_down(move |e: Event<PointerEventData>| {
                let y = e.global_location().y;
                drag.set(Some(Drag {
                    start_x: e.global_location().x,
                    start_y: y,
                    start_height: *height.peek(),
                    on_chrome: y < f64::from(panel_top + *chrome_height.peek()),
                    owned: false,
                    samples: vec![(y, Instant::now())],
                }));
            })
            .on_capture_global_pointer_move(move |e: Event<PointerEventData>| {
                let Some(mut gesture) = drag.peek().clone() else {
                    return;
                };
                let y = e.global_location().y;
                let travel = y - gesture.start_y;
                if !gesture.owned {
                    let sideways = (e.global_location().x - gesture.start_x).abs();
                    if sideways >= DRAG_SLOP && sideways > travel.abs() {
                        // Something in the body is dragged sideways.
                        drag.set(None);
                        return;
                    }
                    if travel.abs() < DRAG_SLOP {
                        return;
                    }
                    let at_top_of_body = controller.position().peek().y <= 0.5;
                    let below_top = gesture.start_height < highest - 0.5;
                    if !(gesture.on_chrome || below_top || (at_top_of_body && travel > 0.)) {
                        // The body scrolls this one.
                        drag.set(None);
                        return;
                    }
                    gesture.owned = true;
                    if let Some(running) = task.peek().clone() {
                        running.cancel();
                    }
                }
                e.prevent_default();
                #[expect(clippy::cast_possible_truncation, reason = "logical px fit in f32")]
                let raw = gesture.start_height - travel as f32;
                let next = if raw > highest {
                    highest + rubber_band(raw - highest)
                } else if raw < lowest && !dismissible {
                    lowest - rubber_band(lowest - raw)
                } else {
                    raw.max(0.)
                };
                height.set(next);
                gesture.samples.push((y, Instant::now()));
                if gesture.samples.len() > 16 {
                    gesture.samples.remove(0);
                }
                drag.set(Some(gesture));
            })
            .on_capture_global_pointer_up(move |e: Event<PointerEventData>| {
                let Some(gesture) = drag.peek().clone() else {
                    return;
                };
                drag.set(None);
                if !gesture.owned {
                    return;
                }
                e.prevent_default();
                snap_to(settle(
                    *height.peek(),
                    gesture.velocity(),
                    &stops_up,
                    dismissible,
                ));
            })
            .on_global_key_down(move |e: Event<KeyboardEventData>| {
                if e.key == Key::Named(NamedKey::Escape) && dismissible && entry.is_top() {
                    escape_dismiss.call();
                }
            })
            .child(chrome)
            .child(body)
            .maybe_child(footer);
        let scrim_opacity = if placed && lowest > 0. {
            (current / lowest).clamp(0., 1.)
        } else {
            0.
        };
        scrim(
            self.presentation,
            dismissible.then_some(dismiss),
            frame,
            scrim_opacity,
        )
        .child(panel)
    }
}

/// One block of a [`WhySheet`]: what the suggestion is based on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reason {
    /// Block heading ("Tu registro").
    pub label: Cow<'static, str>,
    /// What it says ("2 series en 14 días").
    pub text: Cow<'static, str>,
}

/// "¿Por qué esta sugerencia?" (S1): the data behind a suggestion, the
/// "not medical advice" line, the reasons to dismiss it, and one button to
/// close.
#[derive(Clone, PartialEq)]
pub struct WhySheet {
    title: Cow<'static, str>,
    reasons: Vec<Reason>,
    disclaimer: Cow<'static, str>,
    dismiss_heading: Option<Cow<'static, str>>,
    dismissals: Vec<(Cow<'static, str>, Action)>,
    confirm: Cow<'static, str>,
    presentation: Presentation,
    on_close: Option<Action>,
}

impl WhySheet {
    /// Sheet titled `title`, closed by `confirm` ("Entendido").
    #[must_use]
    pub fn new(
        title: impl Into<Cow<'static, str>>,
        disclaimer: impl Into<Cow<'static, str>>,
        confirm: impl Into<Cow<'static, str>>,
    ) -> Self {
        Self {
            title: title.into(),
            reasons: Vec::new(),
            disclaimer: disclaimer.into(),
            dismiss_heading: None,
            dismissals: Vec::new(),
            confirm: confirm.into(),
            presentation: Presentation::Overlay,
            on_close: None,
        }
    }

    /// Add a block of evidence.
    #[must_use]
    pub fn reason(
        mut self,
        label: impl Into<Cow<'static, str>>,
        text: impl Into<Cow<'static, str>>,
    ) -> Self {
        self.reasons.push(Reason {
            label: label.into(),
            text: text.into(),
        });
        self
    }

    /// Heading of the dismiss reasons ("¿No aplica a ti?").
    #[must_use]
    pub fn dismiss_heading(mut self, heading: impl Into<Cow<'static, str>>) -> Self {
        self.dismiss_heading = Some(heading.into());
        self
    }

    /// A reason to dismiss the suggestion ("Tengo una lesión").
    #[must_use]
    pub fn dismissal(
        mut self,
        label: impl Into<Cow<'static, str>>,
        on_press: impl Into<Action>,
    ) -> Self {
        self.dismissals.push((label.into(), on_press.into()));
        self
    }

    /// Where it draws.
    #[must_use]
    pub const fn presentation(mut self, presentation: Presentation) -> Self {
        self.presentation = presentation;
        self
    }

    /// Called by the confirm button, Escape and the scrim.
    #[must_use]
    pub fn on_close(mut self, on_close: impl Into<Action>) -> Self {
        self.on_close = Some(on_close.into());
        self
    }
}

impl Component for WhySheet {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let blocks = self.reasons.iter().map(|reason| {
            rect()
                .width(Size::fill())
                .padding((Space::MD, 14.))
                .spacing(Space::XS)
                .corner_radius(Radius::ROW)
                .background(palette.surface_raised)
                .child(
                    label()
                        .text(reason.label.clone())
                        .text_role(TextRole::Caption)
                        .font_weight(700)
                        .color(palette.ink_subtle),
                )
                .child(
                    label()
                        .width(Size::fill())
                        .text(reason.text.clone())
                        .text_role(TextRole::Body)
                        .font_weight(600)
                        .line_height(TextRole::Body.style().line_height)
                        .color(palette.ink),
                )
                .into_element()
        });
        let dismissals = (!self.dismissals.is_empty()).then(|| {
            rect()
                .width(Size::fill())
                .spacing(Space::SM)
                .maybe_child(self.dismiss_heading.clone().map(|heading| {
                    label()
                        .text(heading.to_uppercase())
                        .text_role(TextRole::Label)
                        .color(palette.ink_subtle)
                }))
                .child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::wrap_spacing(Space::SM))
                        .spacing(Space::SM)
                        .children(self.dismissals.iter().map(|(text, on_press)| {
                            Chip::new(text.clone())
                                .outlined()
                                .on_press(on_press.clone())
                                .into_element()
                        })),
                )
        });
        let confirm = Button::new(ButtonKind::Primary, self.confirm.clone())
            .size(ButtonSize::Large)
            .expanded();
        let confirm = match &self.on_close {
            Some(on_close) => confirm.on_press(on_close.clone()),
            None => confirm,
        };
        let sheet = Sheet::new()
            .title(self.title.clone())
            .presentation(self.presentation)
            .children(blocks)
            .child(
                label()
                    .width(Size::fill())
                    .text(self.disclaimer.clone())
                    .text_role(TextRole::Caption)
                    .font_weight(500)
                    .line_height(TextRole::Caption.style().line_height)
                    .color(palette.ink_subtle),
            )
            .maybe_child(dismissals)
            .footer(confirm);
        match &self.on_close {
            Some(on_close) => sheet.on_dismiss(on_close.clone()),
            None => sheet,
        }
    }
}

/// Importance of a [`Dialog`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DialogKind {
    /// A plain question.
    #[default]
    Neutral,
    /// Irreversible: the icon and the confirm button turn excess.
    Destructive,
}

/// Modal question with up to two actions: "Revocar acceso", "¿Descartar
/// cambios?". Stacked full-width buttons on phones, a right-aligned row on
/// wider screens.
#[derive(Clone, PartialEq)]
pub struct Dialog {
    kind: DialogKind,
    icon: Option<IconName>,
    title: Cow<'static, str>,
    body: Cow<'static, str>,
    confirm: (Cow<'static, str>, Option<Action>),
    cancel: Option<(Cow<'static, str>, Action)>,
    extra: Vec<Element>,
    presentation: Presentation,
}

impl Dialog {
    /// Dialog asking `title`, explaining `body`, confirmed by `confirm`.
    #[must_use]
    pub fn new(
        title: impl Into<Cow<'static, str>>,
        body: impl Into<Cow<'static, str>>,
        confirm: impl Into<Cow<'static, str>>,
    ) -> Self {
        Self {
            kind: DialogKind::Neutral,
            icon: None,
            title: title.into(),
            body: body.into(),
            confirm: (confirm.into(), None),
            cancel: None,
            extra: Vec::new(),
            presentation: Presentation::Overlay,
        }
    }

    /// Importance.
    #[must_use]
    pub const fn kind(mut self, kind: DialogKind) -> Self {
        self.kind = kind;
        self
    }

    /// Icon tile above the title.
    #[must_use]
    pub const fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Called by the confirm button.
    #[must_use]
    pub fn on_confirm(mut self, on_confirm: impl Into<Action>) -> Self {
        self.confirm.1 = Some(on_confirm.into());
        self
    }

    /// The cancel button, also called by Escape and the scrim.
    #[must_use]
    pub fn cancel(
        mut self,
        label: impl Into<Cow<'static, str>>,
        on_cancel: impl Into<Action>,
    ) -> Self {
        self.cancel = Some((label.into(), on_cancel.into()));
        self
    }

    /// Extra content between the text and the buttons (a confirmation
    /// field).
    #[must_use]
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.extra.push(content.into_element());
        self
    }

    /// Where it draws.
    #[must_use]
    pub const fn presentation(mut self, presentation: Presentation) -> Self {
        self.presentation = presentation;
        self
    }
}

impl Component for Dialog {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let compact = use_width_class() == WidthClass::Compact;
        let destructive = self.kind == DialogKind::Destructive;
        let (tile, tint) = if destructive {
            (palette.excess_surface, palette.excess)
        } else {
            (palette.surface_raised, palette.ink)
        };
        let confirm_kind = if destructive {
            ButtonKind::Destructive
        } else {
            ButtonKind::Primary
        };
        let confirm = Button::new(confirm_kind, self.confirm.0.clone());
        let confirm = match &self.confirm.1 {
            Some(on_press) => confirm.on_press(on_press.clone()),
            None => confirm,
        };
        let cancel = self
            .cancel
            .clone()
            .map(|(text, on_press)| Button::ghost(text).on_press(on_press));
        let actions = if compact {
            rect()
                .width(Size::fill())
                .spacing(Space::SM)
                .child(confirm.expanded())
                .maybe_child(cancel.map(Button::expanded))
        } else {
            rect()
                .width(Size::fill())
                .horizontal()
                .main_align(Alignment::End)
                .spacing(Space::SM)
                .maybe_child(cancel)
                .child(confirm)
        };
        let icon = self.icon.map(|icon| {
            rect()
                .width(Size::px(56.))
                .height(Size::px(56.))
                .center()
                .corner_radius(28.)
                .background(tile)
                .child(Icon::new(icon).size(26.).color(tint))
                .into_element()
        });
        let heading = label()
            .width(Size::fill())
            .text(self.title.clone())
            .text_role(TextRole::Title2)
            .line_height(TextRole::Title2.style().line_height)
            .color(palette.ink)
            .a11y_role(AccessibilityRole::Heading)
            .into_element();
        let body = label()
            .width(Size::fill())
            .text(self.body.clone())
            .text_role(TextRole::Body)
            .line_height(TextRole::Body.style().line_height)
            .color(palette.ink_muted)
            .into_element();
        // Keyed by the title: callbacks always compare equal, so another
        // dialog drawn where this one was would otherwise keep this one's
        // button handlers.
        rect()
            .key(self.title.as_ref())
            .position(Position::new_absolute().top(0.).left(0.))
            .width(Size::percent(100.))
            .height(Size::percent(100.))
            .child(FloatingPanel {
                header: None,
                body: icon
                    .into_iter()
                    .chain([heading, body])
                    .chain(self.extra.iter().cloned())
                    .collect(),
                footer: Some(actions.into_element()),
                max_width: if compact { f32::INFINITY } else { 440. },
                role: AccessibilityRole::AlertDialog,
                presentation: self.presentation,
                on_dismiss: self.cancel.as_ref().map(|(_, action)| action.clone()),
            })
    }
}

/// How long a [`Toast`] stays without an action.
pub const TOAST_DURATION: Duration = Duration::from_secs(4);
/// How long a [`Toast`] with an action stays: long enough to reach it.
pub const TOAST_ACTION_DURATION: Duration = Duration::from_secs(8);

/// Short confirmation at the bottom ("Serie guardada", "Sugerencia
/// descartada · Deshacer"), shown through a [`ToastHost`]'s [`Toaster`].
///
/// It leaves after [`TOAST_DURATION`] ([`TOAST_ACTION_DURATION`] with an
/// action), or when its action is pressed.
#[derive(Clone, PartialEq)]
pub struct Toast {
    message: Cow<'static, str>,
    icon: Option<IconName>,
    action: Option<(Cow<'static, str>, Action)>,
    duration: Option<Duration>,
}

impl Toast {
    /// Toast saying `message`.
    #[must_use]
    pub fn new(message: impl Into<Cow<'static, str>>) -> Self {
        Self {
            message: message.into(),
            icon: None,
            action: None,
            duration: None,
        }
    }

    /// Icon before the message.
    #[must_use]
    pub const fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// One action ("Deshacer").
    #[must_use]
    pub fn action(
        mut self,
        label: impl Into<Cow<'static, str>>,
        on_press: impl Into<Action>,
    ) -> Self {
        self.action = Some((label.into(), on_press.into()));
        self
    }

    /// Stay this long instead of the default.
    #[must_use]
    pub const fn duration(mut self, duration: Duration) -> Self {
        self.duration = Some(duration);
        self
    }

    /// How long it stays.
    #[must_use]
    pub const fn shown_for(&self) -> Duration {
        match (self.duration, &self.action) {
            (Some(duration), _) => duration,
            (None, Some(_)) => TOAST_ACTION_DURATION,
            (None, None) => TOAST_DURATION,
        }
    }
}

impl Component for Toast {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let action = self.action.clone().map(|(text, on_press)| ToastAction {
            label: text,
            on_press,
        });
        let content = rect()
            .width(Size::flex(1.))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .spacing(Space::MD)
            .maybe_child(
                self.icon
                    .map(|icon| Icon::new(icon).size(20.).color(palette.on_cta)),
            )
            .child(
                label()
                    .width(Size::flex(1.))
                    .text(self.message.clone())
                    .text_role(TextRole::Detail)
                    .line_height(TextRole::Detail.style().line_height)
                    .font_weight(600)
                    .color(palette.on_cta)
                    .max_lines(2)
                    .text_overflow(TextOverflow::Ellipsis),
            )
            .maybe_child(action);
        rect()
            .width(Size::fill())
            .max_width(Size::px(TOAST_MAX_WIDTH))
            .padding((Space::SM, Space::SM, Space::SM, Space::LG))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .corner_radius(24.)
            .background(palette.cta)
            .a11y_role(AccessibilityRole::Status)
            .child(strut(Space::SM.mul_add(-2., 48.)))
            .child(content)
    }
}

/// Widest a [`Toast`] gets.
const TOAST_MAX_WIDTH: f32 = 480.;

#[derive(Clone, PartialEq)]
struct ToastAction {
    label: Cow<'static, str>,
    on_press: Action,
}

impl Component for ToastAction {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = super::press::use_press();
        let height = TextRole::Detail.control_height(32.);
        let body = rect()
            .height(Size::px(height))
            .padding((0., Space::MD))
            .center()
            .corner_radius(height / 2.)
            .background(crate::motion::use_press_fill(if press.active() {
                palette.on_cta.with_a(40)
            } else {
                palette.on_cta.with_a(0)
            }))
            .border(press.focus_border(palette.accent, true))
            .child(
                label()
                    .text(self.label.clone())
                    .text_role(TextRole::Detail)
                    .font_weight(800)
                    .color(palette.on_cta),
            );
        press.wire(body, AccessibilityRole::Button, true, Some(&self.on_press))
    }
}

/// The toast on screen.
#[derive(Clone, PartialEq)]
struct Shown {
    id: u64,
    toast: Toast,
}

/// Shows [`Toast`]s in the nearest [`ToastHost`]. Cheap to copy into
/// event handlers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Toaster {
    scope: ScopeId,
    current: State<Option<Shown>>,
    next: State<u64>,
    /// 0 hidden, 1 in place.
    presence: State<f32>,
    motion: State<Option<TaskHandle>>,
    timer: State<Option<TaskHandle>>,
    reduced_motion: State<bool>,
}

impl Toaster {
    fn duration(self, motion: Duration) -> Duration {
        if *self.reduced_motion.peek() {
            Duration::ZERO
        } else {
            motion
        }
    }

    /// Shows `toast`, replacing the one on screen.
    pub fn show(mut self, toast: Toast) {
        let id = *self.next.peek() + 1;
        self.next.set(id);
        let stay = toast.shown_for();
        self.current.set(Some(Shown { id, toast }));
        self.presence.set(0.);
        tween(
            self.scope,
            self.presence,
            self.motion,
            1.,
            self.duration(Motion::BASE),
            None,
        );
        if let Some(running) = self.timer.write().take() {
            running.cancel();
        }
        let handle = spawn_in_scope(
            async move {
                timer(stay).await;
                self.leave(id);
            },
            self.scope,
        );
        self.timer.set(Some(handle));
    }

    /// Hides the toast on screen.
    pub fn dismiss(self) {
        // The read ends before leaving: without motion the toast goes at
        // once, writing the state this read would still hold.
        let shown = self.current.peek().as_ref().map(|shown| shown.id);
        if let Some(id) = shown {
            self.leave(id);
        }
    }

    fn leave(self, id: u64) {
        let mut current = self.current;
        let gone = Action::new(move || {
            if current.peek().as_ref().is_some_and(|shown| shown.id == id) {
                current.set(None);
            }
        });
        tween(
            self.scope,
            self.presence,
            self.motion,
            0.,
            self.duration(Motion::BASE),
            Some(gone),
        );
    }
}

/// The [`Toaster`] of the nearest [`ToastHost`], if any.
#[must_use]
pub fn use_toaster() -> Option<Toaster> {
    try_consume_context::<Toaster>()
}

/// Shows toasts over its content, centered at the bottom.
///
/// Toasts keep above the tab bar, the safe area and the keyboard, and rise
/// and fade in and out (fading only under reduced motion). Wrap the app's content in one; put
/// it inside the [`crate::AppShell`] so toasts clear the tab bar.
#[derive(Clone, PartialEq)]
pub struct ToastHost {
    children: Vec<Element>,
    layout: LayoutData,
}

impl Default for ToastHost {
    fn default() -> Self {
        Self {
            children: Vec::new(),
            layout: LayoutData::default(),
        }
        .expanded()
    }
}

impl ToastHost {
    /// An expanded host.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl ChildrenExt for ToastHost {
    fn children_mut(&mut self) -> &mut Vec<Element> {
        &mut self.children
    }
}

impl LayoutExt for ToastHost {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for ToastHost {}
impl ContainerWithContentExt for ToastHost {}

/// How far a toast travels while it appears.
const TOAST_RISE: f32 = 24.;

impl Component for ToastHost {
    fn render(&self) -> impl IntoElement {
        let environment = use_environment();
        let toaster = use_provide_context(|| Toaster {
            scope: current_scope_id(),
            current: State::create(None),
            next: State::create(0),
            presence: State::create(0.),
            motion: State::create(None),
            timer: State::create(None),
            reduced_motion: State::create(environment.reduced_motion),
        });
        let mut reduced = toaster.reduced_motion;
        reduced.set_if_modified(environment.reduced_motion);
        let consumed = crate::environment::use_consumed_insets();
        let bottom = (environment.bottom_clear() - consumed.bottom).max(0.) + Space::LG;
        let presence = *toaster.presence.read();
        let rise = if environment.reduced_motion {
            0.
        } else {
            TOAST_RISE * (1. - presence)
        };
        let shown = toaster.current.read().clone();
        let mut host = rect()
            .layout(self.layout.clone())
            .children(self.children.clone());
        if let Some(shown) = shown {
            let action = shown.toast.action.clone().map(|(text, on_press)| {
                let leave = Action::new(move || {
                    on_press.call();
                    toaster.dismiss();
                });
                (text, leave)
            });
            let toast = Toast {
                action,
                ..shown.toast
            };
            host = host.child(
                rect()
                    .key(shown.id)
                    .position(Position::new_absolute().bottom(bottom - rise).left(0.))
                    .layer(Layer::Overlay)
                    .width(Size::percent(100.))
                    .padding((0., Space::XL))
                    .opacity(presence)
                    .center()
                    .child(toast),
            );
        }
        host
    }
}

#[cfg(test)]
mod tests {
    use super::{Settle, settle};

    const STOPS: [f32; 3] = [120., 400., 760.];

    #[test]
    fn a_slow_release_settles_on_the_nearest_detent() {
        assert_eq!(settle(450., 0., &STOPS, true), Settle::Rest(400.));
        assert_eq!(settle(700., 100., &STOPS, true), Settle::Rest(760.));
    }

    #[test]
    fn a_fling_moves_one_detent_in_its_direction() {
        assert_eq!(settle(410., -900., &STOPS, true), Settle::Rest(760.));
        assert_eq!(settle(750., 900., &STOPS, true), Settle::Rest(400.));
    }

    #[test]
    fn a_fling_down_from_the_lowest_detent_dismisses() {
        assert_eq!(settle(118., 900., &STOPS, true), Settle::Dismiss);
        assert_eq!(settle(118., 900., &STOPS, false), Settle::Rest(120.));
    }

    #[test]
    fn dragging_below_half_the_lowest_detent_dismisses() {
        assert_eq!(settle(50., 0., &STOPS, true), Settle::Dismiss);
        assert_eq!(settle(50., 0., &STOPS, false), Settle::Rest(120.));
    }
}
