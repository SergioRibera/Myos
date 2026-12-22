//! Observable state: a value with a version, and subscriptions that learn
//! when it changes.
//!
//! A screen keeps a [`Subscription`] and re-renders when it reports a new
//! value. Waiting works on any executor ([`Subscription::next`]) or on a
//! plain thread ([`Subscription::wait`]); nothing here spawns.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// A shared value; every change bumps its version and wakes the
/// subscribers. Cloning shares the same value.
#[derive(Debug)]
pub struct Observable<T> {
    shared: Arc<Shared<T>>,
}

impl<T> Clone for Observable<T> {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
        }
    }
}

#[derive(Debug)]
struct Shared<T> {
    state: Mutex<Versioned<T>>,
    watchers: Mutex<Vec<flume::Sender<()>>>,
}

#[derive(Debug)]
struct Versioned<T> {
    version: u64,
    value: T,
}

impl<T: Default> Default for Observable<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> Observable<T> {
    /// A value at version 0.
    #[must_use]
    pub fn new(value: T) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(Versioned { version: 0, value }),
                watchers: Mutex::new(Vec::new()),
            }),
        }
    }

    /// Current version; grows by one on every change.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.lock().version
    }

    /// Replace the value and wake the subscribers.
    pub fn set(&self, value: T) {
        self.update(|slot| *slot = value);
    }

    /// Change the value in place and wake the subscribers.
    pub fn update(&self, change: impl FnOnce(&mut T)) {
        {
            let mut state = self.lock();
            change(&mut state.value);
            state.version = state.version.wrapping_add(1);
        }
        self.wake();
    }

    /// Read the value without cloning it.
    pub fn with<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        read(&self.lock().value)
    }

    /// Subscribe from the current version on: the first change after this
    /// call is reported.
    #[must_use]
    pub fn subscribe(&self) -> Subscription<T> {
        let (wake, woken) = flume::bounded(1);
        self.shared
            .watchers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(wake);
        Subscription {
            source: self.clone(),
            seen: self.version(),
            woken,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Versioned<T>> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn wake(&self) {
        let mut watchers = self
            .shared
            .watchers
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // A full slot already wakes its subscriber; a closed one is gone.
        watchers.retain(|wake| {
            !matches!(
                wake.try_send(()),
                Err(flume::TrySendError::Disconnected(()))
            )
        });
    }
}

impl<T: Clone> Observable<T> {
    /// A copy of the current value.
    #[must_use]
    pub fn get(&self) -> T {
        self.lock().value.clone()
    }
}

/// A subscriber's view of an [`Observable`]. Dropping it unsubscribes.
#[derive(Debug)]
pub struct Subscription<T> {
    source: Observable<T>,
    seen: u64,
    woken: flume::Receiver<()>,
}

impl<T: Clone> Subscription<T> {
    /// The value when it changed since the last call, without waiting.
    pub fn changed(&mut self) -> Option<T> {
        let state = self.source.lock();
        if state.version == self.seen {
            return None;
        }
        self.seen = state.version;
        Some(state.value.clone())
    }

    /// Wait up to `timeout` for a change.
    pub fn wait(&mut self, timeout: Duration) -> Option<T> {
        let deadline = Instant::now().checked_add(timeout);
        loop {
            if let Some(value) = self.changed() {
                return Some(value);
            }
            let left = deadline.map_or(timeout, |at| at.saturating_duration_since(Instant::now()));
            if left.is_zero() || self.woken.recv_timeout(left).is_err() {
                return self.changed();
            }
        }
    }

    /// Wait for the next change on any executor.
    pub async fn next(&mut self) -> Option<T> {
        loop {
            if let Some(value) = self.changed() {
                return Some(value);
            }
            self.woken.recv_async().await.ok()?;
        }
    }

    /// The current value, marked as seen.
    pub fn current(&mut self) -> T {
        let state = self.source.lock();
        self.seen = state.version;
        state.value.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscribers_see_each_change_once() {
        let state = Observable::new(1);
        let mut first = state.subscribe();
        let mut second = state.subscribe();
        assert_eq!(first.changed(), None);
        state.set(2);
        assert_eq!(first.changed(), Some(2));
        assert_eq!(first.changed(), None);
        state.update(|value| *value += 1);
        assert_eq!(second.changed(), Some(3), "only the latest value matters");
        assert_eq!(state.version(), 2);
    }

    #[test]
    fn waiting_wakes_on_a_change_from_another_thread() {
        let state = Observable::new(String::new());
        let mut subscription = state.subscribe();
        let thread = std::thread::Builder::new()
            .name("observe-test".into())
            .spawn(move || state.set("done".into()))
            .expect("spawn");
        assert_eq!(
            subscription.wait(Duration::from_secs(5)).as_deref(),
            Some("done")
        );
        thread.join().expect("join");
        assert_eq!(subscription.wait(Duration::from_millis(10)), None);
    }

    #[test]
    fn dropped_subscriptions_are_forgotten() {
        let state = Observable::new(0);
        drop(state.subscribe());
        state.set(1);
        assert!(state.shared.watchers.lock().expect("lock").is_empty());
    }
}
