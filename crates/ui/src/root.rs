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

/// Open where a pushed notification leads: the client side's screens in
/// the personal panel, a client's card in the professional panel.
pub(crate) fn open_destination(
    shell: &crate::context::Shell,
    mut nav: State<Nav>,
    destination: myos_api::push::PushDestination,
) {
    use myos_api::push::PushDestination;
    use myos_app::settings::PanelMode;
    let mode = match destination {
        PushDestination::Client(_) => PanelMode::Professional,
        PushDestination::Professionals
        | PushDestination::Report(_)
        | PushDestination::AccountDeletion
        | PushDestination::AccountSecurity => PanelMode::Personal,
    };
    show_panel(shell, mode);
    let mut nav = nav.write();
    match destination {
        PushDestination::Professionals => nav.open_settings(Some(Section::Professionals)),
        PushDestination::Report(id) => {
            nav.open_settings(Some(Section::Professionals));
            nav.push(Route::Report(id));
        }
        PushDestination::Client(client) => nav.open_pro_client(client),
        PushDestination::AccountDeletion => nav.open_settings(Some(Section::DeleteAccount)),
        PushDestination::AccountSecurity => nav.open_settings(Some(Section::Account)),
    }
}

/// Show the `mode` side of the app.
fn show_panel(shell: &crate::context::Shell, mode: myos_app::settings::PanelMode) {
    let settings = shell.core().settings();
    if settings.panel_mode().unwrap_or_default() != mode
        && let Err(err) = settings.set_panel_mode(mode)
    {
        log::warn!("the panel mode was not changed: {err}");
    }
}

/// Open where one of the app's own notifications leads.
fn open_reminder(
    shell: &crate::context::Shell,
    mut nav: State<Nav>,
    destination: myos_app::platform::LocalDestination,
) {
    use myos_app::platform::LocalDestination;
    show_panel(shell, myos_app::settings::PanelMode::Personal);
    let mut nav = nav.write();
    match destination {
        LocalDestination::CheckIn => nav.open(Sheet::CheckIn(shell.core().today())),
        LocalDestination::Summary { session, day } => nav.push(Route::Summary(session, day)),
    }
}

/// Shows the pushed message that arrived while the app was on screen, in
/// the nearest toast host, with "Ver" when it leads somewhere.
#[derive(Clone, PartialEq)]
pub(crate) struct NoticeToast;

impl Component for NoticeToast {
    fn render(&self) -> impl IntoElement {
        let shell = use_shell();
        let mut nav = crate::context::use_nav();
        let toaster = ui::use_toaster();
        use_side_effect(move || {
            if nav.read().notice().is_none() {
                return;
            }
            let Some(notice) = nav.write().take_notice() else {
                return;
            };
            let Some(toaster) = toaster else {
                return;
            };
            let message = match &notice.body {
                Some(body) => format!("{} · {body}", notice.title),
                None => notice.title.clone(),
            };
            let toast = ui::Toast::new(message).icon(ui::IconName::Bell);
            let toast = match notice.destination {
                Some(destination) => {
                    let shell = shell.clone();
                    toast.action(crate::screens::common::t("action-see"), move || {
                        // After the toast has left: the screen it lives on
                        // may change.
                        let shell = shell.clone();
                        spawn(async move { open_destination(&shell, nav, destination) });
                    })
                }
                None => toast,
            };
            toaster.show(toast);
        });
        rect()
            .position(Position::new_absolute())
            .width(Size::px(0.))
            .height(Size::px(0.))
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
        let overlays = ui::use_provide_overlays();
        let handlers = crate::back::use_provide_back();

        use_hook({
            let shell = shell.clone();
            let overlays = overlays.clone();
            let handlers = handlers.clone();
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
                let back_overlays = overlays.clone();
                let back_handlers = handlers.clone();
                follow(feeds.back, move |()| {
                    go_back(
                        &back_shell,
                        nav,
                        &back_overlays,
                        &back_handlers,
                        BackFrom::System,
                    );
                });
                let tap_shell = shell.clone();
                follow(feeds.destinations, move |destination| {
                    open_destination(&tap_shell, nav, destination);
                });
                let reminder_shell = shell.clone();
                follow(feeds.reminders, move |destination| {
                    open_reminder(&reminder_shell, nav, destination);
                });
                follow(feeds.notices, move |notice| nav.write().show_notice(notice));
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
            shell.platform().remember_theme(wanted);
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

        // Back goes to the app while it has somewhere to go (an overlay, a
        // place of its own, the navigation); the navigation is kept for the
        // next start.
        use_side_effect({
            let shell = shell.clone();
            let overlays = overlays.clone();
            let handlers = handlers.clone();
            move || {
                let nav = nav.read();
                shell.platform().set_back_enabled(
                    nav.can_go_back() || overlays.open() > 0 || handlers.mounted() > 0,
                );
                shell.platform().save_navigation(&nav.encode());
            }
        });

        let onboarding = crate::context::use_data(|core| {
            core.settings().onboarding().map_or(None, |view| view.next)
        });
        let database_open = crate::context::use_data(crate::context::Core::database_open);

        let body = match onboarding() {
            _ if !database_open() => DatabaseLocked.into_element(),
            // The sign-in sheet opens over onboarding too (connecting a
            // service needs the account); other sheets wait for the app.
            Some(step) => {
                let signing_in = nav.read().sheet() == Some(&Sheet::SignIn);
                rect()
                    .expanded()
                    .child(
                        ui::ToastHost::default().child(screens::onboarding::Onboarding::new(step)),
                    )
                    .maybe_child(signing_in.then(|| screens::sheet(&Sheet::SignIn)))
                    .into_element()
            }
            None => Main.into_element(),
        };
        let key_shell = shell;
        rect()
            .expanded()
            .key(*language.read())
            .on_global_key_down(move |event: Event<KeyboardEventData>| {
                let from = match event.key {
                    Key::Named(NamedKey::Escape) => BackFrom::Escape,
                    Key::Named(NamedKey::BrowserBack | NamedKey::GoBack) => BackFrom::System,
                    _ => return,
                };
                go_back(&key_shell, nav, &overlays, &handlers, from);
            })
            .child(ui::TabStops)
            .child(body)
    }
}

/// The database did not open (its key's store was locked or unreachable):
/// nothing was discarded, and the open is retried on request.
#[derive(Clone, PartialEq)]
struct DatabaseLocked;

impl Component for DatabaseLocked {
    fn render(&self) -> impl IntoElement {
        use crate::screens::common::t;
        let shell = use_shell();
        let mut retrying = use_state(|| false);
        let mut failed = use_state(|| false);
        let body = if *failed.read() {
            t("database-locked-still")
        } else {
            t("database-locked-body")
        };
        let retry = move || {
            if *retrying.peek() {
                return;
            }
            retrying.set(true);
            let core = shell.core().clone();
            let (done, result) = flume::bounded(1);
            let spawned = std::thread::Builder::new()
                .name("myos-reopen".into())
                .spawn(move || {
                    let _gone = done.send(core.reopen_database().is_ok());
                });
            if let Err(err) = spawned {
                log::warn!("cannot retry opening the database: {err}");
                retrying.set(false);
                failed.set(true);
                return;
            }
            spawn(async move {
                let opened = result.recv_async().await.unwrap_or(false);
                retrying.set(false);
                failed.set(!opened);
            });
        };
        // Centered in the window: the message is short enough to fit at
        // any text size.
        ui::Screen::new().child(
            rect().expanded().padding(ui::Space::XL).center().child(
                rect().width(Size::fill()).max_width(Size::px(560.)).child(
                    ui::ErrorState::new(t("error-database-unavailable"), body)
                        .retry(t("action-retry"), retry),
                ),
            ),
        )
    }
}

/// What asked to go back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BackFrom {
    /// The system back (Android button or gesture, a back key).
    System,
    /// Escape: an open overlay handles it itself.
    Escape,
}

/// Back, innermost first: an open overlay (closed by the system back;
/// Escape is its own), a place of its own (the professional panel's page,
/// an onboarding step), the navigation (sheet, then stack); with nowhere
/// to go, the system's own back.
fn go_back(
    shell: &crate::context::Shell,
    mut nav: State<Nav>,
    overlays: &ui::Overlays,
    handlers: &crate::back::BackHandlers,
    from: BackFrom,
) {
    if overlays.is_open() {
        if from == BackFrom::System {
            overlays.dismiss_top();
        }
        return;
    }
    if handlers.handle() {
        return;
    }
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
                .child(ui::ToastHost::default().child(screen).child(NoticeToast))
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
                ui::AppShell::new(
                    destinations,
                    ui::ToastHost::default().child(screen).child(NoticeToast),
                )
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
            SyncPhase::Syncing => ui::SyncStatus::Syncing { progress: None },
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
