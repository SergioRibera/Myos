//! The root of every window: environment, theme, data revision and
//! navigation providers, the feeds from the shell, back handling, and the
//! choice between onboarding and the app.

use freya::prelude::*;
use myos_core::profile::Theme;
use myos_uikit::{self as ui, ThemeMode};

use crate::context::{Navigation, Revision, use_shell};
use crate::nav::{Nav, Route, Section, Sheet, Tab};
use crate::screens;
use crate::shortcuts::{Place, Shortcut};

/// The app: the window's root component.
#[derive(Clone, PartialEq, Default)]
pub struct Root;

const fn theme_mode(theme: Theme) -> ThemeMode {
    match theme {
        Theme::System => ThemeMode::System,
        Theme::Light => ThemeMode::Light,
        Theme::Dark => ThemeMode::Dark,
    }
}

/// Run `apply` with every value `feed` delivers, on the UI executor.
fn follow<T: 'static>(feed: Option<flume::Receiver<T>>, mut apply: impl FnMut(T) + 'static) {
    if let Some(feed) = feed {
        spawn(async move {
            while let Ok(value) = feed.recv_async().await {
                apply(value);
            }
        });
    }
}

impl Component for Root {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut environment = ui::use_provide_environment(shell.environment());
        let mut mode = ui::use_provide_theme_mode(ThemeMode::System);
        let mut revision = use_provide_context(|| Revision(State::create(0_u64))).0;
        let mut nav = use_provide_context(|| Navigation(State::create(shell.start()))).0;
        let mut language = use_state(|| istmo_i18n::I18n::global().generation());

        use_hook({
            let shell = shell.clone();
            move || {
                let feeds = shell.take_feeds();
                // The feed knows the device, not the user's density.
                follow(feeds.environment, move |value| {
                    let density = environment.peek().density;
                    environment.set(ui::Environment { density, ..value });
                });
                follow(feeds.links, move |(kind, token)| {
                    nav.write().open_link(kind, token);
                });
                let back_shell = shell.clone();
                follow(feeds.back, move |()| go_back(&back_shell, nav));
                let mut changes = shell.core().changes().subscribe();
                spawn(async move {
                    while let Some(version) = changes.next().await {
                        revision.set(version);
                    }
                });
                let languages = istmo_i18n::I18n::global().changes();
                let (tell, told) = flume::bounded::<u64>(1);
                let spawned = std::thread::Builder::new()
                    .name("myos-ui-language".into())
                    .spawn(move || {
                        loop {
                            let generation = languages.recv();
                            if tell.send(generation).is_err() {
                                return;
                            }
                        }
                    });
                if let Err(err) = spawned {
                    log::warn!("the interface does not follow language changes: {err}");
                }
                follow(Some(told), move |generation| language.set(generation));
            }
        });

        // The user's appearance setting.
        let theme = crate::context::use_data(|core| {
            core.settings()
                .view()
                .data()
                .map_or(Theme::System, |view| view.preferences.theme)
        });
        let wanted = theme_mode(theme());
        if *mode.peek() != wanted {
            mode.set(wanted);
        }

        // "Densidad del panel", kept on this device.
        let density = crate::context::use_data(|core| {
            match core.settings().panel_density().unwrap_or_default() {
                myos_app::settings::PanelDensity::Comfortable => ui::Density::Comfortable,
                myos_app::settings::PanelDensity::Compact => ui::Density::Compact,
            }
        });
        if environment.peek().density != density() {
            environment.write().density = density();
        }

        // The language the user chose (synced in the preferences) over the
        // system's. "Follow the system" is applied where it is chosen.
        let locale = crate::context::use_data(|core| {
            core.settings()
                .view()
                .data()
                .and_then(|view| view.preferences.locale.clone())
        });
        use_side_effect(move || {
            let Some(tag) = locale.read().clone() else {
                return;
            };
            let i18n = istmo_i18n::I18n::global();
            let chosen = i18n.chosen_language().map(|language| language.to_string());
            if chosen.as_deref() != Some(tag.as_str())
                && let Ok(language) = tag.parse::<istmo_i18n::Language>()
            {
                i18n.set_language(Some(language));
            }
        });

        // Back goes to the app while it has somewhere to go; the navigation
        // is kept for the next start.
        use_side_effect({
            let shell = shell.clone();
            move || {
                let nav = nav.read();
                shell.platform().set_back_enabled(nav.can_go_back());
                shell.platform().save_navigation(&nav.encode());
            }
        });

        let onboarding = crate::context::use_data(|core| {
            core.settings().onboarding().map_or(None, |view| view.next)
        });

        // A step after the welcome takes Escape for its own back.
        let steps_take_escape =
            onboarding().is_some_and(|step| step != myos_app::settings::OnboardingStep::Welcome);
        let body = match onboarding() {
            Some(step) => screens::onboarding::Onboarding::new(step).into_element(),
            None => Main.into_element(),
        };
        let key_shell = shell;
        rect()
            .expanded()
            .key(*language.read())
            .on_global_key_down(move |event: Event<KeyboardEventData>| {
                let escape_taken = steps_take_escape && event.key == Key::Named(NamedKey::Escape);
                if !escape_taken
                    && matches!(
                        event.key,
                        Key::Named(NamedKey::Escape | NamedKey::BrowserBack | NamedKey::GoBack)
                    )
                {
                    go_back(&key_shell, nav);
                }
            })
            .child(body)
    }
}

/// Back: close the sheet or pop the stack; with nowhere to go, the system's
/// own back.
fn go_back(shell: &crate::context::Shell, mut nav: State<Nav>) {
    if !nav.write().back() {
        shell.platform().default_back();
    }
}

/// The app after onboarding: the shell's navigation and the current screen.
#[derive(Clone, PartialEq)]
struct Main;

impl Component for Main {
    fn render(&self) -> impl IntoElement {
        let mut nav = crate::context::use_nav();
        let typing = ui::use_text_entry();
        let keys = ui::use_environment().shortcut_keys;
        let current = nav.read().clone();
        let tab = current.tab();
        let top = current.top().cloned();
        let screen = match &top {
            Some(route) => screens::route(route),
            None => screens::tab_root(tab),
        };
        let sheet = current.sheet().map(screens::sheet);
        let mode =
            crate::context::use_data(|core| core.settings().panel_mode().unwrap_or_default());
        if mode() == myos_app::settings::PanelMode::Professional
            && !top.as_ref().is_some_and(Route::immersive)
        {
            return ui::Screen::new()
                .child(screens::pro::ProPanel)
                .maybe_child(sheet)
                .into_element();
        }
        if top.as_ref().is_some_and(Route::immersive) {
            return ui::Screen::new()
                .child(ui::ToastHost::default().child(screen))
                .maybe_child(sheet)
                .into_element();
        }
        // The rail and the sidebar also reach the routines (DB2); on phones
        // they live under Yo.
        let in_routines = tab == Tab::Me && current.stack().first() == Some(&Route::Routines);
        let in_plan = tab == Tab::Me && current.stack().first() == Some(&Route::Plan);
        let in_diet = tab == Tab::Me && matches!(current.stack().first(), Some(Route::Diet(_)));
        let settings = (tab == Tab::Me)
            .then(|| current.stack().first())
            .flatten()
            .and_then(|route| match route {
                Route::Settings(_) => Some(match current.top() {
                    Some(Route::Settings(section)) => *section,
                    _ => None,
                }),
                _ => None,
            });
        let in_professionals = settings == Some(Some(Section::Professionals));
        let in_settings = settings.is_some() && !in_professionals;
        let destinations = Place::ALL
            .into_iter()
            .map(|place| {
                let active = match place {
                    Place::Routines => in_routines,
                    Place::Diet => in_diet,
                    Place::Plan => in_plan,
                    Place::Professionals => in_professionals,
                    Place::Settings => in_settings,
                    Place::Me => {
                        tab == Tab::Me && !(in_routines || in_plan || in_diet || settings.is_some())
                    }
                    Place::Today | Place::Map | Place::Progress => place.tab() == Some(tab),
                };
                let destination =
                    ui::Destination::new(place.icon(), crate::CATALOG.text(place.label_id()))
                        .active(active)
                        .on_press(move || place.open(&mut nav.write()));
                if place.tab().is_some() {
                    destination.in_tab_bar()
                } else {
                    destination
                }
            })
            .collect::<Vec<_>>();
        rect()
            .expanded()
            .on_global_key_down(move |event: Event<KeyboardEventData>| {
                if typing.typing() {
                    return;
                }
                let Some(shortcut) = Shortcut::of(&event.key, event.modifiers, keys) else {
                    return;
                };
                {
                    let current = nav.peek();
                    // A sheet, a question or a full-window screen keeps its
                    // keys.
                    if current.sheet().is_some()
                        || current.confirm_discard()
                        || current.confirm_meal_discard()
                        || current.top().is_some_and(Route::immersive)
                    {
                        return;
                    }
                }
                let mut nav = nav.write();
                match shortcut {
                    Shortcut::Go(place) => place.open(&mut nav),
                    Shortcut::Register => nav.open(Sheet::Register),
                    Shortcut::Search => nav.open(Sheet::Search),
                    Shortcut::Settings => nav.open_settings(None),
                }
            })
            .child(
                ui::AppShell::new(destinations, ui::ToastHost::default().child(screen))
                    .center_action(crate::CATALOG.text("nav-register"), move || {
                        nav.write().open(Sheet::Register);
                    })
                    .context(crate::CATALOG.text("nav-context"))
                    .footer(
                        rect()
                            .width(Size::fill())
                            .spacing(ui::Space::SM)
                            .child(SyncFooter)
                            .child(screens::pro::ModeSwitch(
                                myos_app::settings::PanelMode::Professional,
                            )),
                    ),
            )
            .maybe_child(sheet)
            .into_element()
    }
}

/// The sidebar footer: where sync stands.
#[derive(Clone, PartialEq)]
struct SyncFooter;

impl Component for SyncFooter {
    fn render(&self) -> impl IntoElement {
        use crate::messages::MessageId as _;
        use myos_app::SyncPhase;
        let shell = use_shell();
        let core = shell.core().clone();
        let (_, sync) = crate::context::use_observable(move || core.sync_status());
        let phase = sync.read().phase.clone();
        let status = match phase {
            SyncPhase::Idle => ui::SyncStatus::UpToDate,
            SyncPhase::Syncing => ui::SyncStatus::Syncing { progress: 0.5 },
            SyncPhase::Offline | SyncPhase::NotSignedIn => ui::SyncStatus::Offline,
            SyncPhase::Failing { .. } | SyncPhase::UpdateRequired | SyncPhase::SignInRequired => {
                ui::SyncStatus::Error
            }
        };
        let retry = shell;
        ui::SyncBanner::new(status, crate::CATALOG.text(phase.message_id()))
            .on_retry(move || retry.core().sync_now())
    }
}
