//! DP3: a weekly nutrition plan written for one client.
//!
//! Sent to them:
//! the day's targets, the week by weekday (each weekday follows a day type
//! or is free), the meals of each day type with their foods, and the
//! allowed swaps. The same editor as the user's own plan (N4), with the
//! week grid of the board above it.
//!
//! The plan never becomes one of the professional's own: it is written in
//! memory, starts from the last plan sent to that client, and goes to the
//! client's app as a delivery they accept. Only clients who share their
//! diet can be picked.

use freya::prelude::*;
use istmo_i18n::t;
use myos_api::GrantCategory;
use myos_api::deliveries::{DeliveryInfo, DeliveryKind, DeliveryState};
use myos_app::pro::ClientCard;
use myos_app::state::Remote;
use myos_app::{Action, Observable};
use myos_core::diet::FoodRef;
use myos_core::nutrition::{DayKind, PlanContent, SwapGroup};
use myos_uikit::{self as ui, IconName};
use uuid::Uuid;

use super::client_name;
use crate::context::{use_data, use_observable, use_shell};
use crate::screens::common;
use crate::screens::diet::{day_kind_name, slot_name};
use crate::screens::nutrition_plan::{FoodPicker, PlanForm, meal_form, targets_form, week_form};
use crate::screens::settings::{action_error, remote_status};

/// Plans sent to `client`, newest first, with their content.
fn sent_plans(sent: &[DeliveryInfo], client: Uuid) -> Vec<(DeliveryInfo, PlanContent)> {
    let mut plans: Vec<(DeliveryInfo, PlanContent)> = sent
        .iter()
        .filter(|delivery| {
            delivery.kind == DeliveryKind::NutritionPlan
                && delivery.client_id == client
                && delivery.state != DeliveryState::Withdrawn
        })
        .filter_map(|delivery| {
            myos_store::transfer::plan_from_bytes(&delivery.content.0)
                .ok()
                .map(|content| (delivery.clone(), content))
        })
        .collect();
    plans.sort_by_key(|(delivery, _)| std::cmp::Reverse(delivery.created_at_ms));
    plans
}

/// The day type a weekday follows in the form (Monday 0); `None`: free.
fn kind_on(form: &PlanForm, weekday: usize) -> Option<DayKind> {
    match form.schedule {
        Some(schedule) => schedule.0.get(weekday).copied().flatten(),
        None => form.days.first().map(|day| day.kind),
    }
}

/// DP3's page.
#[derive(Clone, PartialEq)]
pub struct PlansPage;

impl Component for PlansPage {
    #[expect(
        clippy::too_many_lines,
        reason = "DP3's header, targets, week, editor and side"
    )]
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let core = shell.core().clone();
        let (slot, clients) = use_observable(|| Observable::new(Remote::<Vec<ClientCard>>::Idle));
        let (sent_slot, sent) =
            use_observable(|| Observable::new(Remote::<Vec<DeliveryInfo>>::Idle));
        let (sender, sending) = use_observable(|| Observable::new(Action::Idle));
        let (profile_slot, profile) = use_observable(|| Observable::new(Remote::Idle));
        let mut client = use_state(|| None::<Uuid>);
        let mut picking = use_state(|| true);
        let mut form =
            use_state(|| PlanForm::for_client(&common::t("pro-plan-default-name"), None));
        let mut selected_meal = use_state(|| 0_usize);
        let mut selected_weekday = use_state(|| 0_usize);
        let query = use_state(String::new);
        let swap_name = use_state(String::new);
        let mut swap_adding = use_state(|| None::<usize>);
        let mut name_value = use_state(|| common::t("pro-plan-default-name"));
        use_side_effect(move || {
            let typed = name_value.read().clone();
            if form.peek().name != typed {
                form.write().name = typed;
            }
        });
        let units = use_data(|core| core.settings().units().unwrap_or_default())();
        let results = {
            let shell = shell.clone();
            use_memo(move || {
                let text = query.read().clone();
                shell.core().diet().search_foods(&text).unwrap_or_default()
            })
        };
        use_hook({
            let core = core.clone();
            let slot = slot.clone();
            let sent_slot = sent_slot.clone();
            move || {
                core.pro().load_clients(&slot);
                core.pro().load_sent(&sent_slot);
                core.pro().load_profile(&profile_slot);
            }
        });
        let now = core.now().as_millisecond();
        let wide = ui::use_width_class() == ui::WidthClass::Expanded;
        let live: Vec<ClientCard> = clients
            .read()
            .data()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|card| card.entry.link.ended_at_ms.is_none())
            .collect();
        let chosen = client().and_then(|id| {
            live.iter()
                .find(|card| card.entry.link.client_id == id)
                .cloned()
        });
        let history = match (client(), sent.read().data()) {
            (Some(id), Some(sent)) => sent_plans(sent, id),
            _ => Vec::new(),
        };
        let current = form.read().clone();
        let pro_name = profile
            .read()
            .data()
            .cloned()
            .flatten()
            .map(|profile: myos_api::orgs::ProfessionalProfile| profile.display_name)
            .unwrap_or_default();

        // Header.
        let title = chosen.as_ref().map_or_else(
            || common::t("pro-nav-plans"),
            |card| {
                t!(
                    "pro-plan-title",
                    plan = current.name.clone(),
                    client = client_name(&card.entry)
                )
            },
        );
        let meta = chosen.as_ref().map(|_| match history.first() {
            Some((latest, _)) => t!(
                "pro-plan-meta",
                owner = pro_name.clone(),
                version = history.len() as i64,
                day = crate::screens::settings::day_of(latest.created_at_ms, &core)
            ),
            None => t!("pro-plan-meta-new", owner = pro_name.clone()),
        });
        let send_core = core.clone();
        let send_shell = shell.clone();
        let sent_reload = sent_slot;
        let header = rect()
            .width(Size::fill())
            .horizontal()
            .content(if wide {
                Content::flex()
            } else {
                Content::wrap_spacing(ui::Space::MD)
            })
            .cross_align(Alignment::Center)
            .spacing(ui::Space::LG)
            .child(
                rect()
                    .width(if wide { Size::flex(1.) } else { Size::fill() })
                    .spacing(ui::Space::XS)
                    .child(ui::Text::new(title).role(ui::TextRole::PageTitle))
                    .maybe_child(meta.map(|meta| {
                        ui::Text::new(meta)
                            .role(ui::TextRole::Detail)
                            .tone(ui::Tone::Muted)
                    })),
            )
            .child(
                ui::Button::primary(common::t("pro-plan-send"))
                    .size(ui::ButtonSize::Medium)
                    .enabled(chosen.is_some())
                    .loading(matches!(*sending.read(), Action::Running))
                    .on_press(move || {
                        form.write().tried = true;
                        let current = form.read().clone();
                        let name = current.name.trim().to_owned();
                        let (Some(id), Ok(content), false) =
                            (*client.peek(), current.content(), name.is_empty())
                        else {
                            send_shell.haptic(crate::platform::Haptic::Warning);
                            return;
                        };
                        let sent_reload = sent_reload.clone();
                        send_core.perform(&sender, move |app| {
                            app.pro().send_nutrition_plan(id, name, &content)?;
                            app.pro().load_sent(&sent_reload);
                            Ok(())
                        });
                    }),
            )
            .into_element();
        let top = vec![header];
        let mut children = Vec::new();
        if matches!(*sending.read(), Action::Done) {
            children.push(
                ui::Banner::new(
                    ui::Signal::Positive,
                    IconName::Check,
                    common::t("pro-plan-sent"),
                )
                .into_element(),
            );
        }
        children.extend(action_error(&sending.read()));
        let retry_core = core;
        let retry_slot = slot;
        if let Some(status) = remote_status(&clients.read(), now, move || {
            retry_core.pro().load_clients(&retry_slot);
        }) {
            children.push(status);
        }

        // The client.
        children.push(
            ui::PickerField::new(
                IconName::Users,
                chosen.as_ref().map_or_else(
                    || common::t("pro-plan-pick-client"),
                    |card| client_name(&card.entry),
                ),
            )
            .placeholder(chosen.is_none())
            .on_press(move || picking.toggle())
            .into_element(),
        );
        if picking() && clients.read().data().is_some() {
            let mut group = ui::ListGroup::new();
            for card in &live {
                let id = card.entry.link.client_id;
                let can = card.shared.contains(&GrantCategory::Diet);
                let latest = sent
                    .read()
                    .data()
                    .and_then(|sent| sent_plans(sent, id).into_iter().next());
                let mut row = ui::ListRow::new(client_name(&card.entry))
                    .leading(ui::Leading::Avatar(client_name(&card.entry).into()))
                    .selected(client() == Some(id))
                    .enabled(can)
                    .on_press(move || {
                        client.set(Some(id));
                        picking.set(false);
                        let start = latest.clone();
                        let name = start.as_ref().map_or_else(
                            || common::t("pro-plan-default-name"),
                            |(delivery, _)| delivery.title.clone(),
                        );
                        name_value.set(name.clone());
                        form.set(PlanForm::for_client(
                            &name,
                            start.as_ref().map(|(_, content)| content),
                        ));
                        selected_meal.set(0);
                    });
                if !can {
                    row = row.subtitle_signal(common::t("pro-plan-no-diet"), ui::Signal::Excess);
                }
                group = group.row(row);
            }
            children.push(if live.is_empty() {
                ui::Text::new(common::t("pro-plan-no-clients"))
                    .role(ui::TextRole::Body)
                    .tone(ui::Tone::Muted)
                    .into_element()
            } else {
                group.into_element()
            });
        }
        if chosen.is_none() {
            children.push(
                ui::Card::new()
                    .width(Size::fill())
                    .child(
                        ui::EmptyState::new(
                            common::t("pro-plan-empty-title"),
                            common::t("pro-plan-empty-body"),
                        )
                        .art(ui::EmptyArt::Icon(IconName::Apple)),
                    )
                    .into_element(),
            );
            return common::page_with(common::GRID_WIDTH, top, children);
        }

        // Targets of the first day type, and the rest day's energy.
        let content = current.content().ok();
        let first = content
            .as_ref()
            .and_then(|content| content.days.first().cloned());
        let rest = content.as_ref().and_then(|content| {
            content
                .days
                .iter()
                .find(|day| day.kind == DayKind::Rest)
                .cloned()
        });
        let figure = |label: String, value: String, note: String| {
            rect()
                .width(if wide {
                    Size::flex(1.)
                } else {
                    Size::percent(48.)
                })
                .spacing(ui::Space::XS)
                .child(
                    ui::Text::new(label)
                        .role(ui::TextRole::Detail)
                        .tone(ui::Tone::Muted),
                )
                .child(ui::Text::new(value).role(ui::TextRole::Title2))
                .child(
                    ui::Text::new(note)
                        .role(ui::TextRole::Caption)
                        .tone(ui::Tone::Muted),
                )
                .into_element()
        };
        let targets = first.as_ref().map(|day| day.targets).unwrap_or_default();
        let grams = |value: Option<u32>| {
            value.map_or_else(|| "\u{2014}".to_owned(), |grams| format!("{grams} g"))
        };
        children.push(
            ui::Card::new()
                .width(Size::fill())
                .child(
                    rect()
                        .width(Size::fill())
                        .horizontal()
                        .content(if wide {
                            Content::flex()
                        } else {
                            Content::wrap_spacing(ui::Space::MD)
                        })
                        .spacing(ui::Space::MD)
                        .child(figure(
                            common::t("pro-plan-energy"),
                            targets.energy_kcal.map_or_else(
                                || "\u{2014}".to_owned(),
                                |kcal| crate::format::energy(units, kcal),
                            ),
                            rest.as_ref()
                                .and_then(|rest| rest.targets.energy_kcal)
                                .map_or_else(
                                    || common::t("pro-plan-every-day"),
                                    |kcal| {
                                        t!(
                                            "pro-plan-on-rest",
                                            energy = crate::format::energy(units, kcal)
                                        )
                                    },
                                ),
                        ))
                        .child(figure(
                            common::t("pro-plan-protein"),
                            grams(targets.protein_g),
                            common::t("pro-plan-per-day"),
                        ))
                        .child(figure(
                            common::t("pro-plan-carbs"),
                            grams(targets.carbohydrate_g),
                            common::t("pro-plan-per-day"),
                        ))
                        .child(figure(
                            common::t("pro-plan-fat"),
                            grams(targets.fat_g),
                            common::t("pro-plan-per-day"),
                        )),
                )
                .into_element(),
        );

        // The week: meals of each weekday's day type.
        let palette = ui::use_theme().palette;
        let meal_rows = current
            .days
            .iter()
            .map(|day| day.meals.len())
            .max()
            .unwrap_or(0);
        // Columns in the order the professional's week runs; slots stay
        // Monday first.
        let order: Vec<usize> = crate::format::week_days(
            shell
                .core()
                .week_start()
                .unwrap_or(jiff::civil::Weekday::Monday),
        )
        .into_iter()
        .map(|day| usize::try_from(day.to_monday_zero_offset()).unwrap_or(0))
        .collect();
        let mut grid = ui::Card::new().width(Size::fill()).child(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .spacing(ui::Space::XS)
                .child(rect().width(Size::px(92.)))
                .children(order.iter().map(|&weekday| {
                    let day = jiff::civil::Weekday::from_monday_zero_offset(
                        i8::try_from(weekday).unwrap_or(0),
                    )
                    .unwrap_or(jiff::civil::Weekday::Monday);
                    let kind = kind_on(&current, weekday);
                    let note = kind.and_then(|kind| {
                        current
                            .days
                            .iter()
                            .find(|plan| plan.kind == kind)
                            .and_then(|plan| plan.day().ok())
                            .and_then(|plan| plan.targets.energy_kcal)
                            .map(|kcal| crate::screens::nutrition_plan::short_energy(units, kcal))
                    });
                    rect()
                        .width(Size::flex(1.))
                        .center()
                        .child(
                            ui::Text::new(crate::format::short_weekday(day))
                                .role(ui::TextRole::Label),
                        )
                        .child(
                            ui::Text::new(match kind {
                                None => common::t("pro-plan-free"),
                                Some(_) => note.unwrap_or_default(),
                            })
                            .role(ui::TextRole::Caption)
                            .tone(ui::Tone::Muted),
                        )
                        .into_element()
                })),
        );
        for meal_index in 0..meal_rows {
            let row_name = current
                .days
                .iter()
                .find_map(|day| day.meals.get(meal_index))
                .map_or_else(String::new, |meal| {
                    meal.slot.map_or_else(|| meal.name.clone(), slot_name)
                });
            let cells = order.iter().map(|&weekday| {
                let kind = kind_on(&current, weekday);
                let day_index =
                    kind.and_then(|kind| current.days.iter().position(|day| day.kind == kind));
                let meal = day_index
                    .and_then(|at| current.days.get(at))
                    .and_then(|day| day.meals.get(meal_index));
                let picked = selected_weekday() == weekday
                    && selected_meal() == meal_index
                    && kind.is_some();
                let body = match meal {
                    Some(meal) => {
                        let foods: Vec<String> =
                            meal.foods.iter().map(|food| food.name.clone()).collect();
                        let kcal = shell
                            .core()
                            .diet()
                            .planned_energy(&meal.foods)
                            .ok()
                            .flatten();
                        rect()
                            .width(Size::fill())
                            .spacing(ui::Space::XS)
                            .child(
                                label()
                                    .width(Size::fill())
                                    .text(if foods.is_empty() {
                                        common::t("pro-plan-cell-empty")
                                    } else {
                                        foods.join(" + ")
                                    })
                                    .font_size(12.)
                                    .font_weight(700)
                                    .color(palette.ink)
                                    .max_lines(3)
                                    .text_overflow(TextOverflow::Ellipsis),
                            )
                            .maybe_child(kcal.map(|kcal| {
                                label()
                                    .text(crate::format::energy(units, kcal))
                                    .font_size(11.)
                                    .color(palette.ink_subtle)
                            }))
                            .into_element()
                    }
                    None if kind.is_none() => label()
                        .text(common::t("pro-plan-free-cell"))
                        .font_size(12.)
                        .color(palette.ink_subtle)
                        .into_element(),
                    None => rect().into_element(),
                };
                let mut cell = rect()
                    .width(Size::flex(1.))
                    .height(Size::px(96.))
                    .padding(ui::Space::SM)
                    .corner_radius(12.);
                if kind.is_none() {
                    cell = cell.center().border(
                        Border::new()
                            .fill(palette.line)
                            .width(1.)
                            .alignment(BorderAlignment::Inner),
                    );
                } else {
                    cell = cell.background(palette.surface_raised);
                }
                if picked {
                    cell = cell.border(
                        Border::new()
                            .fill(palette.ink)
                            .width(2.)
                            .alignment(BorderAlignment::Inner),
                    );
                }
                cell.child(body)
                    .on_press(move |_| {
                        if let Some(at) = day_index {
                            selected_weekday.set(weekday);
                            selected_meal.set(meal_index);
                            let mut form = form.write();
                            form.day = at;
                            form.adding = None;
                        }
                    })
                    .into_element()
            });
            grid = grid.child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(ui::Space::XS)
                    .child(
                        rect()
                            .width(Size::px(92.))
                            .child(ui::Text::new(row_name).role(ui::TextRole::BodyStrong)),
                    )
                    .children(cells),
            );
        }

        // The side: the meal picked, its foods, the swaps.
        let day_index = current.day.min(current.days.len().saturating_sub(1));
        let mut side = vec![];
        if let Some(day) = current.days.get(day_index) {
            let weekday = jiff::civil::Weekday::from_monday_zero_offset(
                i8::try_from(selected_weekday()).unwrap_or(0),
            )
            .unwrap_or(jiff::civil::Weekday::Monday);
            if let Some(meal) = day.meals.get(selected_meal()) {
                side.push(
                    ui::Text::new(t!(
                        "pro-plan-cell-title",
                        meal = meal.slot.map_or_else(|| meal.name.clone(), slot_name),
                        day = crate::format::weekday_long(weekday)
                    ))
                    .role(ui::TextRole::CardTitle)
                    .into_element(),
                );
                side.push(
                    ui::Text::new(t!("pro-plan-cell-kind", kind = day_kind_name(day.kind)))
                        .role(ui::TextRole::Caption)
                        .tone(ui::Tone::Muted)
                        .into_element(),
                );
                side.push(meal_form(
                    meal,
                    day_index,
                    selected_meal().min(day.meals.len().saturating_sub(1)),
                    form,
                ));
                if let Some(meal) = current.adding {
                    side.push(
                        FoodPicker {
                            form,
                            day: day_index,
                            meal,
                        }
                        .into_element(),
                    );
                }
            }
        }
        side.push(
            ui::SectionHeader::new(common::t("pro-plan-swaps").to_uppercase()).into_element(),
        );
        for (group_index, group) in current.swaps.iter().enumerate() {
            let names: Vec<String> = group
                .foods
                .iter()
                .filter_map(|food| {
                    shell
                        .core()
                        .diet()
                        .choice(food)
                        .ok()
                        .flatten()
                        .map(|choice| choice.name)
                })
                .collect();
            side.push(
                ui::ListRow::new(group.name.clone())
                    .subtitle(if names.is_empty() {
                        common::t("pro-plan-swap-empty")
                    } else {
                        names.join(", ")
                    })
                    .leading(ui::Leading::Icon(IconName::Swap))
                    .trailing(ui::Trailing::Element(
                        rect()
                            .horizontal()
                            .spacing(ui::Space::XS)
                            .child(
                                ui::IconButton::new(
                                    IconName::Plus,
                                    common::t("pro-plan-swap-add-food"),
                                )
                                .on_press(move || swap_adding.set(Some(group_index))),
                            )
                            .child(
                                ui::IconButton::new(
                                    IconName::Trash,
                                    common::t("pro-plan-swap-remove"),
                                )
                                .on_press(move || {
                                    let mut form = form.write();
                                    if group_index < form.swaps.len() {
                                        form.swaps.remove(group_index);
                                    }
                                    swap_adding.set(None);
                                }),
                            )
                            .into_element(),
                    ))
                    .into_element(),
            );
            if swap_adding() == Some(group_index) {
                side.push(ui::SearchField::new(query, common::t("diet-search")).into_element());
                let mut found = ui::ListGroup::new();
                for choice in results.read().iter().take(6) {
                    let food: FoodRef = choice.food.clone();
                    found = found.row(
                        ui::ListRow::new(choice.name.clone())
                            .trailing(ui::Trailing::Element(
                                ui::Icon::new(IconName::Plus).size(18.).into_element(),
                            ))
                            .on_press(move || {
                                let mut form = form.write();
                                if let Some(group) = form.swaps.get_mut(group_index)
                                    && !group.foods.contains(&food)
                                {
                                    group.foods.push(food.clone());
                                }
                            }),
                    );
                }
                side.push(found.into_element());
            }
        }
        let mut new_group = swap_name;
        side.push(
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::flex())
                .cross_align(Alignment::Center)
                .spacing(ui::Space::SM)
                .child(rect().width(Size::flex(1.)).child(
                    ui::TextField::new(swap_name).placeholder(common::t("pro-plan-swap-name")),
                ))
                .child(
                    ui::Button::secondary(common::t("pro-plan-swap-new"))
                        .size(ui::ButtonSize::Medium)
                        .icon(IconName::Plus)
                        .on_press(move || {
                            let name = new_group.peek().trim().to_owned();
                            if name.is_empty() {
                                return;
                            }
                            let mut form = form.write();
                            form.swaps.push(SwapGroup {
                                name,
                                foods: Vec::new(),
                            });
                            swap_adding.set(Some(form.swaps.len() - 1));
                            new_group.set(String::new());
                        }),
                )
                .into_element(),
        );
        side.push(
            ui::Text::new(t!(
                "pro-plan-client-note",
                name = chosen
                    .as_ref()
                    .map(|card| client_name(&card.entry))
                    .unwrap_or_default()
            ))
            .role(ui::TextRole::Caption)
            .tone(ui::Tone::Muted)
            .into_element(),
        );
        let side = ui::Card::new()
            .width(Size::fill())
            .children(side)
            .into_element();

        // The editor: name, day types, weekdays, targets.
        let split = ui::SegmentedControl::new(
            vec![
                common::t("diet-plan-every-day").into(),
                common::t("diet-plan-split").into(),
            ],
            usize::from(current.split()),
        )
        .on_select(move |index: usize| form.write().set_split(index == 1));
        let mut editor = vec![
            ui::TextField::new(name_value)
                .label(common::t("diet-plan-name"))
                .error(
                    (current.tried && current.name.trim().is_empty())
                        .then(|| common::t("diet-plan-name-missing")),
                )
                .into_element(),
            split.into_element(),
            week_form(&current, form),
        ];
        if let Some(day) = current.days.get(day_index) {
            editor.push(
                ui::Text::new(t!("pro-plan-targets-of", kind = day_kind_name(day.kind)))
                    .role(ui::TextRole::CardTitle)
                    .into_element(),
            );
            editor.push(targets_form(day, day_index, current.tried, form));
        }
        let editor = ui::Card::new()
            .width(Size::fill())
            .children(editor)
            .into_element();

        if wide {
            children.push(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::flex())
                    .spacing(ui::Space::LG)
                    .child(
                        rect()
                            .width(Size::flex(1.))
                            .spacing(ui::Space::LG)
                            .child(grid)
                            .child(editor),
                    )
                    .child(rect().width(Size::px(380.)).child(side))
                    .into_element(),
            );
        } else {
            children.push(grid.into_element());
            children.push(side);
            children.push(editor);
        }
        common::page_with(common::GRID_WIDTH, top, children)
    }
}
