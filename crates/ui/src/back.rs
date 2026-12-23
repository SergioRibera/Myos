//! Places that keep their own position outside the navigation.
//!
//! The professional panel's page and an onboarding step: the system back
//! and Escape reach the innermost one that wants it before the
//! navigation, after the open overlays ([`myos_uikit::Overlays`]).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use freya::prelude::*;

type Handler = Rc<RefCell<Box<dyn FnMut() -> bool>>>;

/// The back handlers mounted in a window, innermost last. Provided by the
/// root.
#[derive(Clone)]
pub struct BackHandlers {
    entries: Rc<RefCell<Vec<(u64, Handler)>>>,
    next: Rc<Cell<u64>>,
    mounted: State<usize>,
}

impl PartialEq for BackHandlers {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.entries, &other.entries)
    }
}

impl BackHandlers {
    /// Offer the back to the handlers, innermost first; `true` when one
    /// took it.
    #[must_use]
    pub fn handle(&self) -> bool {
        // Cloned out first: a handler may mount or unmount handlers.
        let handlers: Vec<Handler> = self
            .entries
            .borrow()
            .iter()
            .map(|(_, handler)| Rc::clone(handler))
            .collect();
        handlers
            .iter()
            .rev()
            .any(|handler| (handler.borrow_mut())())
    }

    /// How many handlers are mounted (reactive): with any, the system back
    /// has to reach the app.
    #[must_use]
    pub fn mounted(&self) -> usize {
        *self.mounted.read()
    }
}

/// Track back handlers under this component (the root).
#[must_use]
pub fn use_provide_back() -> BackHandlers {
    use_provide_context(|| BackHandlers {
        entries: Rc::default(),
        next: Rc::default(),
        mounted: State::create(0),
    })
}

/// While this component is mounted, offer it the back first: `handler`
/// returns whether it went somewhere (`false` lets the navigation have
/// it). The latest closure of each render is the one called.
pub fn use_back(handler: impl FnMut() -> bool + 'static) {
    let handlers = try_consume_context::<BackHandlers>();
    let (id, slot) = use_hook({
        let handlers = handlers.clone();
        move || {
            let slot: Handler = Rc::new(RefCell::new(Box::new(|| false)));
            let id = handlers.map(|mut handlers| {
                let id = handlers.next.get();
                handlers.next.set(id + 1);
                handlers.entries.borrow_mut().push((id, Rc::clone(&slot)));
                let count = handlers.entries.borrow().len();
                handlers.mounted.set(count);
                id
            });
            (id, slot)
        }
    });
    *slot.borrow_mut() = Box::new(handler);
    use_drop(move || {
        if let (Some(mut handlers), Some(id)) = (handlers, id) {
            handlers
                .entries
                .borrow_mut()
                .retain(|(entry, _)| *entry != id);
            let count = handlers.entries.borrow().len();
            handlers.mounted.set(count);
        }
    });
}
