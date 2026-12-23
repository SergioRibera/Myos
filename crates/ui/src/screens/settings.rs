//! Ajustes (M9, DB7): every setting by group, and each section.
//!
//! Phones show the index (M9) and push a section over it (A1–A11);
//! medium and expanded widths show the index beside the chosen section
//! (DB7). The sections live in `settings_*` and `professionals`; this
//! module holds the index, the frame a section draws in, and the pieces
//! they share (server states, group lists).

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::state::Remote;
use myos_app::{AuthState, SyncPhase};
use myos_core::profile::{Sex, Theme};
use myos_uikit::{self as ui, IconName};

use super::common::{self, nav_bar, page};
use crate::context::{use_data, use_nav, use_observable, use_shell};
use crate::messages::MessageId as _;
use crate::nav::{Route, Section, Sheet};

/// The settings screen: the index, one section, or both side by side.
#[derive(Clone, PartialEq)]
pub struct SettingsScreen(pub Option<Section>);

/// How a section is framed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    /// A page of its own with a back bar (phones).
    Page,
    /// The detail pane beside the index (DB7).
    Panel,
}

/// Section shown beside the index when none is chosen (DB7 opens on
/// Apariencia).
const FIRST: Section = Section::Appearance;

/// The title of a section.
#[must_use]
pub fn title(section: Section) -> String {
    common::t(match section {
        Section::Account => "settings-account",
        Section::Appearance => "settings-appearance",
        Section::Language => "settings-language",
        Section::Units => "settings-units",
        Section::Notifications => "settings-notifications",
        Section::Goal => "settings-goal",
        Section::Body => "settings-body",
        Section::Equipment => "settings-equipment",
        Section::Ranges => "settings-ranges",
        Section::Cycle => "settings-cycle",
        Section::Health => "settings-health",
        Section::Professionals => "settings-professionals",
        Section::Export => "settings-export",
        Section::DeleteAccount => "settings-delete",
        Section::About => "settings-about",
    })
}

const fn icon(section: Section) -> IconName {
    match section {
        Section::Account | Section::Body => IconName::Profile,
        Section::Appearance => IconName::Sun,
        Section::Language => IconName::Globe,
        Section::Units => IconName::Scale,
        Section::Notifications => IconName::Bell,
        Section::Goal => IconName::Progress,
        Section::Equipment => IconName::Dumbbell,
        Section::Ranges => IconName::Body,
        Section::Cycle => IconName::Calendar,
        Section::Health => IconName::Heart,
        Section::Professionals => IconName::Users,
        Section::Export => IconName::Upload,
        Section::DeleteAccount => IconName::Alert,
        Section::About => IconName::Info,
    }
}

/// The groups of the index, in order, with their sections.
const GROUPS: [(&str, &[Section]); 5] = [
    ("settings-group-account", &[Section::Account]),
    (
        "settings-group-general",
        &[
            Section::Appearance,
            Section::Language,
            Section::Units,
            Section::Notifications,
        ],
    ),
    (
        "settings-group-training",
        &[
            Section::Goal,
            Section::Body,
            Section::Equipment,
            Section::Ranges,
            Section::Cycle,
        ],
    ),
    (
        "settings-group-data",
        &[
            Section::Health,
            Section::Professionals,
            Section::Export,
            Section::DeleteAccount,
        ],
    ),
    ("settings-group-about", &[Section::About]),
];

/// What the index says next to each row, read once per data change.
#[derive(Debug, Clone, PartialEq, Default)]
struct Summary {
    theme: Option<Theme>,
    units: String,
    goal: Option<String>,
    equipment: usize,
    own_ranges: usize,
    reminders: usize,
    female: bool,
    cycle_on: bool,
}

fn summary(core: &crate::context::Core) -> Summary {
    let settings = core.settings();
    let view = settings.view();
    let Some(view) = view.data() else {
        return Summary::default();
    };
    let units = view.units;
    let ranges = settings.ranges();
    Summary {
        theme: Some(view.preferences.theme),
        units: t!(
            "settings-units-summary",
            mass = crate::format::mass_label(units),
            distance = distance_label(units)
        ),
        goal: view
            .goal
            .map(|period| super::suggestion::goal_name(period.goal)),
        equipment: view.equipment.len(),
        own_ranges: ranges
            .data()
            .map_or(0, myos_app::settings::RangesView::set_by_user),
        reminders: core.reminders().view().data().map_or(0, |reminders| {
            reminders
                .reminders
                .iter()
                .filter(|(_, reminder)| reminder.enabled)
                .count()
        }),
        female: view.profile.sex == Some(Sex::Female),
        cycle_on: core
            .wellbeing()
            .cycle_unavailable()
            .is_ok_and(|unavailable| unavailable.is_none()),
    }
}

/// How many equipment profiles there are, in words.
#[must_use]
pub fn equipment_summary(count: usize) -> String {
    if count == 0 {
        common::t("settings-equipment-summary-zero")
    } else {
        t!("settings-equipment-summary", count = count as i64)
    }
}

/// `km` or `mi`.
#[must_use]
pub fn distance_label(units: myos_app::quantity::Units) -> String {
    common::t(match units.distance {
        myos_core::profile::DistanceUnit::Kilometer => "settings-unit-km",
        myos_core::profile::DistanceUnit::Mile => "settings-unit-mi",
    })
}

/// The name of a theme.
#[must_use]
pub fn theme_name(theme: Theme) -> String {
    common::t(match theme {
        Theme::System => "settings-theme-system",
        Theme::Light => "settings-theme-light",
        Theme::Dark => "settings-theme-dark",
    })
}

/// The language the interface is in now, as its own name.
#[must_use]
pub fn language_name(language: &str) -> String {
    common::t(match language {
        "es" => "settings-language-es",
        _ => "settings-language-en",
    })
}

/// How long ago `then_ms` was (`hace 2 min`).
#[must_use]
pub fn ago(then_ms: i64, now_ms: i64) -> String {
    let minutes = (now_ms - then_ms).max(0) / 60_000;
    if minutes < 1 {
        common::t("settings-ago-now")
    } else if minutes < 60 {
        t!("settings-ago-minutes", count = minutes)
    } else if minutes < 48 * 60 {
        t!("settings-ago-hours", count = minutes / 60)
    } else {
        t!("settings-ago-days", count = minutes / (24 * 60))
    }
}

/// An instant as the day and time on the user's clock.
#[must_use]
pub fn when(at_ms: i64, core: &crate::context::Core) -> String {
    let Ok(at) = jiff::Timestamp::from_millisecond(at_ms) else {
        return String::new();
    };
    let offset = jiff::tz::Offset::from_seconds(i32::from(core.offset_min()) * 60)
        .unwrap_or(jiff::tz::Offset::UTC);
    let local = offset.to_datetime(at);
    let minute =
        u16::try_from(local.hour()).unwrap_or(0) * 60 + u16::try_from(local.minute()).unwrap_or(0);
    t!(
        "settings-when",
        day = crate::format::relative_day(local.date(), core.today()),
        time = crate::format::time_of_day(minute)
    )
}

/// A day of an instant on the user's clock (`24 oct`).
#[must_use]
pub fn day_of(at_ms: i64, core: &crate::context::Core) -> String {
    let Ok(at) = jiff::Timestamp::from_millisecond(at_ms) else {
        return String::new();
    };
    let offset = jiff::tz::Offset::from_seconds(i32::from(core.offset_min()) * 60)
        .unwrap_or(jiff::tz::Offset::UTC);
    crate::format::day_month(offset.to_datetime(at).date())
}

/// The footer of the index: version and where sync stands.
fn footer(core: &crate::context::Core, status: &myos_app::SyncStatus) -> String {
    let version = env!("CARGO_PKG_VERSION");
    match (&status.phase, status.last_synced_at_ms) {
        (SyncPhase::NotSignedIn, _) => t!("settings-footer-local", version = version),
        (SyncPhase::Idle, Some(at)) => t!(
            "settings-footer-synced",
            version = version,
            ago = ago(at, core.now().as_millisecond())
        ),
        (phase, _) => t!(
            "settings-footer-phase",
            version = version,
            phase = common::t(phase.message_id())
        ),
    }
}

impl Component for SettingsScreen {
    fn render(&self) -> impl IntoElement {
        let class = ui::use_width_class();
        if class == ui::WidthClass::Compact {
            return match self.0 {
                Some(section) => SectionView {
                    section,
                    frame: Frame::Page,
                }
                .into_element(),
                None => Index { chosen: None }.into_element(),
            };
        }
        let chosen = self.0.unwrap_or(FIRST);
        rect()
            .expanded()
            .child(
                ui::SafeArea::new(ui::Edges::TOP).child(
                    rect()
                        .width(Size::fill())
                        .height(Size::fill())
                        .padding((ui::Space::LG, class.gutter(), ui::Space::LG, class.gutter()))
                        .spacing(ui::Space::LG)
                        .child(
                            ui::Text::new(common::t("settings-title"))
                                .role(ui::TextRole::PageTitle),
                        )
                        .child(
                            rect().width(Size::fill()).height(Size::fill()).child(
                                ui::SplitView::new(
                                    Index {
                                        chosen: Some(chosen),
                                    },
                                    rect()
                                        .width(Size::fill())
                                        .height(Size::fill())
                                        .corner_radius(20.)
                                        .background(ui::use_theme().palette.surface)
                                        .child(
                                            rect()
                                                .width(Size::fill())
                                                .height(Size::fill())
                                                .key(format!("{chosen:?}"))
                                                .child(SectionView {
                                                    section: chosen,
                                                    frame: Frame::Panel,
                                                }),
                                        ),
                                )
                                .focus(ui::PaneFocus::Detail)
                                .list_width(260.),
                            ),
                        ),
                ),
            )
            .into_element()
    }
}

/// M9's groups (phones) or DB7's index (wide, `chosen` highlighted).
#[derive(Clone, PartialEq)]
struct Index {
    chosen: Option<Section>,
}

impl Component for Index {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let summary = use_data(summary);
        let core = shell.core().clone();
        let (_, auth) = use_observable({
            let core = core.clone();
            move || core.auth_state()
        });
        let (_, sync) = use_observable({
            let core = core.clone();
            move || core.sync_status()
        });
        let summary = summary.read().clone();
        let auth = auth.read().clone();
        let wide = self.chosen.is_some();
        let large_text = ui::use_environment().text_scale > 1.3;
        let language = istmo_i18n::I18n::global().chosen_language().map_or_else(
            || common::t("settings-language-system"),
            |language| language_name(language.primary()),
        );
        let value = |section: Section| -> Option<String> {
            match section {
                Section::Account => Some(match &auth {
                    AuthState::SignedIn(_) => common::t("settings-account-signed-in"),
                    AuthState::SignInRequired { .. } => common::t("settings-account-expired"),
                    _ => common::t("settings-account-none"),
                }),
                Section::Appearance => summary.theme.map(theme_name),
                Section::Language => Some(language.clone()),
                Section::Units => Some(summary.units.clone()),
                Section::Notifications => Some(if summary.reminders == 0 {
                    common::t("settings-notifications-summary-zero")
                } else {
                    t!(
                        "settings-notifications-summary",
                        count = summary.reminders as i64
                    )
                }),
                Section::Goal => summary.goal.clone(),
                Section::Equipment => Some(equipment_summary(summary.equipment)),
                Section::Ranges => Some(common::t(if summary.own_ranges > 0 {
                    "settings-ranges-custom"
                } else {
                    "settings-ranges-goal"
                })),
                Section::Cycle => Some(common::t(if summary.cycle_on {
                    "settings-on"
                } else {
                    "settings-off"
                })),
                Section::Health => Some(common::t(core.health().availability().message_id_short())),
                Section::Export => Some(common::t("settings-export-summary")),
                Section::DeleteAccount => match &auth {
                    AuthState::SignedIn(view) => view.deletion_due_at_ms.map(|due| {
                        t!("settings-delete-scheduled-short", date = day_of(due, &core))
                    }),
                    _ => None,
                },
                Section::Body | Section::Professionals | Section::About => None,
            }
        };
        let mut children: Vec<Element> = Vec::new();
        if !wide {
            children.push(nav_bar(common::t("settings-title")).into_element());
        }
        for (header, sections) in GROUPS {
            let rows: Vec<Section> = sections
                .iter()
                .copied()
                .filter(|section| *section != Section::Cycle || summary.female)
                .collect();
            children.push(ui::SectionHeader::new(common::t(header).to_uppercase()).into_element());
            if wide {
                // DB7's index: plain rows, the chosen one filled.
                children.extend(rows.into_iter().map(|section| {
                    index_row(section, self.chosen == Some(section), nav).into_element()
                }));
                continue;
            }
            let mut group = ui::ListGroup::new();
            for section in rows {
                let destructive = section == Section::DeleteAccount;
                let mut row = ui::ListRow::new(title(section))
                    .leading(ui::Leading::Icon(icon(section)))
                    .destructive(destructive)
                    .selected(self.chosen == Some(section))
                    .on_press(move || {
                        let mut nav = nav.write();
                        if wide {
                            nav.replace(Route::Settings(Some(section)));
                        } else {
                            nav.push(Route::Settings(Some(section)));
                        }
                    });
                if !wide {
                    row = row.trailing(ui::Trailing::Chevron);
                    // With large text the value goes under the name, so
                    // neither breaks inside a word.
                    match value(section) {
                        Some(value) if large_text => row = row.subtitle(value),
                        Some(value) => row = row.value(value),
                        None => {}
                    }
                }
                group = group.row(row);
            }
            children.push(group.into_element());
        }
        children.push(
            ui::Text::new(footer(&core, &sync.read()))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted)
                .into_element(),
        );
        if wide {
            ui::ScrollArea::new()
                .child(
                    rect()
                        .width(Size::fill())
                        .corner_radius(20.)
                        .background(ui::use_theme().palette.surface)
                        .padding(ui::Space::MD)
                        .spacing(ui::Space::SM)
                        .children(children),
                )
                .into_element()
        } else {
            page(children)
        }
    }
}

/// One section of DB7's index: its name, filled when chosen, in the
/// destructive tone for deleting the account.
#[derive(Clone, PartialEq)]
struct IndexRow {
    section: Section,
    chosen: bool,
    nav: State<crate::nav::Nav>,
}

const fn index_row(section: Section, chosen: bool, nav: State<crate::nav::Nav>) -> IndexRow {
    IndexRow {
        section,
        chosen,
        nav,
    }
}

impl Component for IndexRow {
    fn render(&self) -> impl IntoElement {
        let palette = ui::use_theme().palette;
        let mut hovering = use_state(|| false);
        let section = self.section;
        let mut nav = self.nav;
        let color = if section == Section::DeleteAccount {
            palette.excess
        } else if self.chosen {
            palette.ink
        } else {
            palette.ink_muted
        };
        let fill = if self.chosen {
            Some(palette.nav_selected)
        } else if hovering() {
            Some(palette.surface_raised)
        } else {
            None
        };
        rect()
            .width(Size::fill())
            .padding((ui::use_row_density().pick(11., 7.), 12.))
            .corner_radius(12.)
            .map(fill, BackgroundExt::background)
            .cursor(CursorIcon::Pointer)
            .a11y_role(AccessibilityRole::Button)
            .a11y_focusable(true)
            .on_pointer_over(move |_| hovering.set_if_modified(true))
            .on_pointer_out(move |_| hovering.set_if_modified(false))
            .on_press(move |_| {
                nav.write().replace(Route::Settings(Some(section)));
            })
            .child(
                label()
                    .text(title(section))
                    .font_size(14.)
                    .font_weight(if self.chosen {
                        FontWeight::BOLD
                    } else {
                        FontWeight::SEMI_BOLD
                    })
                    .color(color)
                    .max_lines(1),
            )
    }
}

/// A health availability's short form for the index.
trait ShortMessage {
    fn message_id_short(&self) -> &'static str;
}

impl ShortMessage for myos_app::health::HealthAvailability {
    fn message_id_short(&self) -> &'static str {
        match self {
            Self::Available => "settings-health-short-available",
            Self::NotInstalled => "settings-health-short-not-installed",
            Self::UpdateRequired => "settings-health-short-update",
            Self::Unsupported => "settings-health-short-unsupported",
            Self::Restricted => "settings-health-short-restricted",
        }
    }
}

/// One section in its frame.
#[derive(Clone, PartialEq)]
struct SectionView {
    section: Section,
    frame: Frame,
}

impl Component for SectionView {
    fn render(&self) -> impl IntoElement {
        let frame = self.frame;
        match self.section {
            Section::Account => super::settings_account::AccountSection(frame).into_element(),
            Section::Appearance => super::settings_general::AppearanceSection(frame).into_element(),
            Section::Language => super::settings_general::LanguageSection(frame).into_element(),
            Section::Units => super::settings_general::UnitsSection(frame).into_element(),
            Section::Notifications => {
                super::settings_general::NotificationsSection(frame).into_element()
            }
            Section::Goal => super::settings_training::GoalSection(frame).into_element(),
            Section::Body => super::settings_training::BodySection(frame).into_element(),
            Section::Equipment => super::settings_training::EquipmentSection(frame).into_element(),
            Section::Ranges => super::settings_training::RangesSection(frame).into_element(),
            Section::Cycle => super::settings_training::CycleSection(frame).into_element(),
            Section::Health => super::settings_account::HealthSection(frame).into_element(),
            Section::Professionals => {
                super::professionals::ProfessionalsSection(frame).into_element()
            }
            Section::Export => super::settings_account::ExportSection(frame).into_element(),
            Section::DeleteAccount => super::settings_account::DeleteSection(frame).into_element(),
            Section::About => super::settings_account::AboutSection(frame).into_element(),
        }
    }
}

/// A section's content in its frame: a page with a back bar, or the
/// detail pane with its title.
#[must_use]
pub fn framed(frame: Frame, section: Section, children: Vec<Element>) -> Element {
    framed_with(frame, section, None, children)
}

/// [`framed`] with an action at the end of the title row ("Nuevo").
#[must_use]
pub fn framed_with(
    frame: Frame,
    section: Section,
    trailing: Option<Element>,
    children: Vec<Element>,
) -> Element {
    match frame {
        Frame::Page => {
            let bar = nav_bar(title(section));
            let bar = match trailing {
                Some(trailing) => bar.trailing(trailing),
                None => bar,
            };
            let mut all = vec![bar.into_element()];
            all.extend(children);
            page(all)
        }
        Frame::Panel => {
            ui::ScrollArea::new()
                .child(
                    rect()
                        .width(Size::fill())
                        .padding((ui::Space::XL, ui::Space::XL, ui::Space::XXL, ui::Space::XL))
                        .spacing(ui::Space::LG)
                        .child(
                            rect()
                                .width(Size::fill())
                                .horizontal()
                                .content(Content::flex())
                                .cross_align(Alignment::Center)
                                .child(rect().width(Size::flex(1.)).child(
                                    ui::Text::new(title(section)).role(ui::TextRole::Title1),
                                ))
                                .maybe_child(trailing),
                        )
                        .children(children),
                )
                .into_element()
        }
    }
}

/// A group of rows under its header (M9's grouped lists).
#[must_use]
pub fn group(header: &str, rows: Vec<ui::ListRow>) -> Vec<Element> {
    let mut list = ui::ListGroup::new();
    for row in rows {
        list = list.row(row);
    }
    vec![
        ui::SectionHeader::new(common::t(header).to_uppercase()).into_element(),
        list.into_element(),
    ]
}

/// A short muted paragraph under a group.
#[must_use]
pub fn note(text: impl Into<String>) -> Element {
    ui::Text::new(text.into())
        .role(ui::TextRole::Detail)
        .tone(ui::Tone::Muted)
        .into_element()
}

/// A failed command, under the control that started it.
#[must_use]
pub fn action_error(action: &myos_app::Action) -> Option<Element> {
    match action {
        myos_app::Action::Failed(error) => Some(
            ui::Banner::new(
                ui::Signal::Excess,
                IconName::Alert,
                crate::messages::error_text(error),
            )
            .into_element(),
        ),
        myos_app::Action::Idle | myos_app::Action::Running | myos_app::Action::Done => None,
    }
}

/// What a server read shows besides its data: loading with nothing yet,
/// offline (with the time of the data still shown), failed (retry), or
/// sign-in required. `None` when the data is fresh.
#[must_use]
pub fn remote_status<T: Clone>(
    remote: &Remote<T>,
    now_ms: i64,
    retry: impl FnMut() + 'static,
) -> Option<Element> {
    let mut nav = use_nav();
    match remote {
        Remote::Ready { .. } | Remote::Loading { previous: Some(_) } => None,
        Remote::Idle | Remote::Loading { previous: None } => Some(
            rect()
                .width(Size::fill())
                .padding(ui::Space::LG)
                .center()
                .child(ui::Spinner::new())
                .into_element(),
        ),
        Remote::Offline {
            previous,
            fetched_at_ms,
        } => {
            let text = match (previous, fetched_at_ms) {
                (Some(_), Some(at)) => t!("settings-offline-since", ago = ago(*at, now_ms)),
                (Some(_), None) => common::t("settings-offline-previous"),
                (None, _) => common::t("settings-offline-nothing"),
            };
            Some(
                ui::Banner::new(ui::Signal::Neutral, IconName::WifiOff, text)
                    .action(common::t("action-retry"), retry)
                    .into_element(),
            )
        }
        Remote::Failed { error, .. } => Some(common::failed(error, Some(ui::Action::new(retry)))),
        Remote::SignInRequired => Some(
            ui::Card::new()
                .width(Size::fill())
                .child(
                    ui::EmptyState::new(
                        common::t("settings-sign-in-title"),
                        common::t("settings-sign-in-body"),
                    )
                    .art(ui::EmptyArt::Icon(IconName::Lock))
                    .action(
                        common::t("me-sign-in"),
                        Some(IconName::Profile),
                        move || {
                            nav.write().open(Sheet::SignIn);
                        },
                    ),
                )
                .into_element(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ago_counts_minutes_hours_then_days() {
        assert_eq!(ago(0, 30_000), common::t("settings-ago-now"));
        assert!(ago(0, 5 * 60_000).contains('5'));
        assert!(ago(0, 3 * 3_600_000).contains('3'));
        assert!(ago(0, 4 * 86_400_000).contains('4'));
    }
}
