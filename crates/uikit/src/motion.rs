//! Motion policy and the transitions components share.
//!
//! Durations come from [`Motion`]; curves follow one rule set: color changes
//! ease in-out, movement eases out (quart), nothing bounces. State that exists
//! on mount never animates in.

use std::time::Duration;

use freya::animation::{
    AnimColor, AnimNum, Ease, Function, OnChange, OnCreation, use_animation_transition,
    use_animation_with_dependencies,
};
use freya::prelude::Color;

use crate::tokens::Motion;

/// Whether motion is reduced ([`crate::Environment::reduced_motion`]).
///
/// It is the system setting istmo reports, or the app's own override. When on,
/// things stop sliding and counting; fades stay, because an instant change
/// is more jarring than a short fade.
#[must_use]
pub fn use_reduced_motion() -> bool {
    crate::environment::use_environment().reduced_motion
}

/// Milliseconds of a [`Motion`] duration, as the animation API takes them.
fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Fade from the previous `target` to the new one whenever it changes
/// (press fills, state colors). Returns the color to paint this frame.
pub(crate) fn use_color_transition(target: Color, duration: Duration) -> Color {
    let animation = use_animation_transition(target, move |from: Color, to| {
        AnimColor::new(from, to)
            .time(millis(duration))
            .ease(Ease::InOut)
            .function(Function::Quad)
    });
    animation.get().value()
}

/// Ease a number from the previous `target` to the new one (positions,
/// progress). With reduced motion the value jumps.
pub(crate) fn use_number_transition(target: f32, duration: Duration) -> f32 {
    let duration = if use_reduced_motion() {
        Duration::ZERO
    } else {
        duration
    };
    // `f32` is not `PartialEq`-stable as a dependency key; track its bits.
    let animation = use_animation_transition(target.to_bits(), move |from: u32, to: u32| {
        AnimNum::new(f32::from_bits(from), f32::from_bits(to))
            .time(millis(duration))
            .ease(Ease::Out)
            .function(Function::Quart)
    });
    animation.get().value()
}

/// Press feedback fill: [`Motion::FAST`] color fade.
pub(crate) fn use_press_fill(target: Color) -> Color {
    use_color_transition(target, Motion::FAST)
}

/// Opacity that fades from `from` to 1 each time `key` changes, settled at 1
/// on mount (content already there does not fade in). Used for content that
/// swaps in place: an explanation opening, the body map turning around.
pub(crate) fn use_fade_on_change<K: Clone + PartialEq + 'static>(key: &K, from: f32) -> f32 {
    let animation = use_animation_with_dependencies(key, move |conf, _| {
        conf.on_creation(OnCreation::Finish);
        conf.on_change(OnChange::Rerun);
        AnimNum::new(from, 1.)
            .time(millis(Motion::BASE))
            .ease(Ease::Out)
            .function(Function::Quart)
    });
    animation.get().value()
}

/// Moves `value` to `target` over `duration`, easing out (cubic), one step
/// per frame, then calls `then`. A tween already running on the same
/// `task` slot is cancelled first, so a new gesture or target takes over
/// from wherever the value is. A zero duration (reduced motion) jumps.
/// The task belongs to `scope` (the component owning the states).
pub(crate) fn tween(
    scope: freya::prelude::ScopeId,
    mut value: freya::prelude::State<f32>,
    mut task: freya::prelude::State<Option<freya::prelude::TaskHandle>>,
    target: f32,
    duration: Duration,
    then: Option<crate::Action>,
) {
    use freya::prelude::{WritableUtils, spawn_in_scope, timer};

    if let Some(running) = task.write().take() {
        running.cancel();
    }
    if duration.is_zero() {
        value.set_if_modified(target);
        if let Some(then) = then {
            then.call();
        }
        return;
    }
    let handle = spawn_in_scope(
        async move {
            let from = *value.peek();
            let start = std::time::Instant::now();
            loop {
                let progress = start.elapsed().as_secs_f32() / duration.as_secs_f32();
                if progress >= 1. {
                    value.set_if_modified(target);
                    break;
                }
                let eased = 1. - (1. - progress).powi(3);
                value.set((target - from).mul_add(eased, from));
                timer(FRAME).await;
            }
            task.set(None);
            if let Some(then) = then {
                then.call();
            }
        },
        scope,
    );
    task.set(Some(handle));
}

/// One frame at 60 Hz, the step of [`tween`].
const FRAME: Duration = Duration::from_millis(16);
