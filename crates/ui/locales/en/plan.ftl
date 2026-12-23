## My plan (P1, DB6)

nav-plan = My plan
plan-title = My plan
plan-actions = Plan options
plan-now = Now
plan-current-default = Regular training
plan-current-week = { $phase } · week { $week } of { $weeks }
plan-current-detail = { $volume } · { $intensity }
plan-volume-at = Volume at { $volume }
plan-volume-floor = Minimum volume to maintain
plan-volume-of-ranges = { $volume } of your ranges
plan-volume-short = volume { $volume }
plan-phase-calibration = Calibration
plan-phase-accumulation = Accumulation
plan-phase-deload = Deload
plan-phase-intensification = Intensification
plan-phase-taper = Taper
plan-phase-maintenance = Maintenance
plan-effect-calibration = strength tests with reps to spare
plan-effect-accumulation = volume { $volume }
plan-effect-deload = volume { $volume }, same weight
plan-effect-intensification = more weight, fewer sets
plan-effect-taper = volume { $volume }, same intensity
plan-effect-maintenance = minimum volume, same weight
plan-intensity-calibration = guided tests
plan-intensity-accumulation = moderate intensity
plan-intensity-deload = same weight, fewer sets
plan-intensity-intensification = more weight, fewer sets
plan-intensity-taper = same intensity and frequency
plan-intensity-maintenance = same relative weight
plan-phase-weeks = { $weeks ->
    [one] 1 wk · { $effect }
   *[other] { $weeks } wk · { $effect }
}
plan-event-detail = { $days } · { $kind }
plan-event-line = { $days } · { $priority }
plan-event-fight = Fight
plan-event-race = Race
plan-event-competition = Strength competition
plan-event-match = Match
plan-event-test = Test or tryout
plan-event-travel = Trip / holidays
plan-event-other = Other
plan-priority-high = Main
plan-priority-medium = Secondary
plan-priority-low = No change
plan-priority-high-body = We plan everything toward this date
plan-priority-medium-body = We only lower the load that week
plan-priority-low-body = Train as usual; it stays marked in your plan
plan-add-event = Add an event or competition
plan-add-event-short = Add event
plan-add-phase = Add phase
plan-no-events = No events ahead. Add a competition or a trip and Myos builds the weeks before it.
plan-effort-deload = Bring the deload forward when effort rises at the same weights
plan-effort-deload-detail = Myos suggests it; you decide. Off: no such suggestion.
plan-hidden = Some phases or events come from a newer version of Myos and are not shown here.
plan-empty-title = You have no plan yet
plan-empty-body = A plan splits your weeks into phases: build up, deload, push and arrive fresh on a date. Add an event and Myos proposes the phases, or set up a phase yourself.
plan-proposal-tag = Myos suggests
plan-proposal-accept = Accept
plan-proposal-adjust = Adjust
plan-proposal-why = Why?
plan-proposal-undo = Undo
plan-proposal-taper-title = { $weeks ->
    [one] Taper the last week before { $event }
   *[other] Taper the last { $weeks } weeks before { $event }
}
plan-proposal-taper-short = { $weeks ->
    [one] Taper the last week
   *[other] Taper the last { $weeks } weeks
}
plan-proposal-taper-body = Volume at { $volume }: fewer sets, same weight and days, so you arrive fresh. { $phases ->
    [one] Adds 1 phase to your plan.
   *[other] Adds { $phases } phases to your plan.
}
plan-proposal-taper-form = Volume at { $volume }: fewer sets, same weight and days, so you arrive fresh.
plan-proposal-trip-title = Maintenance during { $event }
plan-proposal-trip-short = Maintenance during the trip
plan-proposal-trip-body = While you travel a little is enough: one or two short sessions a week keep what you gained.
plan-proposal-phase = { $phase } · { $days }
plan-proposal-adjust-weeks = Adjust weeks
plan-proposal-weeks = Taper weeks
plan-proposal-apply = Add these phases to my plan
plan-proposal-covered = Your plan already has phases up to this date: the event is marked and no phases are added.
plan-subtitle = Toward { $event } on { $day }
plan-subtitle-none = Your phases and events
plan-events = Events
plan-next = Next: { $phase } · { $days }
plan-fact-volume = Volume
plan-fact-intensity = Intensity
plan-fact-ranges = Map ranges
plan-fact-alerts = Alerts
plan-ranges-paused = paused
plan-ranges-normal = normal
plan-ranges-floor = maintenance minimum
plan-ranges-scaled = at { $volume }
plan-alerts-paused = paused
plan-alerts-on = on
plan-alerts-excess = excess only
plan-alerts-floor = minimum only
plan-explain-calibration = We measure what you lift with reps to spare; the map does not compare against ranges or flag deficits.
plan-explain-accumulation = Full volume: the map compares against your usual ranges.
plan-explain-deload = Same weight, fewer sets. The map scales the ranges to { $volume } and flags no deficits that week.
plan-explain-intensification = More weight and fewer sets: the ranges drop to { $volume }.
plan-explain-taper = Volume drops to { $volume } while weight and days stay, so you arrive fresh for the event.
plan-explain-maintenance = The least that keeps strength and muscle: one or two short sessions a week.
plan-bar = { $phase } · { $effect }
plan-today-mark = The line marks today, { $day }; the dashes, each week's planned volume.
plan-delete = Delete

## Phase

plan-phase-title = Phase
plan-phase-new = New phase
plan-phase-kind = Kind
plan-phase-from = From { $day }
plan-phase-to = To { $day }
plan-phase-length = { $weeks ->
    [one] 1 week
   *[other] { $weeks } weeks
}
plan-phase-volume = Phase volume
plan-phase-ends-before = The phase ends before it starts.
plan-phase-delete = Delete phase
plan-phase-delete-title = Delete the phase?
plan-phase-delete-body = { $phase } leaves your plan. What you logged those weeks stays.
plan-phase-gone = This phase is no longer in your plan.

## Event (P2)

plan-event-new = New event
plan-event-title = Event
plan-event-name = Name
plan-event-kind = Kind
plan-event-day = Date
plan-event-from = From
plan-event-to = To
plan-event-priority = Priority
plan-event-trip-days = { $days ->
    [one] 1 day
   *[other] { $days } days
}
plan-event-coach-note = If you have a coach, they see the event and can change the proposal.
plan-event-delete = Delete event
plan-event-delete-title = Delete the event?
plan-event-delete-body = { $name } leaves your plan. Phases you added for it stay; you can remove them from My plan.
plan-event-error-name = Give the event a name.
plan-event-error-long = Use at most { $max } characters.
plan-event-error-past = That date has passed: pick today or a day ahead.
plan-event-error-end = The trip ends before it starts.
plan-event-error-trip = A trip can last at most { $days } days.
plan-in-today = today
plan-in-past = { $days ->
    [one] 1 day ago
   *[other] { $days } days ago
}
plan-in-days = { $days ->
    [one] tomorrow
   *[other] in { $days } days
}
plan-in-weeks = { $weeks ->
    [one] in 1 week
   *[other] in { $weeks } weeks
}
plan-why-title = Why a taper?
plan-why-body = Before a main event we lower the volume for { $high } days, and for { $medium } before a secondary one: fewer sets, same weight, same days. You arrive rested without losing what you trained.
plan-why-trip = A trip gets no taper: we keep the minimum until you are back.
plan-why-source = Source: Bosquet et al., 2007, meta-analysis of tapering (Med Sci Sports Exerc). Two weeks with volume 41 to 60 % lower, intensity and frequency unchanged, gave the largest gain in performance.
date-long = { $weekday }, { $day }

## Today in calibration and deload (P3, P5, P6)

today-calibration-week = Calibration · week { $week } of { $weeks }
today-calibration-title = Getting to know your body
today-calibration-body = { $weeks ->
    [one] This week we don't compare against ranges or flag deficits. We measure what you lift with reps to spare.
   *[other] For { $weeks } weeks we don't compare against ranges or flag deficits. We measure what you lift with reps to spare.
}
today-calibration-strength = Strength
today-calibration-bodyweight = Bodyweight
today-calibration-count = { $done } of { $total }
today-calibration-tag = Today's test
today-calibration-test-title = Find your working weight
today-calibration-test-body = { $count ->
    [one] 1 exercise · we guide you set by set
   *[other] { $count } exercises · we guide you set by set
}
today-calibration-done-title = Today's tests are done
today-calibration-done-body = You have today's weights. The rest come tomorrow, or train as usual.
today-calibration-none-title = Choose what to test
today-calibration-none-body = We test the exercises of your routine. You don't have one yet, so pick an exercise from the library.
today-calibration-pick = Pick an exercise
today-calibration-start = Start test
today-calibration-skip = Already train often? Skip calibration
today-deload-tag = Deload week
today-taper-tag = Taper
today-reduced-title = Volume down to { $volume }
today-deload-body = Same weight, fewer sets. The map's ranges adjust this week: you won't see deficits for training less.
today-taper-body = Fewer sets with the same weight and days, so you arrive fresh for your event. The map flags no deficits for training less.
today-routine-day-tag = Your routine · day { $day }
today-deload-day = { $day } · deload version
today-taper-day = { $day } · taper version
today-day-heading = Day { $letter } · { $name }
today-reduced-was = { $target } (was { $sets })
today-routine-tag = Your routine · { $routine }

## Calibration test (P4)

library-calibrate-title = Choose what to test
library-match-title = Which exercise is it?
calibration-title-strength = Strength test
calibration-title-reps = Bodyweight test
calibration-position = { $number } of { $total }
calibration-how = How it's done
calibration-attempts = Attempts
calibration-attempt-number = Attempt { $number }
calibration-rir-question = How many more could you have done?
calibration-rir-more = { $rir }+
calibration-record = Save attempt
calibration-feel-easy = Very easy (could do { $reps }+)
calibration-feel-light = Easy (could do { $reps })
calibration-feel-target = Right on target
calibration-feel-hard = Hard (could do { $reps })
calibration-feel-limit = At the limit
calibration-result-load = Estimated working weight
calibration-result-value = { $load } · your max would be ≈ { $max }
calibration-result-unknown = Too far from failure to estimate
calibration-result-reps = Your reps with some to spare
calibration-result-reps-value = { $reps }, with { $rir } left
calibration-hint-easy = That was very easy: go heavier and try again.
calibration-hint-limit = You reached failure: use a little less than this in your sets.
calibration-next = Next exercise
calibration-finish = Finish
calibration-skip-exercise = Skip this exercise
calibration-skip = Skip calibration
calibration-close = Close
plan-volume-planned = planned volume
plan-today-chip = today
calibration-goal-load = We are looking for a weight you can lift { $reps } times with about { $left } more to spare. Your sets are worked out from it.
calibration-goal-reps = We want to know how many reps you do comfortably with your own body.
calibration-step-load = Set a weight that looks easy. If you have never done it, use the one below or less.
calibration-step-reps = Do { $reps } slow reps. If something hurts or your form breaks, stop and log the ones you did.
calibration-step-answer = Log how many more you could have done. If it was { $easy } or more, rest 2 minutes, go a little heavier and repeat.
calibration-step-own = Do slow reps and stop when you feel you could do only { $left } more.
calibration-step-own-answer = Log how many you did and how many more you could have done.
calibration-answer-first = Pick an answer to save it.
