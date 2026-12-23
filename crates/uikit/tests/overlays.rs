//! Overlays: dialogs centered in the room the safe area and the keyboard
//! leave and capped to it, toasts that appear, stay and leave, and the
//! phone sheet following drags between its detents.

mod support;

use std::cell::Cell;
use std::time::Duration;

use freya::prelude::*;
use freya_testing::TestingRunner;
use myos_uikit::{self as ui, IconName, ThemeMode};

const SAFE: ui::Insets = ui::Insets {
    top: 47.,
    right: 0.,
    bottom: 34.,
    left: 0.,
};

thread_local! {
    static ENV: Cell<Option<State<ui::Environment>>> = const { Cell::new(None) };
    static SETUP: Cell<(ThemeMode, f32, bool)> = const { Cell::new((ThemeMode::Dark, 1., false)) };
    static DISMISSED: Cell<bool> = const { Cell::new(false) };
    static UNDONE: Cell<bool> = const { Cell::new(false) };
    static DIALOG_CLOSED: Cell<bool> = const { Cell::new(false) };
}

fn environment() -> ui::Environment {
    let (_, text_scale, reduced_motion) = SETUP.with(Cell::get);
    ui::Environment {
        safe_area: SAFE,
        text_scale,
        reduced_motion,
        pointer: ui::Pointer::Fine,
        ..ui::Environment::default()
    }
}

fn screen(content: impl IntoElement) -> Element {
    let env = ui::use_provide_environment(environment());
    ENV.with(|cell| cell.set(Some(env)));
    ui::ThemeScope::new(SETUP.with(Cell::get).0)
        .expanded()
        .child(content)
        .into_element()
}

fn poll(test: &mut TestingRunner, millis: u64) {
    test.poll(Duration::from_millis(8), Duration::from_millis(millis));
    test.sync_and_update();
}

fn set_keyboard(test: &mut TestingRunner, height: f32) {
    test.run_in(|| {
        let mut env = ENV
            .with(Cell::get)
            .expect("the app provides the environment");
        env.write().keyboard = height;
    });
    poll(test, 100);
}

fn only(test: &TestingRunner, role: AccessibilityRole) -> Area {
    let areas = support::role_areas(test, role);
    assert_eq!(areas.len(), 1, "one {role:?} on screen");
    areas[0]
}

// Dialogs.

fn dialog_app() -> Element {
    let body = "Your history, your routines and your professionals' access. ".repeat(6);
    screen(
        ui::Dialog::new("Everything is deleted", body, "Delete account")
            .kind(ui::DialogKind::Destructive)
            .icon(IconName::Alert)
            .on_confirm(|| {})
            .cancel("Cancel", || {}),
    )
}

/// The room a dialog may use: the window minus the safe area, the
/// keyboard and a 20 px margin on phones.
fn room(size: (f32, f32), keyboard: f32) -> (f32, f32, f32, f32) {
    let margin = 20.;
    (
        margin,
        SAFE.top + margin,
        size.0 - margin,
        size.1 - SAFE.bottom.max(keyboard) - margin,
    )
}

#[test]
fn a_dialog_is_centered_in_the_window() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        SETUP.with(|cell| cell.set((mode, 1., false)));
        let size = (390., 844.);
        let mut test = support::runner(dialog_app, size);
        poll(&mut test, 300);
        support::Frame::capture(&mut test, &format!("overlay-dialog-{mode:?}"));
        let panel = only(&test, AccessibilityRole::AlertDialog);
        let (left, top, right, bottom) = room(size, 0.);
        assert!(
            (panel.center().x - f32::midpoint(left, right)).abs() <= 1.
                && (panel.center().y - f32::midpoint(top, bottom)).abs() <= 1.,
            "{mode:?}: dialog {panel:?} is not centered in the room"
        );
    }
}

#[test]
fn a_tall_dialog_scrolls_its_body_and_keeps_the_actions_in_view() {
    SETUP.with(|cell| cell.set((ThemeMode::Dark, 2., false)));
    let size = (390., 520.);
    let mut test = support::runner(dialog_app, size);
    poll(&mut test, 300);
    support::Frame::capture(&mut test, "overlay-dialog-tall");
    let panel = only(&test, AccessibilityRole::AlertDialog);
    let (_, top, _, bottom) = room(size, 0.);
    assert!(
        panel.min_y() >= top - 0.5 && panel.max_y() <= bottom + 0.5,
        "the dialog {panel:?} stays inside the room ({top}..{bottom})"
    );
    for action in ["Delete account", "Cancel"] {
        let area = support::text_area(&test, action);
        assert!(
            area.min_y() >= panel.min_y() && area.max_y() <= panel.max_y(),
            "{action} stays inside the dialog: {area:?} in {panel:?}"
        );
    }
}

#[test]
fn a_dialog_moves_above_the_keyboard() {
    SETUP.with(|cell| cell.set((ThemeMode::Light, 1., false)));
    let size = (390., 844.);
    let mut test = support::runner(dialog_app, size);
    poll(&mut test, 300);
    set_keyboard(&mut test, 330.);
    poll(&mut test, 100);
    let panel = only(&test, AccessibilityRole::AlertDialog);
    let (_, top, _, bottom) = room(size, 330.);
    assert!(
        panel.max_y() <= bottom + 0.5 && panel.min_y() >= top - 0.5,
        "the dialog {panel:?} stays between the status bar and the keyboard"
    );
}

// Toasts.

#[derive(Clone, PartialEq)]
struct ShowsToast;

impl Component for ShowsToast {
    fn render(&self) -> impl IntoElement {
        let toaster = ui::use_toaster();
        use_hook(move || {
            if let Some(toaster) = toaster {
                toaster.show(
                    ui::Toast::new("Suggestion dismissed")
                        .icon(IconName::Check)
                        .action("Undo", || UNDONE.with(|cell| cell.set(true)))
                        .duration(Duration::from_millis(600)),
                );
            }
        });
        rect().expanded()
    }
}

fn toast_app() -> Element {
    screen(ui::ToastHost::new().child(ShowsToast))
}

#[test]
fn a_toast_shows_above_the_safe_area_then_leaves() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        SETUP.with(|cell| cell.set((mode, 1., false)));
        let size = (390., 600.);
        let mut test = support::runner(toast_app, size);
        poll(&mut test, 300);
        let frame = support::Frame::capture(&mut test, &format!("overlay-toast-{mode:?}"));
        let toast = only(&test, AccessibilityRole::Status);
        assert!(
            toast.max_y() <= size.1 - SAFE.bottom - 16. + 0.5,
            "{mode:?}: the toast {toast:?} keeps above the safe area"
        );
        assert!(
            (toast.center().x - size.0 / 2.).abs() <= 1. && toast.height() >= 48.,
            "{mode:?}: the toast {toast:?} is centered and full height"
        );
        let palette = match mode {
            ThemeMode::Light => &ui::Palette::LIGHT,
            ThemeMode::Dark | ThemeMode::System => &ui::Palette::DARK,
        };
        let fill = frame.at_point(toast.min_x() + 6., toast.center().y);
        assert!(
            support::distance(fill, palette.cta) <= 8,
            "{mode:?}: the toast is painted ({fill:?})"
        );
        poll(&mut test, 900);
        assert!(
            support::role_areas(&test, AccessibilityRole::Status).is_empty(),
            "{mode:?}: the toast leaves on its own"
        );
    }
}

#[test]
fn a_toast_moves_above_the_keyboard_and_its_action_dismisses_it() {
    SETUP.with(|cell| cell.set((ThemeMode::Dark, 1., false)));
    UNDONE.with(|cell| cell.set(false));
    let size = (390., 600.);
    let mut test = support::runner(toast_app, size);
    poll(&mut test, 250);
    set_keyboard(&mut test, 260.);
    let toast = only(&test, AccessibilityRole::Status);
    assert!(
        toast.max_y() <= size.1 - 260. - 16. + 0.5,
        "the toast {toast:?} keeps above the keyboard"
    );
    test.click_at(support::text_area(&test, "Undo").center().to_f64());
    // Wait for the exit animation on a condition, not a fixed time: a busy
    // machine runs fewer frames in the same wall-clock span.
    for _ in 0..20 {
        poll(&mut test, 100);
        if support::role_areas(&test, AccessibilityRole::Status).is_empty() {
            break;
        }
    }
    assert!(UNDONE.with(Cell::get), "the action ran");
    assert!(
        support::role_areas(&test, AccessibilityRole::Status).is_empty(),
        "pressing the action dismisses the toast"
    );
}

#[test]
fn a_toast_action_dismisses_it_without_motion() {
    SETUP.with(|cell| cell.set((ThemeMode::Dark, 1., true)));
    UNDONE.with(|cell| cell.set(false));
    let mut test = support::runner(toast_app, (390., 600.));
    poll(&mut test, 100);
    test.click_at(support::text_area(&test, "Undo").center().to_f64());
    poll(&mut test, 100);
    assert!(UNDONE.with(Cell::get), "the action ran");
    assert!(
        support::role_areas(&test, AccessibilityRole::Status).is_empty(),
        "the toast leaves at once"
    );
}

// The phone sheet.

const PHONE: (f32, f32) = (390., 844.);

fn sheet_app() -> Element {
    screen(
        ui::Sheet::new()
            .title("What did you do?")
            .detents(
                vec![
                    ui::Detent::Collapsed(200.),
                    ui::Detent::Half,
                    ui::Detent::Expanded,
                ],
                1,
            )
            .on_dismiss(|| DISMISSED.with(|cell| cell.set(true)))
            .children((1..=30).map(|index| {
                ui::ListRow::new(format!("Row {index}"))
                    .trailing(ui::Trailing::Chevron)
                    .into_element()
            })),
    )
}

/// Heights the sheet rests at in [`PHONE`] with [`SAFE`].
const HALF: f32 = PHONE.1 / 2.;
const EXPANDED: f32 = PHONE.1 - SAFE.top - 8.;

fn sheet_height(test: &TestingRunner) -> f32 {
    only(test, AccessibilityRole::Dialog).height()
}

fn open_sheet(reduced_motion: bool) -> TestingRunner {
    SETUP.with(|cell| cell.set((ThemeMode::Dark, 1., reduced_motion)));
    DISMISSED.with(|cell| cell.set(false));
    let mut test = support::runner(sheet_app, PHONE);
    poll(&mut test, 600);
    test
}

/// Drags from `from` by `dy` in steps; `fling` releases at speed, else the
/// pointer rests before letting go.
fn drag(test: &mut TestingRunner, from: (f32, f32), dy: f32, fling: bool) {
    let (x, y) = (f64::from(from.0), f64::from(from.1));
    test.press_at((x, y));
    test.sync_and_update();
    let steps = 8;
    for step in 1..=steps {
        let to = y + f64::from(dy) * f64::from(step) / f64::from(steps);
        test.move_cursor_to((x, to));
        test.sync_and_update();
    }
    let end = (x, y + f64::from(dy));
    if !fling {
        std::thread::sleep(Duration::from_millis(150));
        test.move_cursor_to(end);
        test.sync_and_update();
    }
    test.release_at(end);
    test.sync_and_update();
}

fn handle(test: &TestingRunner) -> (f32, f32) {
    let panel = only(test, AccessibilityRole::Dialog);
    (panel.center().x, panel.min_y() + 10.)
}

#[test]
fn the_sheet_opens_at_its_initial_detent_and_snaps_between_detents() {
    let mut test = open_sheet(false);
    support::Frame::capture(&mut test, "overlay-sheet-half");
    assert!((sheet_height(&test) - HALF).abs() <= 1., "opens at half");
    let from = handle(&test);
    drag(&mut test, from, -300., false);
    poll(&mut test, 400);
    assert!(
        (sheet_height(&test) - EXPANDED).abs() <= 1.,
        "a drag past the middle settles expanded, got {}",
        sheet_height(&test)
    );
    let from = handle(&test);
    drag(&mut test, from, 120., true);
    poll(&mut test, 400);
    assert!(
        (sheet_height(&test) - HALF).abs() <= 1.,
        "a fling down drops one detent, got {}",
        sheet_height(&test)
    );
}

#[test]
fn pulling_past_the_top_stretches_with_resistance() {
    let mut test = open_sheet(false);
    let from = handle(&test);
    drag(&mut test, from, -400., false);
    poll(&mut test, 400);
    let (x, y) = handle(&test);
    test.press_at((f64::from(x), f64::from(y)));
    for step in 1..=10 {
        test.move_cursor_to((
            f64::from(x),
            30.0f64.mul_add(-f64::from(step), f64::from(y)),
        ));
        test.sync_and_update();
    }
    let stretched = sheet_height(&test);
    assert!(
        stretched > EXPANDED + 1. && stretched < EXPANDED + 121.,
        "a 300 px pull past the top stretches less than 120 px: {stretched}"
    );
    test.release_at((f64::from(x), f64::from(y) - 300.));
    poll(&mut test, 400);
    assert!((sheet_height(&test) - EXPANDED).abs() <= 1., "springs back");
}

#[test]
fn dragging_down_past_the_lowest_detent_dismisses() {
    let mut test = open_sheet(false);
    let from = handle(&test);
    drag(&mut test, from, 380., false);
    poll(&mut test, 400);
    assert!(DISMISSED.with(Cell::get), "the sheet was dismissed");
}

#[test]
fn the_body_moves_the_sheet_until_it_is_expanded_then_scrolls() {
    let mut test = open_sheet(false);
    let row = support::text_area(&test, "Row 2").center();
    drag(&mut test, (row.x, row.y), -300., false);
    poll(&mut test, 400);
    assert!(
        (sheet_height(&test) - EXPANDED).abs() <= 1.,
        "a drag on the body of a half sheet expands it"
    );
    let row = support::text_area(&test, "Row 6").center();
    drag(&mut test, (row.x, row.y), -200., false);
    poll(&mut test, 400);
    assert!(
        (sheet_height(&test) - EXPANDED).abs() <= 1.,
        "once expanded the body scrolls instead"
    );
}

#[test]
fn the_scrim_and_escape_dismiss_the_sheet() {
    let mut test = open_sheet(false);
    test.click_at((195., 100.));
    poll(&mut test, 400);
    assert!(DISMISSED.with(Cell::get), "a press on the scrim dismisses");

    let mut test = open_sheet(false);
    test.press_key(Key::Named(NamedKey::Escape));
    poll(&mut test, 400);
    assert!(DISMISSED.with(Cell::get), "Escape dismisses");
}

/// A sheet with a dialog over it, both tracked at the root.
fn stacked_app() -> Element {
    let _overlays = ui::use_provide_overlays();
    let mut dialog = use_state(|| true);
    let sheet = ui::Sheet::new()
        .title("Link an address")
        .on_dismiss(|| DISMISSED.with(|cell| cell.set(true)))
        .child(ui::ListRow::new("ana@example.com"));
    let over = dialog().then(|| {
        ui::Dialog::new("Confirm it is you", "A code goes to your address.", "Send")
            .on_confirm(|| {})
            .cancel("Cancel", move || {
                DIALOG_CLOSED.with(|cell| cell.set(true));
                dialog.set(false);
            })
            .into_element()
    });
    screen(rect().expanded().child(sheet).maybe_child(over))
}

#[test]
fn escape_closes_only_the_innermost_overlay() {
    SETUP.with(|cell| cell.set((ThemeMode::Dark, 1., true)));
    DISMISSED.with(|cell| cell.set(false));
    DIALOG_CLOSED.with(|cell| cell.set(false));
    let mut test = support::runner(stacked_app, PHONE);
    poll(&mut test, 400);
    test.press_key(Key::Named(NamedKey::Escape));
    poll(&mut test, 400);
    assert!(DIALOG_CLOSED.with(Cell::get), "the dialog on top closes");
    assert!(
        !DISMISSED.with(Cell::get),
        "the sheet under it keeps what was typed"
    );
    test.press_key(Key::Named(NamedKey::Escape));
    poll(&mut test, 400);
    assert!(DISMISSED.with(Cell::get), "then the sheet");
}

#[test]
fn reduced_motion_settles_without_sliding() {
    SETUP.with(|cell| cell.set((ThemeMode::Dark, 1., true)));
    let mut test = support::runner(sheet_app, PHONE);
    test.sync_and_update();
    test.sync_and_update();
    assert!(
        (sheet_height(&test) - HALF).abs() <= 1.,
        "opens in place, got {}",
        sheet_height(&test)
    );
}

#[test]
fn the_sheet_rises_above_the_keyboard() {
    let mut test = open_sheet(false);
    set_keyboard(&mut test, 300.);
    let panel = only(&test, AccessibilityRole::Dialog);
    assert!(
        panel.max_y() <= PHONE.1 - 300. + 0.5,
        "the sheet {panel:?} sits on the keyboard"
    );
}
