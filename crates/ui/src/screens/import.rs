//! Importar historial: workouts from another app's CSV export.
//!
//! Strong, Hevy or a spreadsheet: pick the file, review what it holds with
//! each exercise matched to a Myos exercise, import, then see what was
//! written (or undo it).

use freya::prelude::*;
use istmo_i18n::t;
use myos_app::UserError;
use myos_core::import::{ImportSource, RowProblem};
use myos_uikit::{self as ui, IconName};

use super::common::{self, nav_bar, page_with};
use crate::context::{Shell, use_nav, use_shell};
use crate::messages::error_text;
use crate::nav::{ImportDraft, LibraryPurpose, NamedChoice, Nav, Route, Sheet, Tab};
use crate::platform::{Haptic, OpenKind, OpenOutcome};

/// Skipped rows listed by their line before the rest are only counted.
const LINES_SHOWN: usize = 5;

/// Why the file is not on screen.
#[derive(Debug, Clone, PartialEq)]
enum Problem {
    /// The picker could not give it.
    Open(OpenOutcome),
    /// The file could not be read or written.
    App(UserError),
}

/// The import screen.
#[derive(Clone, PartialEq)]
pub struct ImportScreen;

impl Component for ImportScreen {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let nav = use_nav();
        let opening = use_state(|| false);
        let problem = use_state(|| None::<Problem>);
        let confirm_undo = use_state(|| false);
        let draft = nav.read().import().cloned();
        let top = vec![nav_bar(common::t("import-title")).into_element()];
        let mut children = Vec::new();
        let mut confirm = None;
        match draft {
            None => children.extend(start(&shell, nav, opening, problem)),
            Some(draft) => match &draft.report {
                None => {
                    let (rows, action) = review(&shell, nav, &draft, problem);
                    children.extend(rows);
                    confirm = Some(action);
                }
                Some(report) => {
                    children.extend(done(&shell, nav, &draft, report, confirm_undo));
                }
            },
        }
        page_with(common::PAGE_WIDTH, top, children).maybe_bottom(confirm)
    }
}

fn source_name(source: ImportSource) -> String {
    common::t(match source {
        ImportSource::Strong => "import-source-strong",
        ImportSource::Hevy => "import-source-hevy",
        ImportSource::Generic => "import-source-generic",
    })
}

const fn problem_id(problem: RowProblem) -> &'static str {
    match problem {
        RowProblem::Date => "import-skip-date",
        RowProblem::Exercise => "import-skip-exercise",
        RowProblem::Value => "import-skip-value",
        RowProblem::Empty => "import-skip-empty",
        RowProblem::NotASet => "import-skip-not-a-set",
    }
}

fn problem_banner(problem: &Problem) -> Option<Element> {
    let text = match problem {
        Problem::Open(OpenOutcome::Cancelled | OpenOutcome::Opened(_)) => return None,
        Problem::Open(OpenOutcome::Unavailable) => common::t("import-no-picker"),
        Problem::Open(OpenOutcome::TooLarge) => common::t("error-import-too-large"),
        Problem::Open(OpenOutcome::Failed) => common::t("import-open-failed"),
        Problem::App(error) => error_text(error),
    };
    Some(ui::Banner::new(ui::Signal::Excess, IconName::Alert, text).into_element())
}

/// Before a file: what can be imported and the button that picks it.
fn start(
    shell: &Shell,
    mut nav: State<Nav>,
    mut opening: State<bool>,
    mut problem: State<Option<Problem>>,
) -> Vec<Element> {
    let palette = ui::use_theme().palette;
    let mut out = vec![
        ui::Card::new()
            .width(Size::fill())
            .spacing(ui::Space::MD)
            .child(
                ui::Icon::new(IconName::Upload)
                    .size(32.)
                    .color(palette.accent),
            )
            .child(ui::Text::new(common::t("import-start-title")).role(ui::TextRole::Title2))
            .child(
                ui::Text::new(common::t("import-start-body"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted),
            )
            .child(
                ui::Text::new(common::t("import-start-steps"))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted),
            )
            .into_element(),
    ];
    if let Some(banner) = problem.read().as_ref().and_then(problem_banner) {
        out.push(banner);
    }
    let pick = shell.clone();
    out.push(
        ui::Button::primary(common::t("import-pick"))
            .size(ui::ButtonSize::Large)
            .icon(IconName::Upload)
            .expanded()
            .loading(opening())
            .on_press(move || {
                if *opening.peek() {
                    return;
                }
                opening.set(true);
                problem.set(None);
                let outcome = pick.platform().open_file(OpenKind::Csv);
                let read = pick.clone();
                spawn(async move {
                    let outcome = outcome.recv_async().await.unwrap_or(OpenOutcome::Failed);
                    opening.set(false);
                    match outcome {
                        OpenOutcome::Opened(bytes) => match read.core().imports().review(bytes) {
                            Ok(review) => nav.write().set_import(ImportDraft::new(review)),
                            Err(error) => {
                                read.haptic(Haptic::Warning);
                                problem.set(Some(Problem::App(error.user_error())));
                            }
                        },
                        other => problem.set(Some(Problem::Open(other))),
                    }
                });
            })
            .into_element(),
    );
    out.push(
        ui::Text::new(common::t("import-private"))
            .role(ui::TextRole::Detail)
            .tone(ui::Tone::Muted)
            .into_element(),
    );
    out
}

/// What the file holds, its exercises matched, and the import button.
fn review(
    shell: &Shell,
    mut nav: State<Nav>,
    draft: &ImportDraft,
    mut problem: State<Option<Problem>>,
) -> (Vec<Element>, Element) {
    let review = &draft.review;
    let workouts = review.preview.workouts.len();
    let mut summary = ui::Card::new()
        .width(Size::fill())
        .spacing(ui::Space::SM)
        .child(
            ui::Text::new(t!("import-from", source = source_name(review.source)).to_uppercase())
                .role(ui::TextRole::Tag)
                .tone(ui::Tone::Accent),
        )
        .child(
            ui::Text::new(t!(
                "import-summary",
                workouts = workouts as i64,
                sets = i64::from(review.sets)
            ))
            .role(ui::TextRole::Title2),
        );
    if let Some((first, last)) = review.days {
        summary = summary.child(
            ui::Text::new(t!(
                "import-days",
                first = crate::format::day_month(first),
                last = crate::format::day_month(last),
                year = last.year().to_string()
            ))
            .role(ui::TextRole::Body)
            .tone(ui::Tone::Muted),
        );
    }
    let mut out = vec![summary.into_element()];
    if !review.preview.skipped.is_empty() {
        let lines = review
            .preview
            .skipped
            .iter()
            .take(LINES_SHOWN)
            .map(|(line, why)| {
                t!(
                    "import-skip-line",
                    line = *line as i64,
                    why = common::t(problem_id(*why))
                )
            });
        let more = review.preview.skipped.len().saturating_sub(LINES_SHOWN);
        out.push(
            ui::Card::new()
                .width(Size::fill())
                .spacing(ui::Space::XS)
                .child(
                    ui::Text::new(t!(
                        "import-skipped",
                        count = review.preview.skipped.len() as i64
                    ))
                    .role(ui::TextRole::BodyStrong),
                )
                .children(lines.map(|line| {
                    ui::Text::new(line)
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted)
                        .into_element()
                }))
                .maybe_child((more > 0).then(|| {
                    ui::Text::new(t!("import-skipped-more", count = more as i64))
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted)
                }))
                .into_element(),
        );
    }
    let matched = draft.matches.len();
    out.push(
        ui::SectionHeader::new(
            t!(
                "import-exercises",
                matched = matched as i64,
                total = review.names.len() as i64
            )
            .to_uppercase(),
        )
        .into_element(),
    );
    let mut list = ui::ListGroup::new();
    for name in &review.names {
        let choice = draft.matches.get(&name.name);
        let subtitle = choice.map_or_else(
            || common::t("import-unmatched"),
            |choice| {
                t!(
                    "import-matched",
                    exercise = choice
                        .name
                        .clone()
                        .unwrap_or_else(|| common::t("exercise-unnamed"))
                )
            },
        );
        let key = name.name.clone();
        list = list.row(
            ui::ListRow::new(name.name.clone())
                .subtitle(subtitle)
                .value(t!("import-sets", count = i64::from(name.sets)))
                .trailing(ui::Trailing::Chevron)
                .on_press(move || nav.write().open(Sheet::ImportMatch(key.clone()))),
        );
    }
    // Keyed by file: a list read from another file gets its own handlers.
    out.push(
        rect()
            .width(Size::fill())
            .key(review.file.id())
            .child(list)
            .into_element(),
    );
    if let Some(banner) = problem.read().as_ref().and_then(problem_banner) {
        out.push(banner);
    }
    let importable = draft.importable_workouts();
    let commit = shell.clone();
    let confirm = ui::Button::primary(if importable == 0 {
        common::t("import-nothing")
    } else {
        t!("import-confirm", count = importable as i64)
    })
    .size(ui::ButtonSize::Large)
    .icon(IconName::Check)
    .expanded()
    .enabled(importable > 0)
    .on_press(move || {
        // Read when pressed: the handler outlives the render.
        let Some(draft) = nav.peek().import().cloned() else {
            return;
        };
        match commit
            .core()
            .imports()
            .commit(&draft.review, &draft.chosen())
        {
            Ok(report) => {
                commit.haptic(Haptic::Success);
                problem.set(None);
                if let Some(draft) = nav.write().import_mut() {
                    draft.report = Some(report);
                }
            }
            Err(error) => {
                commit.haptic(Haptic::Warning);
                problem.set(Some(Problem::App(error.user_error())));
            }
        }
    })
    .into_element();
    out.push(
        ui::Text::new(common::t("import-duplicates-note"))
            .role(ui::TextRole::Detail)
            .tone(ui::Tone::Muted)
            .into_element(),
    );
    (out, confirm)
}

/// What the import wrote, and undoing it.
fn done(
    shell: &Shell,
    mut nav: State<Nav>,
    draft: &ImportDraft,
    report: &myos_store::ImportReport,
    mut confirm_undo: State<bool>,
) -> Vec<Element> {
    let mut card = ui::Card::new()
        .width(Size::fill())
        .spacing(ui::Space::SM)
        .child(
            ui::Text::new(common::t("import-done").to_uppercase())
                .role(ui::TextRole::Tag)
                .tone(ui::Tone::Accent),
        )
        .child(
            ui::Text::new(t!(
                "import-done-summary",
                sessions = i64::from(report.sessions),
                sets = i64::from(report.sets)
            ))
            .role(ui::TextRole::Title2),
        );
    let mut facts = Vec::new();
    if report.duplicates > 0 {
        facts.push(t!(
            "import-done-duplicates",
            count = i64::from(report.duplicates)
        ));
    }
    if report.unmatched_sets > 0 {
        facts.push(t!(
            "import-done-unmatched",
            count = i64::from(report.unmatched_sets)
        ));
    }
    if !report.invalid_lines.is_empty() {
        facts.push(t!(
            "import-done-invalid",
            count = report.invalid_lines.len() as i64
        ));
    }
    if !draft.review.preview.skipped.is_empty() {
        facts.push(t!(
            "import-skipped",
            count = draft.review.preview.skipped.len() as i64
        ));
    }
    for fact in facts {
        card = card.child(
            ui::Text::new(fact)
                .role(ui::TextRole::Body)
                .tone(ui::Tone::Muted),
        );
    }
    let batch = report.batch;
    let undo = shell.clone();
    let mut out = vec![
        card.into_element(),
        ui::Button::primary(common::t("import-see-history"))
            .size(ui::ButtonSize::Large)
            .expanded()
            .on_press(move || {
                let mut nav = nav.write();
                nav.close_import();
                nav.select(Tab::Progress);
                nav.push(Route::History);
            })
            .into_element(),
        ui::Button::plain(common::t("import-undo"))
            .size(ui::ButtonSize::Medium)
            .on_press(move || confirm_undo.set(true))
            .into_element(),
    ];
    if confirm_undo() {
        out.push(
            ui::Dialog::new(
                common::t("import-undo-title"),
                t!("import-undo-body", count = i64::from(report.sessions)),
                common::t("import-undo"),
            )
            .kind(ui::DialogKind::Destructive)
            .icon(IconName::Trash)
            .on_confirm(move || {
                confirm_undo.set(false);
                match undo.core().imports().revert(batch) {
                    Ok(_) => {
                        undo.haptic(Haptic::Success);
                        common::done(common::t("import-undone"));
                        nav.write().close_import();
                    }
                    Err(error) => {
                        log::warn!("the import was not undone: {error}");
                        common::toast(error_text(&error.user_error()));
                    }
                }
            })
            .cancel(common::t("action-cancel"), move || confirm_undo.set(false))
            .into_element(),
        );
    }
    out
}

/// The name the open match sheet is about, read when a button is pressed:
/// the kit keeps a button's first handler, so a sheet opened for another
/// name must not act on the one it was first drawn for.
fn sheet_name(nav: State<Nav>) -> Option<String> {
    match nav.peek().sheet() {
        Some(Sheet::ImportMatch(name)) => Some(name.clone()),
        _ => None,
    }
}

/// What one name of the file is: its candidates, the library, or left out.
#[derive(Clone, PartialEq)]
pub struct ImportMatchSheet(pub String);

impl Component for ImportMatchSheet {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let name = self.0.clone();
        let draft = nav.read().import().cloned();
        let Some(found) = draft
            .as_ref()
            .and_then(|draft| draft.review.names.iter().find(|item| item.name == name))
            .cloned()
        else {
            return ui::Sheet::new()
                .title(common::t("import-title"))
                .on_dismiss(move || nav.write().close())
                .into_element();
        };
        let current = draft
            .as_ref()
            .and_then(|draft| draft.matches.get(&name))
            .map(|choice| choice.id);
        let mut rows: Vec<Element> = found
            .candidates
            .iter()
            .map(|candidate| {
                let choice = NamedChoice {
                    id: candidate.id,
                    name: candidate.name.clone(),
                };
                rect()
                    .width(Size::fill())
                    .key(candidate.id.uuid().to_string())
                    .child(
                        ui::ListRow::new(
                            candidate
                                .name
                                .clone()
                                .unwrap_or_else(|| common::t("exercise-unnamed")),
                        )
                        .trailing(ui::Trailing::Check(current == Some(candidate.id)))
                        .on_press(move || {
                            let current = sheet_name(nav);
                            let mut nav = nav.write();
                            if let (Some(draft), Some(key)) = (nav.import_mut(), current) {
                                draft.matches.insert(key, choice.clone());
                            }
                            nav.close();
                        }),
                    )
                    .into_element()
            })
            .collect();
        if rows.is_empty() {
            rows.push(
                ui::Text::new(common::t("import-no-candidates"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted)
                    .into_element(),
            );
        }
        ui::Sheet::new()
            .title(name)
            .subtitle(t!("import-sets", count = i64::from(found.sets)))
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::MD)
                    .child(ui::SectionHeader::new(
                        common::t("import-candidates").to_uppercase(),
                    ))
                    .child(ui::Card::new().width(Size::fill()).children(rows))
                    .child(
                        ui::Button::secondary(common::t("import-search-library"))
                            .size(ui::ButtonSize::Medium)
                            .icon(IconName::Search)
                            .expanded()
                            .on_press(move || {
                                let current = sheet_name(nav);
                                let mut nav = nav.write();
                                if let Some(draft) = nav.import_mut() {
                                    draft.picking = current;
                                }
                                nav.push(Route::Library(LibraryPurpose::MatchImport));
                            }),
                    )
                    .child(
                        ui::Button::plain(common::t("import-leave-out"))
                            .size(ui::ButtonSize::Small)
                            .on_press(move || {
                                let current = sheet_name(nav);
                                let mut nav = nav.write();
                                if let (Some(draft), Some(key)) = (nav.import_mut(), current) {
                                    draft.matches.remove(&key);
                                }
                                nav.close();
                            }),
                    ),
            )
            .into_element()
    }
}
