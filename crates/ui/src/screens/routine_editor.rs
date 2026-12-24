//! Editor de rutina (R2) and the desktop routines view (DB2).
//!
//! Days,
//! exercises from the library with their targets, supersets, reordering
//! (drag on the handle, move up / down in the exercise's sheet), renaming
//! and removing days, problems shown in place, saving as the routine's next
//! version, and asking before unsaved changes are lost.

use std::collections::HashMap;
use std::time::Duration;

use freya::engine::prelude::{Paint, PaintStyle, PathEffect, RRect, Rect as SkRect};
use freya::prelude::*;
use istmo_i18n::t;
use myos_app::training::{ExerciseHead, LibraryFilter};
use myos_core::exercise::{Exercise, ExerciseId};
use myos_core::muscle::MuscleRole;
use myos_core::routine::{
    BlockKind, EffortTarget, Move, Progression, RoutineDay, RoutineDayId, RoutineId, RoutineItemId,
    RoutineProblem,
};
use myos_core::session::{Rir, Rpe};
use myos_core::units::Mass;
use myos_uikit::{self as ui, IconName};

use super::common::{self, nav_bar};
use super::routines::{
    RoutineList, day_chip, day_letter, day_title, draft_for, new_item, targets, thumbnail,
};
use super::technique;
use crate::context::{Shell, use_data, use_nav, use_revision, use_shell};
use crate::nav::{EditorDraft, LibraryPurpose, Nav, Route, Sheet};
use crate::platform::Haptic;

/// Height of one exercise row with its gap, for dragging.
const ROW_STEP: f64 = 76.;
/// Most sets an item can have.
const MAX_SETS: u16 = 20;
/// Most reps of a target.
const MAX_REPS: u16 = 100;
/// Rest step of the stepper.
const REST_STEP: u64 = 15;
/// Longest rest target.
const MAX_REST: u64 = 600;
/// Load step a load progression starts with.
const DEFAULT_STEP_KG: f64 = 2.5;

/// Show `routine` in the editor beside the list (DB2), asking first when
/// the one shown has unsaved changes.
pub fn select(shell: &Shell, mut nav: State<Nav>, routine: Option<RoutineId>) {
    let current = nav.peek().editor().cloned();
    if current
        .as_ref()
        .is_some_and(|draft| draft.dirty() && (draft.routine != routine || routine.is_none()))
    {
        nav.write().ask_switch(routine);
        return;
    }
    if let Some(draft) = draft_for(shell, routine) {
        nav.write().adopt(draft);
    }
}

/// The width of the pane the editor is drawn in (DB2's middle pane, DP2's
/// page): its targets read as a table where it has the room for one.
#[derive(Clone, Copy)]
struct EditorPane(State<f32>);

/// Narrowest editor pane the targets read as a table in: the exercise's
/// name keeps about 160 px beside the four target columns.
const TABLE_PANE: f32 = 520.;

/// Where the routines view sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeskMode {
    /// DB2: the user's own routines with the exercises to add beside.
    Personal,
    /// DP2: the professional's library; the side pane assigns the routine
    /// to clients (or shows the exercises to add, on request). `assign_to`
    /// is a client picked beforehand (D3's "Asignar rutina").
    Panel {
        /// The client to assign to, preselected.
        assign_to: Option<uuid::Uuid>,
    },
}

/// DB2: the list, the editor of the chosen routine and, on desktop, the
/// exercises to add to it; DP2 in the panel (the same editor, with the
/// assignment beside it).
#[derive(Clone, PartialEq)]
pub struct RoutinesDesk(pub DeskMode);

impl Component for RoutinesDesk {
    fn render(&self) -> impl IntoElement {
        let mode = self.0;
        let palette = ui::use_theme().palette;
        let nav = use_nav();
        let has_draft = nav.read().editor().is_some();
        // Panes are cards on the ground (DB2, DP2): what sits in them takes
        // the ground color.
        let panel = |child: Element| {
            rect()
                .expanded()
                .corner_radius(24.)
                .background(palette.surface)
                .child(ui::OnSurface::new().expanded().child(child))
                .into_element()
        };
        let detail = if has_draft {
            EditorBody { embedded: true }.into_element()
        } else {
            ui::PageFrame::new()
                .in_pane(ui::Space::LG)
                .child(
                    ui::EmptyState::new(
                        common::t("routines-pick-title"),
                        common::t("routines-pick-body"),
                    )
                    .art(ui::EmptyArt::Icon(IconName::Dumbbell)),
                )
                .into_element()
        };
        let aside = || {
            panel(match mode {
                DeskMode::Personal => ExerciseAside { tabs: None }.into_element(),
                DeskMode::Panel { assign_to } => {
                    super::pro::routines::DeskAside { assign_to }.into_element()
                }
            })
        };
        // DP2: a routine open takes the page (the header goes back to the
        // library), with the assignment beside it where it fits.
        let whole_page = matches!(mode, DeskMode::Panel { .. }) && has_draft;
        let mut pane = use_provide_context(|| EditorPane(State::create(0.))).0;
        let detail = rect()
            .width(Size::fill())
            .height(Size::fill())
            .on_sized(move |e: Event<SizedEventData>| pane.set_if_modified(e.area.width()))
            .child(panel(detail))
            .into_element();
        if whole_page {
            let wide = ui::use_width_class() == ui::WidthClass::Expanded;
            return rect()
                .expanded()
                .padding(ui::Space::LG)
                .child(
                    rect()
                        .expanded()
                        .horizontal()
                        .content(Content::flex())
                        .spacing(ui::Space::LG)
                        .child(
                            rect()
                                .width(Size::flex(1.))
                                .height(Size::fill())
                                .child(detail),
                        )
                        .maybe_child(wide.then(|| {
                            rect()
                                .width(Size::px(328.))
                                .height(Size::fill())
                                .child(aside())
                        })),
                )
                .into_element();
        }
        rect()
            .expanded()
            .padding(ui::Space::LG)
            .child(
                ui::SafeArea::new(ui::Edges::TOP).child(
                    ui::SplitView::new(panel(RoutineList { wide: true }.into_element()), detail)
                        .list_width(280.)
                        .focus(if has_draft {
                            ui::PaneFocus::Detail
                        } else {
                            ui::PaneFocus::List
                        })
                        .aside(aside())
                        .aside_width(328.),
                ),
            )
            .into_element()
    }
}

/// R2 as its own screen (phones, and a saved navigation).
#[derive(Clone, PartialEq)]
pub struct RoutineEditor(pub Option<RoutineId>);

impl Component for RoutineEditor {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let routine = self.0;
        let missing = nav
            .read()
            .editor()
            .is_none_or(|draft| draft.routine != routine && routine.is_some());
        if missing {
            // Opened from a saved navigation: start from what is saved.
            match draft_for(&shell, routine) {
                Some(draft) => nav.write().adopt(draft),
                None => {
                    return common::page_with(
                        common::PAGE_WIDTH,
                        vec![nav_bar(common::t("routine-edit-title")).into_element()],
                        vec![common::failed(
                            &myos_app::UserError {
                                id: myos_app::ErrorId::NotFound,
                                params: Vec::new(),
                            },
                            None,
                        )],
                    )
                    .into_element();
                }
            }
        }
        EditorBody { embedded: false }.into_element()
    }
}

/// Names and definitions of the draft's exercises.
fn use_heads() -> Memo<HashMap<ExerciseId, ExerciseHead>> {
    let shell = use_shell();
    let nav = use_nav();
    let revision = use_revision();
    use_memo(move || {
        let _seen = *revision.read();
        let ids: Vec<ExerciseId> = nav
            .read()
            .editor()
            .map(|draft| draft.content.items().map(|item| item.exercise).collect())
            .unwrap_or_default();
        shell
            .core()
            .training()
            .exercise_heads(&ids)
            .unwrap_or_default()
    })
}

/// The exercise's name, or "Ejercicio" when this device does not know it.
fn head_name(heads: &HashMap<ExerciseId, ExerciseHead>, exercise: ExerciseId) -> String {
    heads
        .get(&exercise)
        .and_then(|head| head.name.clone())
        .unwrap_or_else(|| common::t("exercise-unnamed"))
}

fn primary(
    heads: &HashMap<ExerciseId, ExerciseHead>,
    exercise: ExerciseId,
) -> Vec<myos_core::muscle::Muscle> {
    heads
        .get(&exercise)
        .and_then(|head| head.definition.as_ref())
        .map(|definition| {
            definition
                .targets
                .iter()
                .filter(|target| target.role == MuscleRole::Primary)
                .map(|target| target.muscle)
                .collect()
        })
        .unwrap_or_default()
}

/// Save the draft: problems are shown in place; saved, a new routine gets
/// its id and the phone editor goes back to the list.
fn save(shell: &Shell, mut nav: State<Nav>, embedded: bool) {
    let Some(draft) = nav.peek().editor().cloned() else {
        return;
    };
    if !draft.content.problems(&draft.name).is_empty() {
        if let Some(draft) = nav.write().editor_mut() {
            draft.show_problems = true;
        }
        shell.haptic(Haptic::Warning);
        return;
    }
    match shell
        .core()
        .training()
        .save_routine_edit(draft.routine, &draft.name, &draft.content)
    {
        Ok(id) => {
            shell.haptic(Haptic::Success);
            common::done(common::t("routine-saved"));
            let mut nav = nav.write();
            if let Some(draft) = nav.editor_mut() {
                draft.saved(id);
            }
            if !embedded {
                nav.back();
            }
        }
        Err(err) => {
            log::warn!("cannot save the routine: {err}");
            shell.haptic(Haptic::Warning);
            common::toast(crate::messages::error_text(&err.user_error()));
        }
    }
}

/// The editor itself, on its screen or beside the list.
#[derive(Clone, PartialEq)]
struct EditorBody {
    embedded: bool,
}

impl Component for EditorBody {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let embedded = self.embedded;
        let Some(draft) = nav.read().editor().cloned() else {
            return rect().into_element();
        };
        let key = draft
            .routine
            .map_or_else(|| "new".to_owned(), |id| id.uuid().to_string());
        rect()
            .expanded()
            .key(key)
            .child(EditorContent {
                embedded,
                shell: shell.clone(),
            })
            .maybe_child(nav.read().confirm_discard().then(|| {
                let switch_shell = shell.clone();
                ui::Dialog::new(
                    common::t("routine-discard-title"),
                    common::t("routine-discard-body"),
                    common::t("routine-discard"),
                )
                .kind(ui::DialogKind::Destructive)
                .icon(IconName::Alert)
                .on_confirm(move || {
                    let next = {
                        let mut nav = nav.write();
                        let next = nav.take_switch();
                        nav.discard_editor();
                        next
                    };
                    if let Some(crate::nav::SwitchTo(routine)) = next
                        && let Some(draft) = draft_for(&switch_shell, routine)
                    {
                        nav.write().adopt(draft);
                    }
                })
                .cancel(common::t("routine-keep-editing"), move || {
                    nav.write().keep_editing();
                })
            }))
            .into_element()
    }
}

#[derive(Clone, PartialEq)]
struct EditorContent {
    embedded: bool,
    shell: Shell,
}

impl Component for EditorContent {
    fn render(&self) -> impl IntoElement {
        let shell = self.shell.clone();
        let mut nav = use_nav();
        let embedded = self.embedded;
        let heads = use_heads();
        let units = use_data(|core| core.settings().units().unwrap_or_default());
        let initial = nav
            .peek()
            .editor()
            .map(|draft| draft.name.clone())
            .unwrap_or_default();
        let name = use_state(move || initial);
        use_side_effect(move || {
            let typed = name.read().clone();
            let differs = nav.peek().editor().is_some_and(|draft| draft.name != typed);
            if differs && let Some(draft) = nav.write().editor_mut() {
                draft.name = typed;
            }
        });
        let mut drag = use_state(|| None::<(usize, f64, f64)>);
        let Some(draft) = nav.read().editor().cloned() else {
            return rect().into_element();
        };
        let heads = heads.read().clone();
        let problems = if draft.show_problems {
            draft.content.problems(&draft.name)
        } else {
            Vec::new()
        };
        let day_index = draft.day_index();
        let day = draft.content.days.get(day_index).cloned();
        let save_shell = shell;
        let save_button = ui::Button::primary(common::t("action-save"))
            .size(ui::ButtonSize::Medium)
            .on_press(move || save(&save_shell, nav, embedded));
        let name_problem = problems.iter().find_map(|problem| match problem {
            RoutineProblem::NameEmpty => Some(common::t("routine-name-error")),
            RoutineProblem::NameTooLong => Some(common::t("routine-name-long")),
            _ => None,
        });
        let mut top: Vec<Element> = Vec::new();
        let mut children: Vec<Element> = Vec::new();
        if embedded {
            // DB2: the name is the title, renamed in place; "Compartir"
            // and saving beside it.
            let share = draft.routine.map(|id| {
                ui::Button::secondary(common::t("routine-action-share"))
                    .icon(IconName::Share)
                    .size(ui::ButtonSize::Medium)
                    .on_press(move || nav.write().push(Route::RoutineShare(id)))
            });
            top.push(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::Start)
                    .spacing(ui::Space::SM)
                    .child(
                        rect().width(Size::flex(1.)).child(
                            ui::TitleField::new(name)
                                .placeholder(common::t("routine-new-title"))
                                .error(name_problem),
                        ),
                    )
                    .maybe_child(share)
                    .child(save_button)
                    .into_element(),
            );
        } else {
            let share = draft.routine.map(|id| {
                ui::IconButton::new(IconName::Share, common::t("routine-action-share"))
                    .on_press(move || nav.write().push(Route::RoutineShare(id)))
            });
            top.push(
                nav_bar(common::t(if draft.routine.is_some() {
                    "routine-edit-title"
                } else {
                    "routine-new-title"
                }))
                .trailing(save_button)
                .into_element(),
            );
            children.push(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .cross_align(Alignment::End)
                    .spacing(ui::Space::SM)
                    .child(
                        rect().width(Size::flex(1.)).child(
                            ui::TextField::new(name)
                                .label(common::t("routine-name"))
                                .placeholder(common::t("routine-name-hint"))
                                .error(name_problem),
                        ),
                    )
                    .maybe_child(share)
                    .into_element(),
            );
        }
        if problems.contains(&RoutineProblem::NoDays) {
            children.push(problem_banner(common::t("routine-no-days")));
        }
        // Days: one chip each, then a new day.
        let mut chips: Vec<Element> = draft
            .content
            .days
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let flagged = problems.iter().any(|problem| {
                    matches!(problem, RoutineProblem::EmptyDay(id) | RoutineProblem::DayNameTooLong(id) if *id == item.id)
                });
                ui::Chip::new(day_chip(index, &item.name))
                    .kind(if index == day_index {
                        ui::ChipKind::Selected
                    } else if flagged {
                        ui::ChipKind::Status(ui::Status::Excess)
                    } else {
                        ui::ChipKind::Neutral
                    })
                    .on_press(move || {
                        if let Some(draft) = nav.write().editor_mut() {
                            draft.day = index;
                        }
                    })
                    .into_element()
            })
            .collect();
        chips.push(
            ui::Chip::new(common::t("routine-add-day"))
                .icon(IconName::Plus)
                .kind(ui::ChipKind::Neutral)
                .on_press(move || {
                    if let Some(draft) = nav.write().editor_mut() {
                        draft.content.days.push(RoutineDay::new(""));
                        draft.day = draft.content.days.len() - 1;
                    }
                })
                .into_element(),
        );
        top.push(
            ScrollView::new()
                .direction(Direction::Horizontal)
                .width(Size::fill())
                .height(Size::auto())
                .child(rect().horizontal().spacing(ui::Space::SM).children(chips))
                .into_element(),
        );
        if let Some(day) = day {
            children.extend(day_section(
                &day, day_index, &heads, &problems, drag, nav, embedded,
            ));
            children.push(progression_card(&day, units()));
            children.push(impact_card(&day, day_index, &heads));
        }
        let frame = common::page_with(common::PAGE_WIDTH, top, children).showing(day_index);
        let frame = if embedded {
            frame.in_pane(ui::Space::LG)
        } else {
            frame
        };
        rect()
            .expanded()
            .on_capture_global_pointer_move(move |e: Event<PointerEventData>| {
                let current = *drag.peek();
                if let Some((block, start, _)) = current {
                    drag.set(Some((block, start, e.global_location().y - start)));
                }
            })
            .on_capture_global_pointer_up(move |_: Event<PointerEventData>| {
                let Some((block, _, delta)) = *drag.peek() else {
                    return;
                };
                drag.set(None);
                let mut nav = nav.write();
                if let Some(day) = nav.editor_mut().and_then(EditorDraft::day_mut) {
                    let to = drop_index(day, block, delta);
                    day.move_block(block, to);
                }
            })
            .child(frame)
            .into_element()
    }
}

/// The weekdays the shown day is planned for: a chip each, in the order the
/// user's week runs (`start` first). Pressing one toggles it on the day
/// shown when pressed.
fn weekday_picker(day: &RoutineDay, mut nav: State<Nav>, start: jiff::civil::Weekday) -> Element {
    let chips: Vec<Element> = crate::format::week_days(start)
        .into_iter()
        .map(|weekday| {
            let on = day.weekdays.contains(weekday);
            ui::Chip::new(crate::format::short_weekday(weekday))
                .kind(if on {
                    ui::ChipKind::Selected
                } else {
                    ui::ChipKind::Neutral
                })
                .on_press(move || {
                    if let Some(day) = nav.write().editor_mut().and_then(EditorDraft::day_mut) {
                        day.weekdays = day.weekdays.toggled(weekday);
                    }
                })
                .into_element()
        })
        .collect();
    rect()
        .width(Size::fill())
        .spacing(ui::Space::SM)
        // Wraps instead of scrolling sideways: every day stays in sight.
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::wrap_spacing(ui::Space::XS))
                .spacing(ui::Space::XS)
                .children(chips),
        )
        .child(
            ui::Text::new(common::t(if day.weekdays.is_empty() {
                "routine-weekdays-none"
            } else {
                "routine-weekdays-some"
            }))
            .role(ui::TextRole::Caption)
            .tone(ui::Tone::Muted),
        )
        .into_element()
}

/// Where block `from` lands after a drag of `delta` px.
fn drop_index(day: &RoutineDay, from: usize, delta: f64) -> usize {
    let heights: Vec<f64> = day
        .blocks
        .iter()
        .map(|block| ROW_STEP * block.items.len() as f64)
        .collect();
    let mut at = from;
    let mut left = delta;
    if left > 0. {
        while let Some(next) = heights.get(at + 1)
            && left > next / 2.
        {
            left -= next;
            at += 1;
        }
    } else {
        while at > 0
            && let Some(previous) = heights.get(at - 1)
            && -left > previous / 2.
        {
            left += previous;
            at -= 1;
        }
    }
    at
}

fn problem_banner(text: String) -> Element {
    ui::Banner::new(ui::Signal::Excess, IconName::Alert, text).into_element()
}

/// The day shown: its name and actions, its exercises and supersets, and
/// adding exercises.
fn day_section(
    day: &RoutineDay,
    index: usize,
    heads: &HashMap<ExerciseId, ExerciseHead>,
    problems: &[RoutineProblem],
    drag: State<Option<(usize, f64, f64)>>,
    mut nav: State<Nav>,
    embedded: bool,
) -> Vec<Element> {
    let id = day.id;
    let mut out =
        vec![
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .child(rect().width(Size::flex(1.)).child(
                    ui::Text::new(day_title(index, &day.name)).role(ui::TextRole::BodyStrong),
                ))
                .child(
                    ui::IconButton::new(IconName::Edit, common::t("routine-day-edit"))
                        .on_press(move || nav.write().open(Sheet::RoutineDay(id))),
                )
                .into_element(),
        ];
    out.push(weekday_picker(
        day,
        nav,
        crate::context::use_shell()
            .core()
            .week_start()
            .unwrap_or(jiff::civil::Weekday::Monday),
    ));
    if problems.contains(&RoutineProblem::EmptyDay(id)) {
        out.push(problem_banner(common::t("routine-day-empty")));
    }
    if problems.contains(&RoutineProblem::DayNameTooLong(id)) {
        out.push(problem_banner(common::t("routine-day-name-long")));
    }
    let palette = ui::use_theme().palette;
    let dragging = *drag.read();
    // In a desktop pane wide enough (DB2 on a wide window, DP2's editor
    // taking the page) the targets read as a table, one column each;
    // narrower, one line under each name.
    let table = embedded
        && try_consume_context::<EditorPane>().is_some_and(|pane| *pane.0.read() >= TABLE_PANE);
    if table && !day.blocks.is_empty() {
        out.push(table_header());
    }
    for (block_index, block) in day.blocks.iter().enumerate() {
        let joined = block.items.len() > 1 || block.kind != BlockKind::Single;
        let rows: Vec<Element> = block
            .items
            .iter()
            .enumerate()
            .flat_map(|(position, item)| {
                let mut rows = Vec::new();
                if joined && position > 0 {
                    rows.push(
                        rect()
                            .width(Size::fill())
                            .center()
                            .child(ui::Tag::new(ui::Signal::Positive, common::t("routine-superset")))
                            .into_element(),
                    );
                }
                let flagged = problems.iter().any(|problem| {
                    matches!(problem, RoutineProblem::NoteTooLong(id) | RoutineProblem::NoSets(id) | RoutineProblem::RepsReversed(id) if *id == item.id)
                });
                rows.push(item_row(
                    item.id,
                    &head_name(heads, item.exercise),
                    &if table {
                        Targets::Cells(cells(item, block.rest))
                    } else {
                        Targets::Text(targets(item, block.rest))
                    },
                    &primary(heads, item.exercise),
                    block_index,
                    flagged,
                    drag,
                    nav,
                    embedded,
                ));
                rows
            })
            .collect();
        let offset = match dragging {
            Some((dragged, _, delta)) if dragged == block_index => delta,
            _ => 0.,
        };
        #[expect(clippy::cast_possible_truncation, reason = "logical px fit in f32")]
        let offset = offset as f32;
        let column = rect()
            .width(Size::fill())
            .spacing(ui::Space::SM)
            .children(rows);
        let block_element = if joined {
            SupersetBlock(column.into_element()).into_element()
        } else {
            rect().width(Size::fill()).child(column).into_element()
        };
        out.push(
            rect()
                .width(Size::fill())
                .offset_y(offset)
                .layer(if offset == 0. { 0 } else { 10 })
                .child(block_element)
                .into_element(),
        );
    }
    // Beside the exercises pane, they are added from there.
    if embedded && ui::use_width_class() == ui::WidthClass::Expanded {
        // DB2's drop zone: a dashed accent outline.
        let accent = palette.accent;
        let dashed = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            if let RenderTarget::Background { canvas, .. } = &ctx.target {
                let mut paint = Paint::default();
                paint.set_anti_alias(true);
                paint.set_style(PaintStyle::Stroke);
                paint.set_stroke_width(1.5);
                paint.set_color(accent);
                paint.set_path_effect(PathEffect::dash(&[10., 8.], 0.));
                let bounds = SkRect::new(0.75, 0.75, ctx.size.width - 0.75, ctx.size.height - 0.75);
                canvas.draw_rrect(RRect::new_rect_xy(bounds, 14., 14.), &paint);
            }
        });
        out.push(
            rect()
                .width(Size::fill())
                .padding(ui::Space::LG)
                .background(dashed)
                .center()
                .child(
                    ui::Text::new(common::t("routine-add-from-pane"))
                        .role(ui::TextRole::BodyStrong)
                        .tone(ui::Tone::Accent),
                )
                .into_element(),
        );
    } else {
        out.push(
            ui::Button::ghost(common::t("routine-add-exercise"))
                .icon(IconName::Plus)
                .expanded()
                .on_press(move || {
                    nav.write()
                        .push(Route::Library(LibraryPurpose::PickForRoutine));
                })
                .into_element(),
        );
    }
    out
}

/// Exercises joined into a superset: an accent bar along their left edge.
#[derive(Clone, PartialEq)]
struct SupersetBlock(Element);

impl Component for SupersetBlock {
    fn render(&self) -> impl IntoElement {
        let palette = ui::use_theme().palette;
        rect()
            .width(Size::fill())
            .padding((0., 0., 0., ui::Space::SM + 3.))
            .border(
                Border::new()
                    .width((0., 0., 0., 3.))
                    .fill(palette.accent)
                    .alignment(BorderAlignment::Inner),
            )
            .child(self.0.clone())
    }
}

/// An item's targets: one line (phones, tablets), or the cells of DB2's
/// table (sets, reps, effort, rest).
enum Targets {
    Text(String),
    Cells([String; 4]),
}

/// Widths of DB2's target columns: sets, reps, effort, rest.
const CELL_WIDTHS: [f32; 4] = [40., 56., 52., 52.];

/// The cells of `item` for DB2's table (a dash for a target not set).
fn cells(item: &myos_core::routine::RoutineItem, rest: Option<std::time::Duration>) -> [String; 4] {
    use myos_core::routine::EffortTarget;
    let none = || "\u{2014}".to_owned();
    [
        item.sets.to_string(),
        match item.reps {
            Some((min, max)) if min == max => min.to_string(),
            Some((min, max)) => format!("{min}\u{2013}{max}"),
            None => none(),
        },
        match item.effort {
            Some(EffortTarget::Rpe(rpe)) => {
                crate::format::formatter().number(rpe.get(), istmo_i18n::Fraction::up_to(1))
            }
            Some(EffortTarget::Rir(rir)) => t!("routine-rir", value = i64::from(rir.get())),
            None => none(),
        },
        item.rest
            .or(rest)
            .map_or_else(none, |rest| crate::format::clock(rest.as_secs())),
    ]
}

/// DB2's column titles over the table.
fn table_header() -> Element {
    let titles = [
        "routine-col-sets",
        "routine-col-reps",
        "routine-col-effort",
        "routine-col-rest",
    ];
    rect()
        .width(Size::fill())
        .horizontal()
        .content(Content::flex())
        .cross_align(Alignment::Center)
        .padding((0., 16., 0., 68.))
        .spacing(ui::Space::SM)
        .child(
            rect().width(Size::flex(1.)).child(
                ui::Text::new(common::t("routine-col-exercise").to_uppercase())
                    .role(ui::TextRole::Tag)
                    .tone(ui::Tone::Muted),
            ),
        )
        .children(titles.iter().zip(CELL_WIDTHS).map(|(id, width)| {
            rect()
                .width(Size::px(width))
                .center()
                .child(
                    ui::Text::new(common::t(id).to_uppercase())
                        .role(ui::TextRole::Tag)
                        .tone(ui::Tone::Muted)
                        .max_lines(1),
                )
                .into_element()
        }))
        .into_element()
}

/// One exercise: drag handle, body map, name, targets; opens its sheet.
#[expect(clippy::too_many_arguments, reason = "one row's pieces")]
fn item_row(
    item: RoutineItemId,
    name: &str,
    targets: &Targets,
    muscles: &[myos_core::muscle::Muscle],
    block: usize,
    flagged: bool,
    mut drag: State<Option<(usize, f64, f64)>>,
    mut nav: State<Nav>,
    embedded: bool,
) -> Element {
    let palette = ui::use_theme().palette;
    // In a desktop pane (a card) rows are wells of the ground with the
    // values on the surface; on a phone page, the other way round.
    let (row_fill, cell_fill) = if embedded {
        (palette.ground, palette.surface)
    } else {
        (palette.surface_raised, palette.ground)
    };
    let density = ui::use_row_density();
    let handle = rect()
        .width(Size::px(28.))
        .height(Size::px(density.pick(56., 44.)))
        .center()
        .a11y_role(AccessibilityRole::Button)
        .a11y_builder({
            let label = common::t("routine-drag");
            move |node| node.set_label(label)
        })
        .on_pointer_down(move |e: Event<PointerEventData>| {
            e.stop_propagation();
            drag.set(Some((block, e.global_location().y, 0.)));
        })
        .child(
            ui::Icon::new(IconName::Drag)
                .size(18.)
                .color(palette.ink_muted),
        );
    let row = ui::ListRow::new(name.to_owned());
    let row = match targets {
        Targets::Text(text) => row.subtitle(text.clone()).trailing(ui::Trailing::Chevron),
        Targets::Cells(values) => row.trailing(ui::Trailing::Element(
            rect()
                .horizontal()
                .spacing(ui::Space::SM)
                .children(values.iter().zip(CELL_WIDTHS).map(|(value, width)| {
                    rect()
                        .width(Size::px(width))
                        .height(Size::px(density.pick(34., 28.)))
                        .center()
                        .corner_radius(10.)
                        .background(cell_fill)
                        .child(
                            ui::Text::new(value.clone())
                                .role(ui::TextRole::BodyStrong)
                                .max_lines(1),
                        )
                        .into_element()
                }))
                .into_element(),
        )),
    };
    let row = row
        .leading(ui::Leading::Element(
            rect()
                .horizontal()
                .cross_align(Alignment::Center)
                .spacing(ui::Space::XS)
                .child(handle)
                .child(thumbnail(muscles))
                .into_element(),
        ))
        .selected(flagged)
        .on_press(move || nav.write().open(Sheet::RoutineItem(item)));
    rect()
        .width(Size::fill())
        .corner_radius(20.)
        .background(row_fill)
        .maybe(flagged, |row| {
            row.border(Border::new().width(1.5).fill(palette.excess))
        })
        .child(row)
        .into_element()
}

/// The day's progression, in words.
fn progression_card(day: &RoutineDay, units: myos_app::quantity::Units) -> Element {
    let mut counts: Vec<(Progression, usize)> = Vec::new();
    for item in day.items() {
        match counts
            .iter_mut()
            .find(|(kind, _)| *kind == item.progression)
        {
            Some((_, count)) => *count += 1,
            None => counts.push((item.progression, 1)),
        }
    }
    let common_kind = counts
        .iter()
        .max_by_key(|(_, count)| *count)
        .map_or(Progression::None, |(kind, _)| *kind);
    let step = day
        .items()
        .find(|item| item.progression == common_kind)
        .and_then(|item| item.step)
        .or_else(|| Mass::from_kg(DEFAULT_STEP_KG));
    let step = step.map_or_else(String::new, |step| crate::format::load(units, step));
    let text = match common_kind {
        Progression::None => common::t("routine-progression-none"),
        Progression::DoubleProgression => t!("routine-progression-double", step = step),
        Progression::LinearLoad => t!("routine-progression-linear", step = step),
        Progression::EffortBased => common::t("routine-progression-effort"),
    };
    ui::Card::new()
        .width(Size::fill())
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::MD)
                .child(
                    ui::Icon::new(IconName::Progress)
                        .size(22.)
                        .color(ui::use_theme().palette.accent),
                )
                .child(
                    rect()
                        .width(Size::flex(1.))
                        .child(
                            ui::Text::new(common::t("routine-progression"))
                                .role(ui::TextRole::BodyStrong),
                        )
                        .child(
                            ui::Text::new(text)
                                .role(ui::TextRole::Detail)
                                .tone(ui::Tone::Muted),
                        ),
                ),
        )
        .into_element()
}

/// IMPACTO ESTIMADO: set equivalents the day gives each muscle.
fn impact_card(
    day: &RoutineDay,
    index: usize,
    heads: &HashMap<ExerciseId, ExerciseHead>,
) -> Element {
    let lookup: HashMap<ExerciseId, Exercise> = heads
        .iter()
        .filter_map(|(id, head)| head.definition.clone().map(|definition| (*id, definition)))
        .collect();
    let volume = day.planned_volume(&lookup);
    let palette = ui::use_theme().palette;
    let state: ui::MuscleMapState = volume
        .iter()
        .map(|(muscle, sets)| {
            (
                common::region(*muscle),
                ui::RegionState::Load(common::level(*sets, None).max(1)),
            )
        })
        .collect();
    let back = volume
        .first()
        .is_some_and(|(muscle, _)| super::muscle::best_view(*muscle) == ui::BodyView::Back);
    let lines: Vec<Element> = volume
        .iter()
        .take(4)
        .map(|(muscle, sets)| {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .child(
                    rect().width(Size::flex(1.)).child(
                        ui::Text::new(crate::format::muscle(*muscle))
                            .role(ui::TextRole::Body)
                            .tone(ui::Tone::Muted),
                    ),
                )
                .child(
                    ui::Text::new(t!(
                        "routine-impact-sets",
                        sets = crate::format::formatter()
                            .number(*sets, istmo_i18n::Fraction::up_to(1))
                    ))
                    .role(ui::TextRole::BodyStrong),
                )
                .into_element()
        })
        .collect();
    let body = if lines.is_empty() {
        vec![
            ui::Text::new(common::t("routine-impact-empty"))
                .role(ui::TextRole::Detail)
                .tone(ui::Tone::Muted)
                .into_element(),
        ]
    } else {
        lines
    };
    ui::Card::new()
        .width(Size::fill())
        .child(
            ui::Text::new(t!("routine-impact", day = day_letter(index)).to_uppercase())
                .role(ui::TextRole::Tag)
                .tone(ui::Tone::Muted),
        )
        .child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::LG)
                .child(
                    rect()
                        .width(Size::flex(1.))
                        .spacing(ui::Space::SM)
                        .children(body)
                        .child(
                            ui::Text::new(common::t("routine-impact-estimate"))
                                .role(ui::TextRole::Detail)
                                .tone(ui::Tone::Subtle),
                        ),
                )
                .child(
                    rect()
                        .width(Size::px(64.))
                        .height(Size::px(120.))
                        .background(palette.surface.with_a(0))
                        .child(
                            ui::MuscleMap::new(if back {
                                ui::BodyView::Back
                            } else {
                                ui::BodyView::Front
                            })
                            .state(state)
                            .width(Size::px(64.))
                            .height(Size::px(120.)),
                        ),
                ),
        )
        .into_element()
}

/// R2: one exercise's targets, place and superset.
#[derive(Clone, PartialEq)]
pub struct ItemSheet(pub RoutineItemId);

impl Component for ItemSheet {
    #[expect(clippy::too_many_lines, reason = "one sheet's controls in order")]
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let id = self.0;
        let heads = use_heads();
        let found = nav.read().editor().and_then(|draft| {
            draft
                .content
                .days
                .iter()
                .enumerate()
                .find_map(|(index, day)| {
                    let place = day.place(id)?;
                    let block = day.blocks.get(place.block)?;
                    Some((
                        index,
                        day.clone(),
                        place,
                        block.items.get(place.index)?.clone(),
                    ))
                })
        });
        let note_start = found
            .as_ref()
            .and_then(|(_, _, _, item)| item.note.clone())
            .unwrap_or_default();
        let note = use_state(move || note_start);
        use_side_effect(move || {
            let typed = note.read().clone();
            let mut nav = nav.write();
            if let Some(item) = nav
                .editor_mut()
                .and_then(|draft| draft.day_of_mut(id))
                .and_then(|day| day.item_mut(id))
            {
                let value = (!typed.trim().is_empty()).then(|| typed.clone());
                if item.note != value {
                    item.note = value;
                }
            }
        });
        let Some((day_index, day, place, item)) = found else {
            return ui::Sheet::new()
                .title(common::t("routine-item-gone"))
                .on_dismiss(move || nav.write().close())
                .into_element();
        };
        let heads = heads.read().clone();
        let haptic = shell;
        let tick = move |moved: bool| {
            haptic.haptic(if moved {
                Haptic::Selection
            } else {
                Haptic::Boundary
            });
        };
        let (min, max) = item.reps.unwrap_or(NEW_REPS_FALLBACK);
        let sets = ui::NumberStepper::new(
            common::t("routine-item-sets"),
            item.sets.to_string(),
            common::t("routine-item-sets-unit"),
        )
        .at_min(item.sets <= 1)
        .on_decrement({
            let tick = tick.clone();
            move || {
                tick(item.sets > 1);
                change_item(nav, id, |item| {
                    item.sets = item.sets.saturating_sub(1).max(1);
                });
            }
        })
        .on_increment({
            let tick = tick.clone();
            move || {
                tick(item.sets < MAX_SETS);
                change_item(nav, id, |item| item.sets = (item.sets + 1).min(MAX_SETS));
            }
        });
        let reps_min = ui::NumberStepper::new(
            common::t("routine-item-reps-min"),
            min.to_string(),
            common::t("live-reps-unit"),
        )
        .at_min(min <= 1)
        .on_decrement({
            move || {
                change_item(nav, id, |item| {
                    let (min, max) = item.reps.unwrap_or(NEW_REPS_FALLBACK);
                    item.reps = Some((min.saturating_sub(1).max(1), max));
                });
            }
        })
        .on_increment({
            move || {
                change_item(nav, id, |item| {
                    let (min, max) = item.reps.unwrap_or(NEW_REPS_FALLBACK);
                    let next = (min + 1).min(MAX_REPS);
                    item.reps = Some((next, max.max(next)));
                });
            }
        });
        let reps_max = ui::NumberStepper::new(
            common::t("routine-item-reps-max"),
            max.to_string(),
            common::t("live-reps-unit"),
        )
        .at_min(max <= min)
        .on_decrement({
            move || {
                change_item(nav, id, |item| {
                    let (min, max) = item.reps.unwrap_or(NEW_REPS_FALLBACK);
                    item.reps = Some((min, max.saturating_sub(1).max(min)));
                });
            }
        })
        .on_increment({
            move || {
                change_item(nav, id, |item| {
                    let (min, max) = item.reps.unwrap_or(NEW_REPS_FALLBACK);
                    item.reps = Some((min, (max + 1).min(MAX_REPS)));
                });
            }
        });
        let rest_seconds = item.rest.map_or(0, |rest| rest.as_secs());
        let rest = ui::NumberStepper::new(
            common::t("routine-item-rest"),
            if rest_seconds == 0 {
                common::t("routine-item-rest-none")
            } else {
                crate::format::clock(rest_seconds)
            },
            common::t("routine-item-rest-unit"),
        )
        .at_min(rest_seconds == 0)
        .on_decrement({
            move || {
                change_item(nav, id, |item| {
                    let now = item.rest.map_or(0, |rest| rest.as_secs());
                    let next = now.saturating_sub(REST_STEP);
                    item.rest = (next > 0).then(|| Duration::from_secs(next));
                });
            }
        })
        .on_increment({
            move || {
                change_item(nav, id, |item| {
                    let now = item.rest.map_or(0, |rest| rest.as_secs());
                    item.rest = Some(Duration::from_secs((now + REST_STEP).min(MAX_REST)));
                });
            }
        });
        let effort_kind = match item.effort {
            None => 0,
            Some(EffortTarget::Rir(_)) => 1,
            Some(EffortTarget::Rpe(_)) => 2,
        };
        let effort_kinds = vec![
            common::t("routine-effort-none").into(),
            common::t("routine-effort-rir").into(),
            common::t("routine-effort-rpe").into(),
        ];
        let effort_switch = ui::SegmentedControl::new(effort_kinds, effort_kind).on_select({
            move |index: usize| {
                change_item(nav, id, move |item| {
                    item.effort = match index {
                        1 => Rir::new(2).map(EffortTarget::Rir),
                        2 => Rpe::new(8.0).map(EffortTarget::Rpe),
                        _ => None,
                    };
                });
            }
        });
        let effort_scale = match item.effort {
            None => None,
            Some(EffortTarget::Rir(rir)) => Some(
                ui::ScaleSelector::new(
                    common::t("live-rir"),
                    ["0", "1", "2", "3", "4"]
                        .map(|text| text.to_owned().into())
                        .to_vec(),
                )
                .selected(Some(usize::from(rir.get().min(4))))
                .on_select({
                    move |index: usize| {
                        let value = u8::try_from(index).unwrap_or(2);
                        change_item(nav, id, move |item| {
                            item.effort = Rir::new(value).map(EffortTarget::Rir);
                        });
                    }
                }),
            ),
            Some(EffortTarget::Rpe(rpe)) => Some(
                ui::ScaleSelector::new(
                    common::t("live-rpe"),
                    ["6", "7", "8", "9", "10"]
                        .map(|text| text.to_owned().into())
                        .to_vec(),
                )
                .selected(Some(
                    usize::try_from((rpe.get().round() as i64 - 6).clamp(0, 4)).unwrap_or(2),
                ))
                .on_select({
                    move |index: usize| {
                        #[expect(clippy::cast_precision_loss, reason = "0..=4")]
                        let value = 6.0 + index as f64;
                        change_item(nav, id, move |item| {
                            item.effort = Rpe::new(value).map(EffortTarget::Rpe);
                        });
                    }
                }),
            ),
        };
        let progressions = [
            Progression::None,
            Progression::DoubleProgression,
            Progression::LinearLoad,
            Progression::EffortBased,
        ];
        let progression = ui::SegmentedControl::new(
            vec![
                common::t("routine-progression-kind-none").into(),
                common::t("routine-progression-kind-double").into(),
                common::t("routine-progression-kind-linear").into(),
                common::t("routine-progression-kind-effort").into(),
            ],
            progressions
                .iter()
                .position(|kind| *kind == item.progression)
                .unwrap_or(0),
        )
        .on_select({
            move |index: usize| {
                let kind = progressions
                    .get(index)
                    .copied()
                    .unwrap_or(Progression::None);
                change_item(nav, id, move |item| {
                    item.progression = kind;
                    if matches!(
                        kind,
                        Progression::DoubleProgression | Progression::LinearLoad
                    ) && item.step.is_none()
                    {
                        item.step = Mass::from_kg(DEFAULT_STEP_KG);
                    }
                });
            }
        });
        let note_long = note.read().chars().count() > myos_core::routine::MAX_NOTE_CHARS;
        let joined = day
            .blocks
            .get(place.block)
            .is_some_and(|block| block.items.len() > 1);
        let has_next = place.block + 1 < day.blocks.len();
        let block_index = place.block;
        let up = ui::Button::secondary(common::t("routine-move-up"))
            .size(ui::ButtonSize::Medium)
            .icon(IconName::ChevronUp)
            .expanded()
            .on_press({
                let tick = tick.clone();
                move || {
                    tick(restructure_day(nav, id, move |day| {
                        day.move_item(id, Move::Up)
                    }));
                }
            });
        let down = ui::Button::secondary(common::t("routine-move-down"))
            .size(ui::ButtonSize::Medium)
            .icon(IconName::ChevronDown)
            .expanded()
            .on_press({
                let tick = tick;
                move || {
                    tick(restructure_day(nav, id, move |day| {
                        day.move_item(id, Move::Down)
                    }));
                }
            });
        let superset = if joined {
            Some(
                ui::Button::secondary(common::t("routine-ungroup"))
                    .icon(IconName::Link)
                    .expanded()
                    .on_press({
                        move || {
                            restructure_day(nav, id, move |day| day.ungroup(block_index));
                        }
                    }),
            )
        } else if has_next {
            Some(
                ui::Button::secondary(common::t("routine-group"))
                    .icon(IconName::Link)
                    .expanded()
                    .on_press({
                        move || {
                            restructure_day(nav, id, move |day| day.group_with_next(block_index));
                        }
                    }),
            )
        } else {
            None
        };
        let remove = ui::Button::destructive(common::t("routine-remove-exercise"))
            .icon(IconName::Trash)
            .expanded()
            .on_press(move || {
                restructure_day(nav, id, move |day| day.remove(id));
                nav.write().close();
            });
        let stack = ui::use_environment().clamped_text_scale() > super::today::LARGE_TEXT;
        let pair = |a: Element, b: Element| {
            rect()
                .width(Size::fill())
                .spacing(ui::Space::MD)
                .maybe(!stack, |row| row.horizontal().content(Content::flex()))
                .child(
                    rect()
                        .width(if stack { Size::fill() } else { Size::flex(1.) })
                        .child(a),
                )
                .child(
                    rect()
                        .width(if stack { Size::fill() } else { Size::flex(1.) })
                        .child(b),
                )
                .into_element()
        };
        ui::Sheet::new()
            .title(head_name(&heads, item.exercise))
            .subtitle(day_chip(day_index, &day.name))
            .detents([ui::Detent::Expanded], 0)
            .on_dismiss(move || nav.write().close())
            .footer(
                rect()
                    .width(Size::fill())
                    .padding((ui::Space::MD, ui::use_width_class().gutter()))
                    .child(
                        ui::Button::primary(common::t("action-done"))
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .on_press(move || nav.write().close()),
                    ),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::LG)
                    .child(
                        ui::Button::ghost(common::t("live-how"))
                            .size(ui::ButtonSize::Medium)
                            .icon(IconName::Play)
                            .on_press(move || {
                                nav.write().open(Sheet::Guide(item.exercise, Some(id)));
                            }),
                    )
                    .child(sets)
                    .child(pair(reps_min.into_element(), reps_max.into_element()))
                    .child(rest)
                    .child(
                        ui::Text::new(common::t("routine-effort")).role(ui::TextRole::BodyStrong),
                    )
                    .child(effort_switch)
                    .maybe_child(effort_scale)
                    .child(
                        ui::Text::new(common::t("routine-progression"))
                            .role(ui::TextRole::BodyStrong),
                    )
                    .child(progression)
                    .child(
                        ui::TextField::new(note)
                            .label(common::t("routine-item-note"))
                            .placeholder(common::t("routine-item-note-hint"))
                            .error(note_long.then(|| common::t("routine-item-note-long"))),
                    )
                    .child(pair(up.into_element(), down.into_element()))
                    .maybe_child(superset)
                    .child(remove),
            )
            .into_element()
    }
}

/// Change item `id` of the draft.
fn change_item(
    mut nav: State<Nav>,
    id: RoutineItemId,
    apply: impl FnOnce(&mut myos_core::routine::RoutineItem),
) {
    let mut nav = nav.write();
    if let Some(item) = nav
        .editor_mut()
        .and_then(|draft| draft.day_of_mut(id))
        .and_then(|day| day.item_mut(id))
    {
        apply(item);
    }
}

/// Change the day holding item `id`; whether it changed.
fn restructure_day(
    mut nav: State<Nav>,
    id: RoutineItemId,
    apply: impl FnOnce(&mut RoutineDay) -> bool,
) -> bool {
    let mut nav = nav.write();
    nav.editor_mut()
        .and_then(|draft| draft.day_of_mut(id))
        .is_some_and(apply)
}

/// Rep range shown when an item has none.
const NEW_REPS_FALLBACK: (u16, u16) = super::routines::NEW_REPS;

/// R2: a day's name, or removing it.
#[derive(Clone, PartialEq)]
pub struct DaySheet(pub RoutineDayId);

impl Component for DaySheet {
    fn render(&self) -> impl IntoElement {
        let mut nav = use_nav();
        let id = self.0;
        let found = nav.read().editor().and_then(|draft| {
            draft
                .content
                .days
                .iter()
                .enumerate()
                .find(|(_, day)| day.id == id)
                .map(|(index, day)| (index, day.name.clone(), day.items().count()))
        });
        let start = found
            .as_ref()
            .map(|(_, name, _)| name.clone())
            .unwrap_or_default();
        let name = use_state(move || start);
        use_side_effect(move || {
            let typed = name.read().clone();
            let mut nav = nav.write();
            if let Some(day) = nav
                .editor_mut()
                .and_then(|draft| draft.content.days.iter_mut().find(|day| day.id == id))
                && day.name != typed
            {
                day.name = typed;
            }
        });
        let Some((index, _, exercises)) = found else {
            return ui::Sheet::new()
                .title(common::t("routine-item-gone"))
                .on_dismiss(move || nav.write().close())
                .into_element();
        };
        let long = name.read().chars().count() > myos_core::routine::MAX_NAME_CHARS;
        ui::Sheet::new()
            .title(t!("routine-day-letter", letter = day_letter(index)))
            .subtitle(t!("routine-day-exercises", count = exercises as i64))
            .on_dismiss(move || nav.write().close())
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(ui::Space::LG)
                    .child(
                        ui::TextField::new(name)
                            .label(common::t("routine-day-name"))
                            .placeholder(common::t("routine-day-name-hint"))
                            .error(long.then(|| common::t("routine-day-name-long"))),
                    )
                    .child(
                        ui::Button::destructive(common::t("routine-remove-day"))
                            .icon(IconName::Trash)
                            .expanded()
                            .on_press(move || {
                                let mut nav = nav.write();
                                if let Some(draft) = nav.editor_mut() {
                                    draft.content.days.retain(|day| day.id != id);
                                    draft.day =
                                        draft.day.min(draft.content.days.len().saturating_sub(1));
                                }
                                nav.close();
                            }),
                    )
                    .child(
                        ui::Button::primary(common::t("action-done"))
                            .size(ui::ButtonSize::Large)
                            .expanded()
                            .on_press(move || nav.write().close()),
                    ),
            )
            .into_element()
    }
}

/// DB2's third pane: exercises to add to the day open in the editor.
#[derive(Clone, PartialEq)]
pub(super) struct ExerciseAside {
    /// What switches the pane to something else, above the title.
    pub(super) tabs: Option<Element>,
}

impl Component for ExerciseAside {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = use_nav();
        let revision = use_revision();
        let query = use_state(String::new);
        let mut mine = use_state(|| true);
        let entries = use_memo(move || {
            let _seen = *revision.read();
            shell.core().training().library(&LibraryFilter {
                query: query.read().clone(),
                muscle: None,
                my_equipment: *mine.read(),
                modality: None,
            })
        });
        let editing = nav.read().editor().is_some();
        let mut top: Vec<Element> = self.tabs.clone().into_iter().collect();
        top.extend([
            ui::Text::new(common::t("routine-exercises"))
                .role(ui::TextRole::Title2)
                .into_element(),
            ui::SearchField::new(query, common::t("library-search")).into_element(),
            ui::Chip::new(common::t("library-my-equipment"))
                .kind(if mine() {
                    ui::ChipKind::Selected
                } else {
                    ui::ChipKind::Neutral
                })
                .on_press(move || mine.toggle())
                .into_element(),
        ]);
        let mut children = Vec::new();
        if !editing {
            children.push(
                ui::Text::new(common::t("routine-exercises-pick"))
                    .role(ui::TextRole::Detail)
                    .tone(ui::Tone::Muted)
                    .into_element(),
            );
        }
        match &*entries.read() {
            myos_app::Screen::Ready(entries) => {
                let mut group = ui::ListGroup::new();
                for entry in entries.iter().take(40) {
                    let exercise = entry.exercise.id;
                    group = group.row(
                        ui::ListRow::new(
                            entry
                                .exercise
                                .name
                                .clone()
                                .unwrap_or_else(|| common::t("exercise-unnamed")),
                        )
                        .subtitle(crate::format::equipment_set(entry.equipment))
                        .leading(ui::Leading::Element(thumbnail(&entry.primary)))
                        .action(technique::guide_button(exercise, nav))
                        .trailing(ui::Trailing::Element(
                            ui::Icon::new(IconName::Plus).size(18.).into_element(),
                        ))
                        .enabled(editing)
                        .on_press(move || {
                            if let Some(day) =
                                nav.write().editor_mut().and_then(EditorDraft::day_mut)
                            {
                                day.push([new_item(exercise)]);
                            }
                        }),
                    );
                }
                children.push(group.into_element());
            }
            myos_app::Screen::Empty(_) => children.push(
                ui::Text::new(common::t("library-none-title"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted)
                    .into_element(),
            ),
            myos_app::Screen::Failed(error) => children.push(common::failed(error, None)),
        }
        common::page_with(common::PAGE_WIDTH, top, children)
            .in_pane(ui::Space::LG)
            .showing((query.read().clone(), mine()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_lands_past_the_rows_it_crossed_halfway() {
        let mut day = RoutineDay::new("A");
        let exercise = |n| ExerciseId::from(uuid::Uuid::from_u128(n));
        day.push([
            new_item(exercise(1)),
            new_item(exercise(2)),
            new_item(exercise(3)),
        ]);
        day.group_with_next(1);
        // Blocks: [1] (one row), [2, 3] (two rows).
        assert_eq!(drop_index(&day, 0, 10.), 0, "a nudge stays");
        assert_eq!(
            drop_index(&day, 0, ROW_STEP),
            0,
            "half a superset is not enough"
        );
        assert_eq!(drop_index(&day, 0, ROW_STEP * 1.2), 1);
        assert_eq!(drop_index(&day, 1, -ROW_STEP * 0.6), 0);
        assert_eq!(drop_index(&day, 1, 500.), 1, "nothing below the last");
    }
}
