//! Text entry and value pickers: text and search fields, segmented
//! control, the big set-logging stepper, discrete scales (RIR, how it
//! felt) and the slider.

use std::borrow::Cow;

use freya::prelude::*;

use super::Action;
use super::fit;
use super::overlay::{OverlayPlace, use_overlay_place};
use super::press::use_press;
use crate::environment::use_environment;
use crate::icon::{Icon, IconName};
use crate::keyboard::use_field_tracker;
use crate::motion::{use_color_transition, use_number_transition, use_press_fill};
use crate::theme::use_theme;
use crate::tokens::{
    DISABLED_OPACITY, Dimen, Motion, Palette, Radius, Space, Stroke, TextRole, TextRoleExt,
};

/// The editable text box shared by [`TextField`] and [`SearchField`]:
/// Freya's input with the kit's colors, no chrome of its own.
fn editable(
    value: WritableSetter<String>,
    a11y_id: AccessibilityId,
    placeholder: Option<Cow<'static, str>>,
    secret: bool,
    enabled: bool,
    role: TextRole,
) -> Input {
    let palette = use_theme().palette;
    let scale = use_environment().clamped_text_scale();
    let input = Input::new(value)
        .a11y_id(a11y_id)
        .flat()
        .enabled(enabled)
        .width(Size::fill())
        .background(Color::TRANSPARENT)
        .focus_background(Color::TRANSPARENT)
        .color(palette.ink)
        .placeholder_color(palette.ink_subtle)
        .border_fill(Color::TRANSPARENT)
        .focus_border_fill(Color::TRANSPARENT)
        .font_size(role.style().size * scale)
        .padding(Gaps::new(0., 0., 0., 0.))
        .mode(if secret {
            InputMode::Hidden('•')
        } else {
            InputMode::Shown
        });
    match placeholder {
        Some(placeholder) => input.placeholder(placeholder),
        None => input,
    }
}

/// A press anywhere in a field's box focuses its input.
///
/// Freya's input keeps the focus only for a press on its own text: the
/// box's padding, the room right of a placeholder and, once focused, any
/// press beside the text line left the field unfocused. The box records a
/// press that starts inside it and, once the press ends, focuses the input
/// again after the input's own handlers have run. A press on an overlay that
/// covers the box is not for it.
#[derive(Clone)]
struct BoxFocus {
    id: AccessibilityId,
    enabled: bool,
    /// The box's window area, from its `on_sized`.
    area: State<Option<Area>>,
    pressed: State<bool>,
    place: OverlayPlace,
}

fn use_box_focus(id: AccessibilityId, enabled: bool) -> BoxFocus {
    BoxFocus {
        id,
        enabled,
        area: use_state(|| None),
        pressed: use_state(|| false),
        place: use_overlay_place(),
    }
}

impl BoxFocus {
    /// The box's press handlers.
    fn wire(self, element: Rect) -> Rect {
        let Self {
            id,
            enabled,
            area,
            mut pressed,
            place,
        } = self;
        element
            .on_global_pointer_down(move |e: Event<PointerEventData>| {
                let at = e.global_location().to_f32();
                let inside = area.peek().is_some_and(|area| area.contains(at));
                pressed.set_if_modified(enabled && inside && !place.is_covered());
            })
            .on_global_pointer_up(move |_: Event<PointerEventData>| {
                if !*pressed.peek() {
                    return;
                }
                pressed.set(false);
                // After the input's own release handling, which may have
                // asked to drop the focus: sent unconditionally so it
                // follows that request.
                spawn(async move {
                    Platform::get()
                        .current_window()
                        .send(WindowCommand::FocusAccessibilityNode(
                            AccessibilityFocusStrategy::Node(id),
                        ));
                });
            })
    }
}

/// Single-line text input with an optional label above, helper or error
/// text below, a leading icon and a show / hide toggle for secrets.
///
/// States: idle (hairline), focused (accent outline), error (excess
/// outline and message), disabled (dimmed).
#[derive(Clone, PartialEq)]
pub struct TextField {
    value: WritableSetter<String>,
    label: Option<Cow<'static, str>>,
    placeholder: Option<Cow<'static, str>>,
    helper: Option<Cow<'static, str>>,
    error: Option<Cow<'static, str>>,
    leading: Option<IconName>,
    secret: Option<(Cow<'static, str>, Cow<'static, str>)>,
    enabled: bool,
    on_submit: Option<EventHandler<String>>,
    layout: LayoutData,
}

impl TextField {
    /// Field editing `value`.
    #[must_use]
    pub fn new(value: impl Into<WritableSetter<String>>) -> Self {
        Self {
            value: value.into(),
            label: None,
            placeholder: None,
            helper: None,
            error: None,
            leading: None,
            secret: None,
            enabled: true,
            on_submit: None,
            layout: LayoutData::default(),
        }
        .width(Size::fill())
    }

    /// Label above the box ("Escribe BORRAR para confirmar").
    #[must_use]
    pub fn label(mut self, label: impl Into<Cow<'static, str>>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Hint inside the empty box.
    #[must_use]
    pub fn placeholder(mut self, placeholder: impl Into<Cow<'static, str>>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Note under the box.
    #[must_use]
    pub fn helper(mut self, helper: impl Into<Cow<'static, str>>) -> Self {
        self.helper = Some(helper.into());
        self
    }

    /// Error under the box; replaces the helper while set.
    #[must_use]
    pub fn error(mut self, error: Option<impl Into<Cow<'static, str>>>) -> Self {
        self.error = error.map(Into::into);
        self
    }

    /// Icon at the start of the box.
    #[must_use]
    pub const fn leading(mut self, icon: IconName) -> Self {
        self.leading = Some(icon);
        self
    }

    /// Hide the text, with a toggle announced as `show` / `hide`.
    #[must_use]
    pub fn secret(
        mut self,
        show: impl Into<Cow<'static, str>>,
        hide: impl Into<Cow<'static, str>>,
    ) -> Self {
        self.secret = Some((show.into(), hide.into()));
        self
    }

    /// Disabled fields are dimmed and read-only.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Called with the text on Enter.
    #[must_use]
    pub fn on_submit(mut self, on_submit: impl Into<EventHandler<String>>) -> Self {
        self.on_submit = Some(on_submit.into());
        self
    }
}

impl TextField {
    /// The error under the box, else the helper text.
    fn message(&self, palette: &Palette) -> Option<Rect> {
        self.error
            .clone()
            .map(|text| (text, palette.excess, Some(IconName::Alert)))
            .or_else(|| {
                self.helper
                    .clone()
                    .map(|text| (text, palette.ink_subtle, None))
            })
            .map(|(text, color, icon)| {
                rect()
                    .horizontal()
                    .spacing(6.)
                    .cross_align(Alignment::Center)
                    .maybe_child(icon.map(|icon| Icon::new(icon).size(14.).color(color)))
                    .child(
                        label()
                            .text(text)
                            .text_role(TextRole::Caption)
                            .line_height(TextRole::Caption.style().line_height)
                            .color(color),
                    )
            })
    }
}

impl LayoutExt for TextField {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for TextField {}

impl Component for TextField {
    fn render(&self) -> impl IntoElement {
        let fill = super::layout::use_fill();
        let palette = use_theme().palette;
        let a11y_id = use_a11y();
        let focused = use_focus(a11y_id)().is_focused();
        let tracker = use_field_tracker(a11y_id);
        let box_focus = use_box_focus(a11y_id, self.enabled);
        let mut box_area = box_focus.area;
        let mut revealed = use_state(|| false);
        let error = self.error.is_some();
        let outline = match (error, focused) {
            (true, _) => (palette.excess, Stroke::STRONG),
            (false, true) => (palette.accent, Stroke::STRONG),
            (false, false) => (palette.line, Stroke::REGULAR),
        };
        let outline_color = use_color_transition(outline.0, Motion::FAST);
        let hidden = self.secret.is_some() && !*revealed.read();
        let input = editable(
            self.value.clone(),
            a11y_id,
            self.placeholder.clone(),
            hidden,
            self.enabled,
            TextRole::BodyStrong,
        );
        let input = match &self.on_submit {
            Some(on_submit) => input.on_submit(on_submit.clone()),
            None => input,
        };
        let toggle = self.secret.clone().map(|(show, hide)| {
            let shown = *revealed.read();
            InlineIconButton {
                icon: if shown {
                    IconName::EyeOff
                } else {
                    IconName::Eye
                },
                name: if shown { hide } else { show },
                on_press: Action::new(move || revealed.toggle()),
            }
        });
        let message = self.message(palette);
        rect()
            .layout(self.layout.clone())
            .spacing(Space::SM)
            .maybe(!self.enabled, |el| el.opacity(DISABLED_OPACITY))
            .maybe_child(self.label.clone().map(|text| {
                label()
                    .text(text)
                    .text_role(TextRole::Caption)
                    .color(palette.ink_muted)
            }))
            .child(
                box_focus
                    .wire(rect())
                    .width(Size::fill())
                    .height(Size::px(TextRole::BodyStrong.control_height(Dimen::FIELD)))
                    .padding((0., Space::LG))
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .spacing(Space::MD)
                    .corner_radius(Radius::FIELD)
                    .background(fill)
                    .cursor(if self.enabled {
                        CursorIcon::Text
                    } else {
                        CursorIcon::NotAllowed
                    })
                    .on_sized(move |e: Event<SizedEventData>| {
                        tracker.sized(&e.area);
                        box_area.set_if_modified(Some(e.area));
                    })
                    .border(
                        Border::new()
                            .fill(outline_color)
                            .width(outline.1)
                            .alignment(BorderAlignment::Inner),
                    )
                    .maybe_child(
                        self.leading
                            .map(|icon| Icon::new(icon).size(22.).color(palette.ink_subtle)),
                    )
                    .child(rect().width(Size::flex(1.)).child(input))
                    .maybe_child(toggle),
            )
            .maybe_child(message)
    }
}

/// A title that is its own text field.
///
/// The name of what the screen edits ("Empuje / Tirón / Piernas"), written
/// where the title stands. No chrome at rest; a soft fill on hover and an accent outline while typing show
/// it is editable. An error goes under it.
#[derive(Clone, PartialEq)]
pub struct TitleField {
    value: WritableSetter<String>,
    placeholder: Option<Cow<'static, str>>,
    error: Option<Cow<'static, str>>,
    role: TextRole,
    layout: LayoutData,
}

impl TitleField {
    /// Title editing `value`.
    #[must_use]
    pub fn new(value: impl Into<WritableSetter<String>>) -> Self {
        Self {
            value: value.into(),
            placeholder: None,
            error: None,
            role: TextRole::Title2,
            layout: LayoutData::default(),
        }
        .width(Size::fill())
    }

    /// Hint shown while empty.
    #[must_use]
    pub fn placeholder(mut self, placeholder: impl Into<Cow<'static, str>>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Error under the title; outlines it in the excess tone.
    #[must_use]
    pub fn error(mut self, error: Option<impl Into<Cow<'static, str>>>) -> Self {
        self.error = error.map(Into::into);
        self
    }

    /// Text role of the title ([`TextRole::Title2`] by default).
    #[must_use]
    pub const fn role(mut self, role: TextRole) -> Self {
        self.role = role;
        self
    }
}

impl LayoutExt for TitleField {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for TitleField {}

impl Component for TitleField {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let a11y_id = use_a11y();
        let focused = use_focus(a11y_id)().is_focused();
        let tracker = use_field_tracker(a11y_id);
        let box_focus = use_box_focus(a11y_id, true);
        let mut box_area = box_focus.area;
        let mut hovering = use_state(|| false);
        let error = self.error.is_some();
        let outline = if error {
            Some(palette.excess)
        } else if focused {
            Some(palette.accent)
        } else {
            None
        };
        let fill = if focused || *hovering.read() {
            palette.surface_raised
        } else {
            palette.surface_raised.with_a(0)
        };
        let style = self.role.style();
        let input = editable(
            self.value.clone(),
            a11y_id,
            self.placeholder.clone(),
            false,
            true,
            self.role,
        );
        rect()
            .layout(self.layout.clone())
            .spacing(Space::XS)
            .child(
                box_focus
                    .wire(rect())
                    .width(Size::fill())
                    .padding((Space::XS, Space::SM))
                    .corner_radius(Radius::FIELD)
                    .background(fill)
                    .cursor(CursorIcon::Text)
                    .on_pointer_over(move |_| hovering.set_if_modified(true))
                    .on_pointer_out(move |_| hovering.set_if_modified(false))
                    .on_sized(move |e: Event<SizedEventData>| {
                        tracker.sized(&e.area);
                        box_area.set_if_modified(Some(e.area));
                    })
                    .border(outline.map(|fill| {
                        Border::new()
                            .fill(fill)
                            .width(Stroke::STRONG)
                            .alignment(BorderAlignment::Inner)
                    }))
                    .font_weight(style.weight)
                    .letter_spacing(style.letter_spacing)
                    .child(input),
            )
            .maybe_child(self.error.clone().map(|text| {
                rect()
                    .horizontal()
                    .padding((0., Space::SM))
                    .spacing(6.)
                    .cross_align(Alignment::Center)
                    .child(Icon::new(IconName::Alert).size(14.).color(palette.excess))
                    .child(
                        label()
                            .text(text)
                            .text_role(TextRole::Caption)
                            .color(palette.excess),
                    )
            }))
    }
}

/// Small round icon button inside a field (show password, clear search).
#[derive(Clone, PartialEq)]
struct InlineIconButton {
    icon: IconName,
    name: Cow<'static, str>,
    on_press: Action,
}

impl Component for InlineIconButton {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let body = rect()
            .width(Size::px(32.))
            .height(Size::px(32.))
            .center()
            .corner_radius(16.)
            .background(use_press_fill(if press.active() {
                palette.surface_raised
            } else {
                palette.surface_raised.with_a(0)
            }))
            .border(press.focus_border(palette.accent, true))
            .child(Icon::new(self.icon).size(18.).color(palette.ink_subtle))
            .a11y_alt(self.name.to_string());
        press.wire(body, AccessibilityRole::Button, true, Some(&self.on_press))
    }
}

/// Inset of the magnifier's box from the start of a [`SearchField`].
const SEARCH_INSET: f32 = 14.;

/// Pill search box: magnifier, placeholder ("Buscar entre 1.300
/// ejercicios"), a clear button once there is text and, on desktop, the
/// keyboard shortcut that focuses it.
#[derive(Clone, PartialEq)]
pub struct SearchField {
    value: State<String>,
    placeholder: Cow<'static, str>,
    clear_label: Cow<'static, str>,
    shortcut: Option<Cow<'static, str>>,
    outlined: bool,
    auto_focus: bool,
    on_submit: Option<EventHandler<String>>,
    layout: LayoutData,
}

impl SearchField {
    /// Search editing `value`, hinting `placeholder`.
    #[must_use]
    pub fn new(value: State<String>, placeholder: impl Into<Cow<'static, str>>) -> Self {
        Self {
            value,
            placeholder: placeholder.into(),
            clear_label: Cow::Owned(istmo_i18n::t!("uikit-clear-search")),
            shortcut: None,
            outlined: false,
            auto_focus: false,
            on_submit: None,
            layout: LayoutData::default(),
        }
        .width(Size::fill())
    }

    /// Takes the focus as soon as it shows (a search opened by a
    /// shortcut).
    #[must_use]
    pub const fn auto_focus(mut self) -> Self {
        self.auto_focus = true;
        self
    }

    /// Shortcut hint shown at the end while empty ("⌘K").
    #[must_use]
    pub fn shortcut(mut self, shortcut: impl Into<Cow<'static, str>>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    /// Hairline outline, for a search on the ground of a desktop page.
    #[must_use]
    pub const fn outlined(mut self) -> Self {
        self.outlined = true;
        self
    }

    /// Called with the query on Enter.
    #[must_use]
    pub fn on_submit(mut self, on_submit: impl Into<EventHandler<String>>) -> Self {
        self.on_submit = Some(on_submit.into());
        self
    }
}

impl LayoutExt for SearchField {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for SearchField {}

impl Component for SearchField {
    fn render(&self) -> impl IntoElement {
        let fill = super::layout::use_fill();
        let palette = use_theme().palette;
        let a11y_id = use_a11y();
        let focused = use_focus(a11y_id)().is_focused();
        let tracker = use_field_tracker(a11y_id);
        let box_focus = use_box_focus(a11y_id, true);
        let mut box_area = box_focus.area;
        let mut value = self.value;
        let empty = value.read().is_empty();
        let input = editable(
            value.into(),
            a11y_id,
            Some(self.placeholder.clone()),
            false,
            true,
            TextRole::Body,
        );
        let input = match &self.on_submit {
            Some(on_submit) => input.on_submit(on_submit.clone()),
            None => input,
        }
        .auto_focus(self.auto_focus);
        let border = if focused {
            Some((palette.accent, Stroke::STRONG))
        } else if self.outlined {
            Some((palette.line, Stroke::HAIRLINE))
        } else {
            None
        };
        let trailing = if empty {
            self.shortcut
                .clone()
                .map(|keys| KeyCap::new(keys).into_element())
        } else {
            Some(
                InlineIconButton {
                    icon: IconName::Close,
                    name: self.clear_label.clone(),
                    on_press: Action::new(move || value.set(String::new())),
                }
                .into_element(),
            )
        };
        // The magnifier's ink starts 16 px from the start (its 22 px box sits
        // at 14, the stroke 2 px inside it); a shortcut hint keeps that inset
        // from the end. The clear button is 32 px wide around an 18 px glyph,
        // so 6 px of padding puts its glyph's ink about as far from the end.
        let end_padding = if empty { SEARCH_INSET + 2. } else { 6. };
        let height = TextRole::Body.control_height(Dimen::SEARCH);
        box_focus
            .wire(rect())
            .layout(self.layout.clone())
            .height(Size::px(height))
            .padding((0., end_padding, 0., SEARCH_INSET))
            .horizontal()
            .content(Content::flex())
            .cross_align(Alignment::Center)
            .spacing(Space::SM)
            .corner_radius(height / 2.)
            .background(fill)
            .cursor(CursorIcon::Text)
            .on_sized(move |e: Event<SizedEventData>| {
                tracker.sized(&e.area);
                box_area.set_if_modified(Some(e.area));
            })
            .border(border.map(|(fill, width)| {
                Border::new()
                    .fill(fill)
                    .width(width)
                    .alignment(BorderAlignment::Inner)
            }))
            .child(
                Icon::new(IconName::Search)
                    .size(22.)
                    .color(palette.ink_subtle),
            )
            .child(rect().width(Size::flex(1.)).child(input))
            .maybe_child(trailing)
            .a11y_role(AccessibilityRole::SearchInput)
    }
}

/// A key or a keyboard shortcut as printed on the keys ("⌘K", "Esc", "1 – 9"):
/// small text in a hairline box.
#[derive(Clone, PartialEq, Eq)]
pub struct KeyCap {
    keys: Cow<'static, str>,
}

impl KeyCap {
    /// The cap reading `keys`.
    #[must_use]
    pub fn new(keys: impl Into<Cow<'static, str>>) -> Self {
        Self { keys: keys.into() }
    }
}

impl Component for KeyCap {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        rect()
            .height(Size::px(TextRole::Label.control_height(22.)))
            .padding((0., 6.))
            .center()
            .corner_radius(6.)
            .border(
                Border::new()
                    .fill(palette.line)
                    .width(Stroke::HAIRLINE)
                    .alignment(BorderAlignment::Inner),
            )
            .child(
                label()
                    .text(self.keys.clone())
                    .text_role(TextRole::Label)
                    .letter_spacing(0.)
                    .color(palette.ink_subtle)
                    .max_lines(1),
            )
    }
}

/// Room around the label of a segment.
const SEGMENT_INSET: f32 = Space::SM;

/// How a [`SegmentedControl`] marks its selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SegmentedStyle {
    /// Sunken segment on the surface track (mobile map period, desktop
    /// progress range).
    #[default]
    Soft,
    /// Call-to-action segment (B2B site filter).
    Strong,
}

/// Two to five mutually exclusive views of the same content ("Semana · Mes
/// · 3 meses"). Options that do not fit side by side take several rows of
/// equal columns, so no label is cut.
#[derive(Clone, PartialEq)]
pub struct SegmentedControl {
    options: Vec<Cow<'static, str>>,
    selected: usize,
    style: SegmentedStyle,
    on_select: Option<EventHandler<usize>>,
    /// Options shown but not offered yet ("Foto · pronto").
    disabled: Vec<usize>,
    layout: LayoutData,
}

impl SegmentedControl {
    /// Control over `options` with `selected` chosen.
    #[must_use]
    pub fn new(options: Vec<Cow<'static, str>>, selected: usize) -> Self {
        Self {
            options,
            selected,
            style: SegmentedStyle::Soft,
            on_select: None,
            disabled: Vec::new(),
            layout: LayoutData::default(),
        }
        .width(Size::fill())
    }

    /// Selection style.
    #[must_use]
    pub const fn style(mut self, style: SegmentedStyle) -> Self {
        self.style = style;
        self
    }

    /// Called with the index pressed.
    #[must_use]
    pub fn on_select(mut self, on_select: impl Into<EventHandler<usize>>) -> Self {
        self.on_select = Some(on_select.into());
        self
    }

    /// Show the option at `index` without offering it: dimmed, never
    /// pressed or focused, read as unavailable.
    #[must_use]
    pub fn disabled(mut self, index: usize) -> Self {
        self.disabled.push(index);
        self
    }
}

impl LayoutExt for SegmentedControl {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for SegmentedControl {}

impl Component for SegmentedControl {
    fn render(&self) -> impl IntoElement {
        let fill = super::layout::use_fill();
        let mut width = use_state(|| None::<f32>);
        let count = self.options.len();
        let size = TextRole::Detail.style().size * use_environment().clamped_text_scale();
        let widths: Vec<f32> = self
            .options
            .iter()
            .map(|text| fit::ems(text).mul_add(size, SEGMENT_INSET))
            .collect();
        let columns = width().map_or(count, |width| {
            fit::columns(&widths, 2f32.mul_add(-Space::XS, width))
        });
        let rows = count > columns;
        let height = TextRole::Detail.control_height(Dimen::SEGMENTED);
        let mut segments = self.options.iter().enumerate().map(|(index, text)| {
            Segment {
                label: text.clone(),
                selected: index == self.selected,
                enabled: !self.disabled.contains(&index),
                row: rows.then_some(Space::XS.mul_add(-2., height)),
                style: self.style,
                on_press: self
                    .on_select
                    .clone()
                    .map(|handler| Action::new(move || handler.call(index))),
            }
            .into_element()
        });
        let measure = move |e: Event<SizedEventData>| {
            width.set_if_modified(Some(e.area.width()));
        };
        if rows {
            let lines: Vec<Element> = (0..count.div_ceil(columns.max(1)))
                .map(|line| {
                    let cells: Vec<Element> = segments.by_ref().take(columns).collect();
                    // A short last row keeps the column width.
                    let empty = columns - cells.len();
                    rect()
                        .key(line)
                        .width(Size::fill())
                        .horizontal()
                        .content(Content::flex())
                        .children(cells)
                        .children((0..empty).map(|_| rect().width(Size::flex(1.)).into_element()))
                        .into_element()
                })
                .collect();
            return rect()
                .layout(self.layout.clone())
                .height(Size::auto())
                .on_sized(measure)
                .padding(Space::XS)
                .spacing(Space::XS)
                .corner_radius(height / 2.)
                .background(fill)
                .a11y_role(AccessibilityRole::RadioGroup)
                .children(lines);
        }
        rect()
            .layout(self.layout.clone())
            .on_sized(measure)
            .height(Size::px(height))
            .padding(Space::XS)
            .horizontal()
            .content(Content::flex())
            .corner_radius(height / 2.)
            .background(fill)
            .a11y_role(AccessibilityRole::RadioGroup)
            .children(segments)
    }
}

#[derive(Clone, PartialEq)]
struct Segment {
    label: Cow<'static, str>,
    selected: bool,
    enabled: bool,
    /// Height of the segment when the options take several rows.
    row: Option<f32>,
    style: SegmentedStyle,
    on_press: Option<Action>,
}

impl Component for Segment {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let (fill, ink) = match (self.selected, self.style) {
            (true, SegmentedStyle::Soft) => (palette.surface_sunken, palette.ink),
            (true, SegmentedStyle::Strong) => (palette.cta, palette.on_cta),
            (false, _) if press.active() => (palette.surface_raised, palette.ink_muted),
            (false, _) => (palette.surface_raised.with_a(0), palette.ink_subtle),
        };
        let height = self.row.map_or(Size::fill(), Size::px);
        let body = rect()
            .width(Size::flex(1.))
            .height(height)
            .center()
            .corner_radius(16.)
            .background(use_color_transition(fill, Motion::FAST))
            .border(press.focus_border(palette.accent, true))
            .child(
                label()
                    .text(self.label.clone())
                    .text_role(TextRole::Detail)
                    .font_weight(700)
                    .color(ink)
                    .max_lines(1)
                    .text_overflow(TextOverflow::Ellipsis),
            )
            .a11y_builder({
                let selected = self.selected;
                move |node| node.set_selected(selected)
            });
        press.wire(
            body,
            AccessibilityRole::RadioButton,
            self.enabled,
            self.on_press.as_ref(),
        )
    }
}

/// A count from a short range picked on a round track ("Días por semana").
///
/// Penpot `dias-semana`: a 56 px surface track, 4 px inset, 48 px
/// circles side by side, the chosen one filled with the ink color. Circles
/// grow with the text size; when they no longer fit the track's width they
/// flow into balanced rows, so no number is ever cut.
#[derive(Clone, PartialEq)]
pub struct NumberPicker {
    values: Vec<u32>,
    selected: Option<u32>,
    name: Cow<'static, str>,
    on_select: Option<EventHandler<u32>>,
    layout: LayoutData,
}

impl NumberPicker {
    /// Track height at the default text size (Penpot: 56).
    pub const TRACK: f32 = 56.;
    /// Circle diameter at the default text size (Penpot: 48).
    pub const CIRCLE: f32 = 48.;
    /// Track inset around the circles (Penpot: 4).
    pub const INSET: f32 = 4.;

    /// Picker over `values` with `selected` chosen; `name` is what
    /// assistive technology reads for the group ("Días por semana").
    #[must_use]
    pub fn new(
        values: impl IntoIterator<Item = u32>,
        selected: Option<u32>,
        name: impl Into<Cow<'static, str>>,
    ) -> Self {
        Self {
            values: values.into_iter().collect(),
            selected,
            name: name.into(),
            on_select: None,
            layout: LayoutData::default(),
        }
        .width(Size::fill())
    }

    /// Called with the value pressed.
    #[must_use]
    pub fn on_select(mut self, on_select: impl Into<EventHandler<u32>>) -> Self {
        self.on_select = Some(on_select.into());
        self
    }
}

impl LayoutExt for NumberPicker {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for NumberPicker {}

/// Circles per row for `count` circles of `circle` px in a track `width` px
/// wide: all in one row when they fit, else the fewest balanced rows.
fn picker_columns(count: usize, width: f32, circle: f32) -> usize {
    let room = 2f32.mul_add(-NumberPicker::INSET, width);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a handful of circles in a few hundred pixels"
    )]
    let fit = ((room / circle).floor().max(1.) as usize).min(count.max(1));
    let rows = count.max(1).div_ceil(fit);
    count.max(1).div_ceil(rows)
}

impl Component for NumberPicker {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let scale = use_environment().clamped_text_scale().max(1.);
        let circle = Self::CIRCLE * scale;
        let mut width = use_state(|| None::<f32>);
        let count = self.values.len().max(1);
        let columns = width().map_or(count, |width| {
            picker_columns(self.values.len(), width, circle)
        });
        let circles: Vec<Element> = self
            .values
            .iter()
            .map(|&value| {
                NumberCircle {
                    value,
                    selected: self.selected == Some(value),
                    size: circle,
                    on_press: self
                        .on_select
                        .clone()
                        .map(|handler| Action::new(move || handler.call(value))),
                }
                .into_element()
            })
            .collect();
        let rows = circles.chunks(columns).map(|row| {
            rect()
                .width(Size::fill())
                .height(Size::px(circle))
                .horizontal()
                .main_align(Alignment::SpaceBetween)
                .children(row.iter().cloned())
                .into_element()
        });
        let multi = circles.len() > columns;
        rect()
            .layout(self.layout.clone())
            .padding(Self::INSET)
            .spacing(Self::INSET)
            .corner_radius(if multi {
                circle / 2.
            } else {
                Self::INSET + circle / 2.
            })
            .background(palette.surface)
            .a11y_role(AccessibilityRole::RadioGroup)
            .a11y_alt(self.name.to_string())
            .on_sized(move |e: Event<SizedEventData>| {
                width.set_if_modified(Some(e.area.width()));
            })
            .children(rows)
    }
}

#[derive(Clone, PartialEq)]
struct NumberCircle {
    value: u32,
    selected: bool,
    size: f32,
    on_press: Option<Action>,
}

impl Component for NumberCircle {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let (fill, ink) = match (self.selected, press.active()) {
            (true, _) => (palette.ink, palette.ground),
            (false, true) => (palette.surface_raised, palette.ink),
            (false, false) => (palette.surface_raised.with_a(0), palette.ink_muted),
        };
        let body = rect()
            .width(Size::px(self.size))
            .height(Size::px(self.size))
            .center()
            .corner_radius(self.size / 2.)
            .background(use_color_transition(fill, Motion::FAST))
            .border(press.focus_border(palette.accent, true))
            .child(
                label()
                    .text(self.value.to_string())
                    .text_role(TextRole::BodyStrong)
                    .font_size(16. * self.size / NumberPicker::CIRCLE)
                    .font_weight(800)
                    .color(ink)
                    .max_lines(1),
            )
            .a11y_builder({
                let selected = self.selected;
                move |node| node.set_selected(selected)
            });
        press.wire(
            body,
            AccessibilityRole::RadioButton,
            true,
            self.on_press.as_ref(),
        )
    }
}

/// The set logger's big − value + control ("PESO 24 kg", "REPS 10"): an
/// overline, a 34 px value with its unit under it, and 48 px round steps.
#[derive(Clone, PartialEq)]
pub struct NumberStepper {
    label: Cow<'static, str>,
    value: Cow<'static, str>,
    unit: Cow<'static, str>,
    decrement_label: Cow<'static, str>,
    increment_label: Cow<'static, str>,
    at_min: bool,
    at_max: bool,
    on_decrement: Option<Action>,
    on_increment: Option<Action>,
    on_typed: Option<EventHandler<String>>,
    edit_label: Cow<'static, str>,
    layout: LayoutData,
}

impl NumberStepper {
    /// Stepper titled `label`, showing `value` in `unit` (all localized by
    /// the caller: "PESO", "24", "kg").
    #[must_use]
    pub fn new(
        label: impl Into<Cow<'static, str>>,
        value: impl Into<Cow<'static, str>>,
        unit: impl Into<Cow<'static, str>>,
    ) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            unit: unit.into(),
            decrement_label: Cow::Owned(istmo_i18n::t!("uikit-decrease")),
            increment_label: Cow::Owned(istmo_i18n::t!("uikit-increase")),
            at_min: false,
            at_max: false,
            on_decrement: None,
            on_increment: None,
            on_typed: None,
            edit_label: Cow::Owned(istmo_i18n::t!("uikit-type-value")),
            layout: LayoutData::default(),
        }
        .width(Size::fill())
    }

    /// Lets the value be typed: a press on it (or Enter, or a digit,
    /// while it has the keyboard focus) turns it into a field, and the
    /// text arrives here on Enter or when the field is left. Escape keeps
    /// the value. With the keyboard focus, the up and down arrows step it.
    #[must_use]
    pub fn on_typed(mut self, on_typed: impl Into<EventHandler<String>>) -> Self {
        self.on_typed = Some(on_typed.into());
        self
    }

    /// Disables −.
    #[must_use]
    pub const fn at_min(mut self, at_min: bool) -> Self {
        self.at_min = at_min;
        self
    }

    /// Disables +.
    #[must_use]
    pub const fn at_max(mut self, at_max: bool) -> Self {
        self.at_max = at_max;
        self
    }

    /// Called by −.
    #[must_use]
    pub fn on_decrement(mut self, on_decrement: impl Into<Action>) -> Self {
        self.on_decrement = Some(on_decrement.into());
        self
    }

    /// Called by +.
    #[must_use]
    pub fn on_increment(mut self, on_increment: impl Into<Action>) -> Self {
        self.on_increment = Some(on_increment.into());
        self
    }
}

impl LayoutExt for NumberStepper {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for NumberStepper {}

impl Component for NumberStepper {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let scale = use_environment().clamped_text_scale();
        let typing = use_state(|| None::<String>);
        let value = match (&self.on_typed, typing.read().clone()) {
            (Some(on_typed), Some(text)) => TypedValue {
                text,
                current: self.value.clone(),
                typing,
                on_typed: on_typed.clone(),
                unit: self.unit.clone(),
                name: format!("{} {}", self.label, self.unit),
            }
            .into_element(),
            _ => self.shown_value(palette, scale, typing).into_element(),
        };
        rect()
            .layout(self.layout.clone())
            .spacing(Space::SM)
            .child(
                label()
                    .text(self.label.to_uppercase())
                    .text_role(TextRole::Label)
                    .color(palette.ink_subtle),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Center)
                    .child(RoundStep {
                        icon: IconName::Minus,
                        name: self.decrement_label.clone(),
                        enabled: !self.at_min,
                        on_press: self.on_decrement.clone(),
                    })
                    .child(value)
                    .child(RoundStep {
                        icon: IconName::Plus,
                        name: self.increment_label.clone(),
                        enabled: !self.at_max,
                        on_press: self.on_increment.clone(),
                    }),
            )
    }
}

impl NumberStepper {
    /// The value and its unit; pressable and focusable when it can be
    /// typed.
    fn shown_value(
        &self,
        palette: &Palette,
        scale: f32,
        mut typing: State<Option<String>>,
    ) -> Rect {
        // "92.5" and longer would touch the buttons at the full size.
        let digits = match self.value.chars().count() {
            0..=3 => 34.,
            4 => 27.,
            _ => 22.,
        };
        let shown = rect()
            .width(Size::flex(1.))
            .cross_align(Alignment::Center)
            .child(
                // As tall for every value, so nothing moves when a longer
                // one gets smaller digits.
                rect().height(Size::px(42. * scale)).center().child(
                    label()
                        .text(self.value.clone())
                        .text_role(TextRole::BigNumber)
                        .font_size(digits * scale)
                        .letter_spacing(-1.)
                        .color(palette.ink)
                        .max_lines(1),
                ),
            )
            .child(
                label()
                    .text(self.unit.clone())
                    .text_role(TextRole::Caption)
                    .color(palette.ink_subtle),
            )
            .a11y_role(AccessibilityRole::SpinButton);
        let name = format!("{} {} {}", self.label, self.value, self.unit);
        if self.on_typed.is_none() {
            return shown.a11y_alt(name);
        }
        let (decrement, increment) = (self.on_decrement.clone(), self.on_increment.clone());
        let (at_min, at_max) = (self.at_min, self.at_max);
        shown
            .a11y_focusable(true)
            .a11y_alt(format!("{name}, {}", self.edit_label))
            .cursor(CursorIcon::Text)
            .on_press(move |_| typing.set(Some(String::new())))
            .on_key_down(move |event: Event<KeyboardEventData>| match &event.key {
                Key::Named(NamedKey::ArrowUp) if !at_max => {
                    if let Some(increment) = &increment {
                        increment.call();
                    }
                }
                Key::Named(NamedKey::ArrowDown) if !at_min => {
                    if let Some(decrement) = &decrement {
                        decrement.call();
                    }
                }
                Key::Named(NamedKey::Enter) => typing.set(Some(String::new())),
                Key::Character(digit) if digit.chars().all(|c| c.is_ascii_digit()) => {
                    typing.set(Some(digit.clone()));
                }
                _ => {}
            })
    }
}

/// The value of a [`NumberStepper`] being typed. It starts empty over the
/// value it had, so what is typed replaces it; left empty, it stays.
#[derive(Clone, PartialEq)]
struct TypedValue {
    text: String,
    current: Cow<'static, str>,
    typing: State<Option<String>>,
    on_typed: EventHandler<String>,
    unit: Cow<'static, str>,
    name: String,
}

impl Component for TypedValue {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let scale = use_environment().clamped_text_scale();
        let a11y_id = use_a11y();
        let focused = use_focus(a11y_id)().is_focused();
        let text = use_state({
            let start = self.text.clone();
            move || start
        });
        let mut typing = self.typing;
        let mut was_focused = use_state(|| false);
        let mut cancelled = use_state(|| false);
        // Leaving the field (a press elsewhere, Tab) keeps what was typed;
        // Escape keeps the value.
        use_side_effect_with_deps(&focused, {
            let on_typed = self.on_typed.clone();
            move |focused| {
                if *focused {
                    was_focused.set_if_modified(true);
                } else if *was_focused.peek() {
                    let typed = text.peek().clone();
                    if !*cancelled.peek() && !typed.trim().is_empty() {
                        on_typed.call(typed);
                    }
                    typing.set(None);
                }
            }
        });
        let submit = {
            let on_typed = self.on_typed.clone();
            move |typed: String| {
                cancelled.set(true);
                if !typed.trim().is_empty() {
                    on_typed.call(typed);
                }
                typing.set(None);
            }
        };
        let input = Input::new(text)
            .a11y_id(a11y_id)
            .flat()
            .placeholder(self.current.clone())
            .auto_focus(true)
            .width(Size::fill())
            .text_align(TextAlign::Center)
            .background(Color::TRANSPARENT)
            .focus_background(Color::TRANSPARENT)
            .border_fill(Color::TRANSPARENT)
            .focus_border_fill(Color::TRANSPARENT)
            .color(palette.ink)
            .font_size(34. * scale)
            .padding(Gaps::new(0., 0., 0., 0.))
            .on_submit(submit);
        rect()
            .width(Size::flex(1.))
            .padding((0., Space::SM))
            .cross_align(Alignment::Center)
            .on_key_down(move |event: Event<KeyboardEventData>| {
                if event.key == Key::Named(NamedKey::Escape) {
                    cancelled.set(true);
                }
            })
            .child(
                rect()
                    .width(Size::fill())
                    .corner_radius(Radius::FIELD)
                    .border(
                        Border::new()
                            .fill(palette.accent)
                            .width(Stroke::STRONG)
                            .alignment(BorderAlignment::Inner),
                    )
                    .font_weight(TextRole::BigNumber.style().weight)
                    .child(input),
            )
            .child(
                label()
                    .text(self.unit.clone())
                    .text_role(TextRole::Caption)
                    .color(palette.ink_subtle),
            )
            .a11y_alt(self.name.clone())
    }
}

/// 48 px round step of a [`NumberStepper`].
#[derive(Clone, PartialEq)]
struct RoundStep {
    icon: IconName,
    name: Cow<'static, str>,
    enabled: bool,
    on_press: Option<Action>,
}

impl Component for RoundStep {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let fill = if self.enabled && press.active() {
            palette.surface_sunken
        } else {
            palette.surface_raised
        };
        let body = rect()
            .width(Size::px(Dimen::TOUCH))
            .height(Size::px(Dimen::TOUCH))
            .center()
            .corner_radius(Dimen::TOUCH / 2.)
            .background(use_press_fill(fill))
            .border(press.focus_border(palette.accent, true))
            .child(
                Icon::new(self.icon)
                    .size(26.)
                    .weight(2.4)
                    .color(palette.ink),
            )
            .a11y_alt(self.name.to_string());
        press.wire(
            body,
            AccessibilityRole::Button,
            self.enabled,
            self.on_press.as_ref(),
        )
    }
}

/// A row of equal pills for a short ordered scale: how a session felt
/// ("Liviano · Bien · Duro · Al límite"), reps in reserve ("0 · 1 · 2 · 3 ·
/// 4+").
#[derive(Clone, PartialEq)]
pub struct ScaleSelector {
    options: Vec<Cow<'static, str>>,
    selected: Option<usize>,
    name: Cow<'static, str>,
    on_select: Option<EventHandler<usize>>,
    layout: LayoutData,
}

impl ScaleSelector {
    /// Scale announced as `name` over `options`; nothing chosen yet.
    #[must_use]
    pub fn new(name: impl Into<Cow<'static, str>>, options: Vec<Cow<'static, str>>) -> Self {
        Self {
            options,
            selected: None,
            name: name.into(),
            on_select: None,
            layout: LayoutData::default(),
        }
        .width(Size::fill())
    }

    /// The chosen option.
    #[must_use]
    pub const fn selected(mut self, selected: Option<usize>) -> Self {
        self.selected = selected;
        self
    }

    /// Called with the index pressed.
    #[must_use]
    pub fn on_select(mut self, on_select: impl Into<EventHandler<usize>>) -> Self {
        self.on_select = Some(on_select.into());
        self
    }
}

impl LayoutExt for ScaleSelector {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for ScaleSelector {}

impl Component for ScaleSelector {
    fn render(&self) -> impl IntoElement {
        // Measured: the row's width and the widest label at its natural
        // width (an invisible probe). The pills share one row while every
        // label fits a pill; otherwise they flow into balanced rows, so no
        // label is ever cut.
        let mut width = use_state(|| None::<f32>);
        let mut widest = use_state(|| None::<f32>);
        let count = self.options.len().max(1);
        let columns = match (width(), widest()) {
            (Some(width), Some(widest)) => scale_columns(count, width, widest),
            _ => count,
        };
        let options: Vec<Element> = self
            .options
            .iter()
            .enumerate()
            .map(|(index, text)| {
                ScaleOption {
                    label: text.clone(),
                    selected: self.selected == Some(index),
                    on_press: self
                        .on_select
                        .clone()
                        .map(|handler| Action::new(move || handler.call(index))),
                }
                .into_element()
            })
            .collect();
        let rows = options.chunks(columns).map(|row| {
            let blanks = columns - row.len();
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(Space::SM)
                .children(row.iter().cloned())
                .children((0..blanks).map(|_| rect().width(Size::flex(1.)).into_element()))
                .into_element()
        });
        let probe = rect()
            .position(Position::new_absolute())
            .opacity(0.)
            .on_sized(move |e: Event<SizedEventData>| {
                widest.set_if_modified(Some(e.area.width()));
            })
            .children(self.options.iter().map(|text| {
                label()
                    .text(text.clone())
                    .text_role(TextRole::Detail)
                    .font_weight(700)
                    .max_lines(1)
                    .into_element()
            }));
        rect()
            .layout(self.layout.clone())
            .spacing(Space::SM)
            .a11y_role(AccessibilityRole::RadioGroup)
            .a11y_alt(self.name.to_string())
            .on_sized(move |e: Event<SizedEventData>| {
                width.set_if_modified(Some(e.area.width()));
            })
            .children(rows)
            .child(probe)
    }
}

/// Pills per row for `count` options in a row `width` px wide whose widest
/// label is `widest` px: all in one row when they fit, else the fewest rows
/// that fit, balanced (four options that fit three per row go two and two).
fn scale_columns(count: usize, width: f32, widest: f32) -> usize {
    let pill = 2f32.mul_add(ScaleOption::INSET, widest);
    let (mut fit, mut used) = (0, -Space::SM);
    while fit < count && used + Space::SM + pill <= width {
        used += Space::SM + pill;
        fit += 1;
    }
    let rows = count.div_ceil(fit.max(1));
    count.div_ceil(rows)
}

#[derive(Clone, PartialEq)]
struct ScaleOption {
    label: Cow<'static, str>,
    selected: bool,
    on_press: Option<Action>,
}

impl ScaleOption {
    /// Minimum space between the label and the pill's ends.
    const INSET: f32 = 8.;
}

impl Component for ScaleOption {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let press = use_press();
        let (fill, border, ink) = if self.selected {
            (palette.surface_raised, palette.ink, palette.ink)
        } else if press.active() {
            (palette.surface_raised, palette.line, palette.ink_muted)
        } else {
            (
                palette.surface_raised.with_a(0),
                palette.line,
                palette.ink_muted,
            )
        };
        let border = press.focus_border(palette.accent, true).unwrap_or_else(|| {
            Border::new()
                .fill(use_color_transition(border, Motion::FAST))
                .width(Stroke::REGULAR)
                .alignment(BorderAlignment::Inner)
        });
        let height = TextRole::Detail.control_height(Dimen::SEGMENTED);
        let body = rect()
            .width(Size::flex(1.))
            .height(Size::px(height))
            .center()
            .corner_radius(height / 2.)
            .background(use_press_fill(fill))
            .padding((0., Self::INSET))
            .border(border)
            .child(
                label()
                    .text(self.label.clone())
                    .text_role(TextRole::Detail)
                    .font_weight(700)
                    .color(ink)
                    .max_lines(1),
            )
            .a11y_builder({
                let selected = self.selected;
                move |node| node.set_selected(selected)
            });
        press.wire(
            body,
            AccessibilityRole::RadioButton,
            true,
            self.on_press.as_ref(),
        )
    }
}

/// Continuous or stepped value on a track (portion size, target weight
/// change per week). The caller owns the value in `0.0..=1.0` and the
/// formatted text the slider announces.
#[derive(Clone, PartialEq)]
pub struct Slider {
    value: f32,
    steps: Option<u16>,
    name: Cow<'static, str>,
    value_text: Cow<'static, str>,
    enabled: bool,
    on_change: Option<EventHandler<f32>>,
    layout: LayoutData,
}

impl Slider {
    /// Slider at `value` (clamped to `0.0..=1.0`), announced as `name`.
    #[must_use]
    pub fn new(value: f32, name: impl Into<Cow<'static, str>>) -> Self {
        Self {
            value: value.clamp(0., 1.),
            steps: None,
            name: name.into(),
            value_text: Cow::Borrowed(""),
            enabled: true,
            on_change: None,
            layout: LayoutData::default(),
        }
        .width(Size::fill())
    }

    /// Snap to `steps` equal intervals (4 = 0, ¼, ½, ¾, 1).
    #[must_use]
    pub const fn steps(mut self, steps: u16) -> Self {
        self.steps = Some(steps);
        self
    }

    /// What screen readers say for the value ("150 g").
    #[must_use]
    pub fn value_text(mut self, value_text: impl Into<Cow<'static, str>>) -> Self {
        self.value_text = value_text.into();
        self
    }

    /// Disabled sliders are dimmed and ignore input.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Called with the new value while dragging, on click and on arrow
    /// keys.
    #[must_use]
    pub fn on_change(mut self, on_change: impl Into<EventHandler<f32>>) -> Self {
        self.on_change = Some(on_change.into());
        self
    }
}

impl LayoutExt for Slider {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for Slider {}

/// Thumb diameter of a [`Slider`].
const THUMB: f32 = 24.;

/// Layer offset that keeps the thumb above the track and its fill.
const THUMB_LAYER: i16 = 2;

/// The round thumb of a [`Slider`], `x` px from the track start.
fn slider_thumb(fill: Color, ring: Color, x: f32) -> Rect {
    rect()
        .position(
            Position::new_absolute()
                .top((Dimen::ICON_BUTTON - THUMB) / 2.)
                .left(x),
        )
        // Freya paints by depth (parent layer + 1): the track fill is two
        // levels below the slider and the thumb only one, so without a raise
        // the fill paints over the thumb.
        .layer(THUMB_LAYER)
        .width(Size::px(THUMB))
        .height(Size::px(THUMB))
        .corner_radius(THUMB / 2.)
        .background(fill)
        .border(
            Border::new()
                .fill(ring)
                .width(Stroke::STRONG + 1.)
                .alignment(BorderAlignment::Outer),
        )
}

impl Component for Slider {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let a11y_id = use_a11y();
        let focus = use_focus(a11y_id);
        let mut area = use_state(Area::default);
        let mut dragging = use_state(|| false);
        let value = self.value;
        let steps = self.steps.filter(|steps| *steps > 0).map(f32::from);
        let snap = move |raw: f32| {
            let raw = raw.clamp(0., 1.);
            steps.map_or(raw, |steps| (raw * steps).round() / steps)
        };
        let key_step = steps.map_or(0.05, |steps| 1. / steps);
        let at = move |x: f64| {
            let area = *area.peek();
            let travel = (area.width() - THUMB).max(1.);
            #[expect(clippy::cast_possible_truncation, reason = "logical px fit in f32")]
            let x = x as f32;
            snap((x - area.min_x() - THUMB / 2.) / travel)
        };
        let offset = use_number_transition(value, Motion::FAST);
        let on_change = self.on_change.clone();
        let interactive = self.enabled && on_change.is_some();
        let travel = (area.read().width() - THUMB).max(0.);
        let fill_width = Size::px(travel.mul_add(offset, THUMB / 2.));
        let thumb_ring = if *focus.read() == Focus::Keyboard {
            palette.accent
        } else {
            palette.ground
        };
        let body = rect()
            .layout(self.layout.clone())
            .height(Size::px(Dimen::ICON_BUTTON))
            .content(Content::flex())
            .main_align(Alignment::Center)
            .a11y_id(a11y_id)
            .a11y_role(AccessibilityRole::Slider)
            .a11y_alt(format!("{} {}", self.name, self.value_text))
            .a11y_focusable(interactive)
            .a11y_enabled(self.enabled)
            .maybe(!self.enabled, |el| el.opacity(DISABLED_OPACITY))
            .on_sized(move |e: Event<SizedEventData>| area.set_if_modified(e.area))
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::px(6.))
                    .corner_radius(3.)
                    .background(palette.surface_sunken)
                    .child(
                        rect()
                            .width(fill_width)
                            .height(Size::fill())
                            .corner_radius(3.)
                            .background(palette.accent),
                    ),
            )
            .child(slider_thumb(palette.cta, thumb_ring, travel * offset));
        let Some(on_change) = on_change.filter(|_| interactive) else {
            return body;
        };
        let on_key = on_change.clone();
        let on_down = on_change.clone();
        body.cursor(CursorIcon::Pointer)
            .on_key_down(move |e: Event<KeyboardEventData>| {
                let next = match e.key {
                    Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => value - key_step,
                    Key::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => value + key_step,
                    Key::Named(NamedKey::Home) => 0.,
                    Key::Named(NamedKey::End) => 1.,
                    _ => return,
                };
                e.stop_propagation();
                on_key.call(snap(next));
            })
            .on_pointer_down(move |e: Event<PointerEventData>| {
                if !e.data().is_primary() {
                    return;
                }
                a11y_id.request_focus();
                dragging.set(true);
                on_down.call(at(e.global_location().x));
            })
            .on_capture_global_pointer_move(move |e: Event<PointerEventData>| {
                if *dragging.peek() {
                    e.prevent_default();
                    on_change.call(at(e.global_location().x));
                }
            })
            .on_global_pointer_up(move |_| dragging.set_if_modified(false))
    }
}
