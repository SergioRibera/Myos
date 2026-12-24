//! What every screen reaches: the use cases, the device services, the
//! navigation and the data revision screens re-read on.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use freya::prelude::*;
use myos_app::HttpBackend;
use myos_app::links::{LinkKind, PublicLinks};
use myos_app::state::Screen;
use myos_uikit::Environment;

use crate::nav::Nav;
use crate::platform::{Haptic, UiPlatform};

/// The use cases the screens run on.
pub type Core = myos_app::App<HttpBackend>;

/// Events the shell feeds the screens from istmo.
#[derive(Debug, Default)]
pub struct Feeds {
    /// System appearance, text scale, motion, contrast, insets, pointer.
    pub environment: Option<flume::Receiver<Environment>>,
    /// Links the app was opened with, routed.
    pub links: Option<flume::Receiver<(LinkKind, String)>>,
    /// The system back (Android back button and gesture).
    pub back: Option<flume::Receiver<()>>,
    /// Pushed notifications tapped (where they lead).
    pub destinations: Option<flume::Receiver<myos_api::push::PushDestination>>,
    /// The app's own notifications tapped (where they lead).
    pub reminders: Option<flume::Receiver<myos_app::platform::LocalDestination>>,
    /// Pushed messages that arrived while the app was on screen.
    pub notices: Option<flume::Receiver<PushNotice>>,
}

/// A pushed message shown inside the app (it arrived while the app was on
/// screen, so the notification shade does not keep it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushNotice {
    /// Its title, in the language the server wrote it.
    pub title: String,
    /// Its body.
    pub body: Option<String>,
    /// Where it leads.
    pub destination: Option<myos_api::push::PushDestination>,
}

/// Everything the shell hands the screens.
pub struct ShellInit {
    /// The use cases.
    pub core: Core,
    /// Device services.
    pub platform: Rc<dyn UiPlatform>,
    /// Share and invitation links are built on this base.
    pub links: PublicLinks,
    /// The environment at start.
    pub environment: Environment,
    /// Event feeds, taken once by the root.
    pub feeds: Feeds,
    /// Where to open; `None` restores the saved navigation.
    pub start: Option<Nav>,
}

/// The shell's handles, shared by every screen (a root context).
#[derive(Clone)]
pub struct Shell(Rc<ShellParts>);

struct ShellParts {
    core: Core,
    haptics: std::cell::Cell<Option<bool>>,
    platform: Rc<dyn UiPlatform>,
    links: PublicLinks,
    environment: Environment,
    feeds: RefCell<Feeds>,
    start: Option<Nav>,
    kept: RefCell<HashMap<TypeId, Kept>>,
}

/// A read kept for the next time its screen opens.
struct Kept {
    /// The data it was read from ([`Core::changes`]) and the day.
    from: (u64, jiff::civil::Date),
    value: Box<dyn Any>,
}

impl PartialEq for Shell {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl From<ShellInit> for Shell {
    fn from(init: ShellInit) -> Self {
        Self(Rc::new(ShellParts {
            core: init.core,
            haptics: std::cell::Cell::new(None),
            platform: init.platform,
            links: init.links,
            environment: init.environment,
            feeds: RefCell::new(init.feeds),
            start: init.start,
            kept: RefCell::default(),
        }))
    }
}

impl Shell {
    /// The use cases.
    #[must_use]
    pub fn core(&self) -> &Core {
        &self.0.core
    }

    /// Device services.
    #[must_use]
    pub fn platform(&self) -> &dyn UiPlatform {
        self.0.platform.as_ref()
    }

    /// The public base of share and invitation links.
    #[must_use]
    pub fn links(&self) -> &PublicLinks {
        &self.0.links
    }

    /// The environment at start.
    #[must_use]
    pub fn environment(&self) -> Environment {
        self.0.environment
    }

    /// Where to open: the given navigation, else the saved one.
    #[must_use]
    pub fn start(&self) -> Nav {
        self.0.start.clone().unwrap_or_else(|| {
            self.platform()
                .saved_navigation()
                .map(|text| Nav::decode(&text))
                .unwrap_or_default()
        })
    }

    /// Take the feeds (once).
    #[must_use]
    pub fn take_feeds(&self) -> Feeds {
        std::mem::take(&mut *self.0.feeds.borrow_mut())
    }

    /// What `read` answers, read again only once local data or the day
    /// changed. A failure is not kept: opening the screen again retries.
    fn keep<T, F>(&self, read: F) -> Screen<T>
    where
        T: Clone + 'static,
        F: Fn(&Core) -> Screen<T> + 'static,
    {
        const {
            assert!(
                size_of::<F>() == 0,
                "a kept read depends on nothing but the use cases"
            );
        }
        let key = TypeId::of::<F>();
        // Before reading: a change that lands meanwhile reads again.
        let from = (self.core().changes().get(), self.core().today());
        let known = self
            .0
            .kept
            .borrow()
            .get(&key)
            .filter(|kept| kept.from == from)
            .and_then(|kept| kept.value.downcast_ref::<Screen<T>>().cloned());
        if let Some(known) = known {
            return known;
        }
        let value = read(self.core());
        let mut kept = self.0.kept.borrow_mut();
        if matches!(value, Screen::Failed(_)) {
            kept.remove(&key);
        } else {
            let value = Box::new(value.clone());
            kept.insert(key, Kept { from, value });
        }
        value
    }

    /// Play `feedback`, unless vibration is off on this device.
    pub fn haptic(&self, feedback: Haptic) {
        if self.haptics_on() {
            self.platform().haptic(feedback);
        }
    }

    /// Whether vibration is on on this device (read once, then kept).
    #[must_use]
    pub fn haptics_on(&self) -> bool {
        if let Some(on) = self.0.haptics.get() {
            return on;
        }
        let on = self
            .core()
            .settings()
            .toggle(myos_app::settings::DeviceToggle::Haptics)
            .unwrap_or(true);
        self.0.haptics.set(Some(on));
        on
    }

    /// Turn vibration on or off on this device.
    pub fn set_haptics(&self, on: bool) -> Result<(), myos_app::AppError> {
        self.core()
            .settings()
            .set_toggle(myos_app::settings::DeviceToggle::Haptics, on)?;
        self.0.haptics.set(Some(on));
        Ok(())
    }
}

/// The shell's handles. Not a hook: callable from builder helpers.
///
/// # Panics
///
/// Outside a window whose root provides a [`Shell`].
#[must_use]
pub fn use_shell() -> Shell {
    try_consume_context::<Shell>().expect("invariant: the window root provides the shell")
}

/// Bumped every time local data changes: screens read in a memo that
/// reads it.
#[derive(Clone, Copy, PartialEq)]
pub struct Revision(pub State<u64>);

/// The data revision.
///
/// # Panics
///
/// Outside a [`crate::Root`].
#[must_use]
pub fn use_revision() -> State<u64> {
    try_consume_context::<Revision>()
        .expect("invariant: the window root provides the revision")
        .0
}

/// The navigation.
#[derive(Clone, Copy, PartialEq)]
pub struct Navigation(pub State<Nav>);

/// The navigation state.
///
/// # Panics
///
/// Outside a [`crate::Root`].
#[must_use]
pub fn use_nav() -> State<Nav> {
    try_consume_context::<Navigation>()
        .expect("invariant: the window root provides the navigation")
        .0
}

/// Read `read` from the use cases now and again whenever local data
/// changes.
pub fn use_data<T: PartialEq + 'static>(mut read: impl FnMut(&Core) -> T + 'static) -> Memo<T> {
    let shell = use_shell();
    let revision = use_revision();
    use_memo(move || {
        let _seen = *revision.read();
        read(shell.core())
    })
}

/// [`use_data`] for what a tab shows, kept while the user goes to another
/// tab and back.
///
/// Nothing is read again until local data or the day changes, so `read`
/// must depend on nothing else: neither the time of day nor anything
/// outside the database and the settings.
pub fn use_kept<T, F>(read: F) -> Memo<Screen<T>>
where
    T: Clone + PartialEq + 'static,
    F: Fn(&Core) -> Screen<T> + Copy + 'static,
{
    let shell = use_shell();
    use_data(move |_| shell.keep(read))
}

/// Follow a use-case observable: its value now, and again whenever it
/// changes (made once per component).
pub fn use_observable<T: Clone + PartialEq + 'static>(
    make: impl FnOnce() -> myos_app::observe::Observable<T>,
) -> (myos_app::observe::Observable<T>, State<T>) {
    use_hook(move || {
        let observable = make();
        let mut subscription = observable.subscribe();
        let mut state = State::create(observable.get());
        spawn(async move {
            while let Some(value) = subscription.next().await {
                if *state.peek() != value {
                    state.set(value);
                }
            }
        });
        (observable, state)
    })
}

/// Today on the user's clock. Not a hook.
#[must_use]
pub fn today() -> jiff::civil::Date {
    use_shell().core().today()
}
